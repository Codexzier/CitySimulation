//! Einstiegspunkt: Webserver, Live-Datenstrom, Simulationstakt, Leistungswächter,
//! Speichern und täglicher Export.
//!
//! `citysimulation --healthcheck` prüft einen laufenden Server (für Docker).

use citysimulation::config::Config;
use citysimulation::server::export::{
    city_export_dir, export_files, write_files_to, ExportSchedule,
};
use citysimulation::server::http::{lock, router, AppState};
use citysimulation::server::privileges::drop_privileges;
use citysimulation::server::settings::{Einstellungen, RamBereich};
use citysimulation::server::storage::load_startup;
use citysimulation::server::ticker::process_cpu_us;
use citysimulation::server::web::{local_target, missing_web_files, reachable_url, StaticFiles};
use citysimulation::server::welt::{thread_cpu_us, Takt, Welt};
use citysimulation::sim::{Simulation, SystemClock};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn log(msg: &str) {
    println!("{msg}");
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn main() {
    let cfg = Config::from_env();
    if std::env::args().any(|a| a == "--healthcheck") {
        std::process::exit(healthcheck(cfg.adresse, cfg.port));
    }
    drop_privileges(
        &cfg.daten_verzeichnis,
        cfg.laufzeit_benutzer.as_deref(),
        &log,
    );
    if let Err(e) = std::fs::create_dir_all(&cfg.daten_verzeichnis) {
        eprintln!("[speichern] Datenverzeichnis nicht anlegbar: {e}");
    }
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .max_blocking_threads(4)
        .enable_all()
        .build()
        .expect("Laufzeitumgebung")
        .block_on(run(cfg));
}

async fn run(cfg: Config) {
    let ram = RamBereich::messen();
    let einstellungen = Einstellungen::laden(&cfg.daten_verzeichnis, &cfg, ram);
    let welt = Arc::new(Welt::new(
        cfg.clone(),
        cfg.daten_verzeichnis.clone(),
        ram,
        einstellungen,
        Box::new(|c| Simulation::new(c, Box::new(SystemClock), Box::new(log))),
        Arc::new(log),
    ));
    // ein offener Schnelldurchlauf läuft nach dem Neustart aus seinem Zwischenstand weiter
    let offen =
        citysimulation::server::schnell::offener_lauf(&cfg.daten_verzeichnis).and_then(|dir| {
            match welt.schnell_laden(&dir) {
                Ok(_) => Some(()),
                Err(e) => {
                    eprintln!(
                        "[schnell] Zwischenstand in {} nicht lesbar: {e}",
                        dir.display()
                    );
                    None
                }
            }
        });
    // ohne Spielstand startet keine Stadt: zuerst die Einrichtungsseite
    if offen.is_some() {
    } else if let Some(world) =
        load_startup(&cfg.daten_verzeichnis, &cfg.stadt_name, now_ms(), &|m| {
            eprintln!("{m}")
        })
    {
        welt.restore(world);
    } else {
        log(&format!(
            "[welt] kein Spielstand – Städte über http://<Rechner>:{}/einrichtung.html gründen",
            cfg.port
        ));
    }
    let stop = Arc::new(AtomicBool::new(false));
    let ticker = spawn_ticker(welt.clone(), stop.clone());
    spawn_export_schedule(welt.clone(), &cfg.export_zeit);

    for hinweis in missing_web_files(&cfg.web_verzeichnis) {
        eprintln!("[web] {hinweis}");
    }
    let state = AppState::new(StaticFiles::new(&cfg.web_verzeichnis), welt.clone());
    let addr = std::net::SocketAddr::new(cfg.adresse, cfg.port);
    let listener = match tokio::net::TcpListener::bind(addr).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("[http] {addr} nicht verfügbar: {e} (anderen Port mit PORT=… wählen)");
            std::process::exit(1);
        }
    };
    let e = welt.einstellungen();
    log(&format!(
        "[http] {} Stadt/Städte auf {} (CPU-Grenze {} % von {} Kernen, Speichern alle {} min)",
        welt.anzahl(),
        reachable_url(addr),
        e.cpu_prozent,
        cfg.cpu_kerne,
        e.speicher_minuten
    ));

    let shutdown = async move {
        let signal = shutdown_signal().await;
        log(&format!(
            "[sim] {signal} empfangen – speichere alle Städte …"
        ));
        stop.store(true, Ordering::SeqCst);
        ticker.thread().unpark();
        let w = welt.clone();
        let saved = tokio::task::spawn_blocking(move || {
            let _ = ticker.join();
            // der Schnelldurchlauf schreibt seinen Zwischenstand und läuft nach dem Start weiter
            if w.schnellmodus() {
                w.schnell_beenden();
                return true;
            }
            if w.pausiert() {
                eprintln!("[speichern] pausiert nach Speicherfehler – kein weiterer Versuch");
                return false;
            }
            w.save(now_ms()).is_ok()
        })
        .await;
        if !matches!(saved, Ok(true)) {
            eprintln!("[speichern] Spielstand beim Beenden nicht gespeichert");
        }
        welt.clear();
        // offene Verbindungen dürfen das Beenden nicht aufhalten
        tokio::spawn(async {
            tokio::time::sleep(Duration::from_secs(2)).await;
            std::process::exit(0);
        });
    };
    if let Err(e) = axum::serve(listener, router(state))
        .with_graceful_shutdown(shutdown)
        .await
    {
        eprintln!("[http] Webserver beendet: {e}");
    }
}

