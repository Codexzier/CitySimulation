//! Einstiegspunkt: Webserver, Live-Datenstrom, Simulationstakt, Leistungswächter,
//! Speichern und täglicher Export.
//!
//! `citysimulation --healthcheck` prüft einen laufenden Server (für Docker).

use citysimulation::config::Config;
use citysimulation::server::export::{export_files, write_files, ExportSchedule};
use citysimulation::server::http::{lock, router, AppState, SharedSim};
use citysimulation::server::hub::Hub;
use citysimulation::server::privileges::drop_privileges;
use citysimulation::server::storage::{load_state, save_state, state_path};
use citysimulation::server::ticker::{process_cpu_us, Ticker};
use citysimulation::server::web::StaticFiles;
use citysimulation::sim::{Simulation, SystemClock};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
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
        std::process::exit(healthcheck(cfg.port));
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
    let state_file = state_path(&cfg.daten_verzeichnis);
    let mut sim = Simulation::new(cfg.clone(), Box::new(SystemClock), Box::new(log));
    sim.init(load_state(&state_file, &|m| eprintln!("{m}")));
    let sim: SharedSim = Arc::new(Mutex::new(sim));
    let hub = Hub::new(128);
    let stop = Arc::new(AtomicBool::new(false));

    let ticker = spawn_ticker(sim.clone(), hub.clone(), state_file.clone(), stop.clone());
    spawn_export_schedule(sim.clone(), cfg.daten_verzeichnis.clone(), &cfg.export_zeit);

    let state = AppState::new(
        StaticFiles::new(&cfg.web_verzeichnis),
        sim.clone(),
        hub.clone(),
        cfg.daten_verzeichnis.clone(),
    );
    let addr = std::net::SocketAddr::from(([0, 0, 0, 0], cfg.port));
    let listener = match tokio::net::TcpListener::bind(addr).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("[http] Port {} nicht verfügbar: {e}", cfg.port);
            std::process::exit(1);
        }
    };
    log(&format!(
        "[http] {} läuft auf http://localhost:{} (CPU-Grenze {} % von {} Kernen, Zeitraffer {}x)",
        cfg.stadt_name, cfg.port, cfg.cpu_limit_prozent, cfg.cpu_kerne, cfg.zeitraffer
    ));

    let shutdown = async move {
        let signal = shutdown_signal().await;
        log(&format!("[sim] {signal} empfangen – speichere Stadt …"));
        stop.store(true, Ordering::SeqCst);
        ticker.thread().unpark();
        let saved = tokio::task::spawn_blocking(move || {
            let _ = ticker.join();
            save_now(&sim, &state_file)
        })
        .await;
        if !matches!(saved, Ok(true)) {
            eprintln!("[speichern] Spielstand beim Beenden nicht gespeichert");
        }
        hub.close();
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

/// Speichert sofort; true bei Erfolg.
fn save_now(sim: &SharedSim, file: &Path) -> bool {
    let state = lock(sim).serialize();
    match save_state(file, &state) {
        Ok(r) => {
            log(&format!("[speichern] {} KB in {} ms", r.bytes / 1024, r.ms));
            true
        }
        Err(e) => {
            eprintln!("[speichern] Fehler: {e}");
            false
        }
    }
}

/// Eigener Thread für den Takt; die Webserver-Threads bleiben frei.
fn spawn_ticker(
    sim: SharedSim,
    hub: Hub,
    state_file: PathBuf,
    stop: Arc<AtomicBool>,
) -> std::thread::JoinHandle<()> {
    std::thread::Builder::new()
        .name("takt".into())
        .spawn(move || {
            let start = Instant::now();
            let wall_us = || start.elapsed().as_micros() as u64;
            let mut ticker = Ticker::new(now_ms(), process_cpu_us(), wall_us());
            loop {
                std::thread::park_timeout(Duration::from_millis(ticker.tick_ms()));
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                let save = {
                    let mut s = lock(&sim);
                    let out = ticker.tick(&mut s, now_ms(), process_cpu_us(), wall_us());
                    // unter der Sperre senden: neue Clients bekommen nichts doppelt
                    for f in out.frames {
                        hub.send(f);
                    }
                    out.save.then(|| s.serialize())
                };
                if let Some(state) = save {
                    if let Err(e) = save_state(&state_file, &state) {
                        eprintln!("[speichern] Fehler: {e}");
                    }
                }
            }
        })
        .expect("Takt-Thread")
}

/// Prüft alle 30 s, ob die Exportzeit (lokale Uhrzeit) erreicht ist.
fn spawn_export_schedule(sim: SharedSim, data_dir: PathBuf, time: &str) {
    let mut schedule = ExportSchedule::new(time);
    tokio::spawn(async move {
        let mut iv = tokio::time::interval(Duration::from_secs(30));
        loop {
            iv.tick().await;
            if !schedule.due(chrono::Local::now().naive_local()) {
                continue;
            }
            let sim = sim.clone();
            let dir = data_dir.clone();
            let _ = tokio::task::spawn_blocking(move || {
                let files = export_files(&lock(&sim));
                match write_files(&dir, &files) {
                    Ok(r) => log(&format!(
                        "[export] {} Dateien nach {} geschrieben",
                        r.files.len(),
                        r.dir
                    )),
                    Err(e) => eprintln!("[export] fehlgeschlagen: {e}"),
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
fn healthcheck(port: u16) -> i32 {
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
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