/// Eigener Thread für den Takt aller Städte; die Webserver-Threads bleiben frei.
fn spawn_ticker(welt: Arc<Welt>, stop: Arc<AtomicBool>) -> std::thread::JoinHandle<()> {
    std::thread::Builder::new()
        .name("takt".into())
        .spawn(move || {
            let start = Instant::now();
            let wall_us = || start.elapsed().as_micros() as u64;
            let mut takt = Takt::new(now_ms(), process_cpu_us());
            loop {
                std::thread::park_timeout(Duration::from_millis(takt.sleep_ms()));
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                let save = takt.run(&welt, now_ms(), process_cpu_us(), wall_us(), &thread_cpu_us);
                if save {
                    welt.save_if_running(now_ms());
                }
            }
        })
        .expect("Takt-Thread")
}

/// Prüft alle 30 s, ob die Exportzeit (lokale Uhrzeit) erreicht ist, und exportiert
/// jede Stadt (die erste nach `export/`, weitere nach `export/stadt-<nr>/`).
fn spawn_export_schedule(welt: Arc<Welt>, time: &str) {
    let mut schedule = ExportSchedule::new(time);
    tokio::spawn(async move {
        let mut iv = tokio::time::interval(Duration::from_secs(30));
        loop {
            iv.tick().await;
            if !schedule.due(chrono::Local::now().naive_local()) {
                continue;
            }
            let welt = welt.clone();
            let _ = tokio::task::spawn_blocking(move || {
                for (i, stadt) in welt.staedte().iter().enumerate() {
                    let files = export_files(&lock(&stadt.sim));
                    let dir = city_export_dir(&welt.data_dir, stadt.id, i == 0);
                    match write_files_to(&dir, &files) {
                        Ok(r) => log(&format!(
                            "[export] {} Dateien nach {} geschrieben",
                            r.files.len(),
                            r.dir
                        )),
                        Err(e) => eprintln!("[export] fehlgeschlagen: {e}"),
                    }
                }
            })
            .await;
        }
    });
}

async fn shutdown_signal() -> &'static str {
    use tokio::signal::unix::{signal, SignalKind};
    let mut term = signal(SignalKind::terminate()).expect("SIGTERM");
    let mut int = signal(SignalKind::interrupt()).expect("SIGINT");
    tokio::select! {
        _ = term.recv() => "SIGTERM",
        _ = int.recv() => "SIGINT",
    }
}

/// Fragt `/api/status` ab; 0 = gesund, 1 = nicht erreichbar.
fn healthcheck(adresse: std::net::IpAddr, port: u16) -> i32 {
    let addr = std::net::SocketAddr::new(local_target(adresse), port);
    let Ok(mut s) = std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(5)) else {
        return 1;
    };
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    if s.write_all(b"GET /api/status HTTP/1.0\r\nHost: localhost\r\n\r\n")
        .is_err()
    {
        return 1;
    }
    let mut buf = [0u8; 32];
    let n = s.read(&mut buf).unwrap_or(0);
    let head = String::from_utf8_lossy(&buf[..n]);
    if head.starts_with("HTTP/1.") && head.contains(" 200") {
        0
    } else {
        1
    }
}
