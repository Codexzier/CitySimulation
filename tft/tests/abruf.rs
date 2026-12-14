//! Abruf über echtes HTTP: kleiner Testserver auf 127.0.0.1, der wie die Simulation
//! antwortet (mit Content-Length und mit chunked), dann Zeichnen, Stadtwechsel und
//! Einstellungen der Einrichtungsseite.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tft_anzeige::api::{Quelle, RuheArt};
use tft_anzeige::app::{Ausgabe, Steuerung};
use tft_anzeige::canvas::Canvas;
use tft_anzeige::config::Config;
use tft_anzeige::http::Fehler;
use tft_anzeige::layout;
use tft_anzeige::render;

const ANZEIGE: &str = r#"{"id":ID,"stadt":"Stadt ID","ausgestorben":false,
 "uhr":{"uhr":"08:15","tag":3,"jahreszeit":"Frühling","nacht":false},
 "wetter":{"typ":"klar","text":"Klar","temp":21.2},
 "einwohner":500,"arbeit":120,"unterwegs":30,"zuhause":350,
 "luft":{"index":81,"text":"sehr gut"},
 "forschung":{"aktiv":null,"prozent":0,"erforscht":0,"gesamt":83},
 "lage":{"stufe":"vorwarnung","text":"Vorwarnung: Hungersnot","kranke_prozent":0},
 "kasse":25000,"wirtschaft":"Kapitalismus","zufriedenheit":55,
 "karte":{"groesse":4,"raster":["SSSS","SWIS","SVOS","SSSS"]}}"#;

/// Startet einen Server, der `anfragen` mitschreibt. Antwort je Pfad.
fn server(schluessel: Option<&'static str>) -> (String, Arc<Mutex<Vec<String>>>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = format!("http://{}", l.local_addr().unwrap());
    let log = Arc::new(Mutex::new(Vec::new()));
    let log2 = log.clone();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { continue };
            let mut buf = [0u8; 4096];
            let n = s.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let pfad = req.split_whitespace().nth(1).unwrap_or("").to_string();
            log2.lock().unwrap().push(req.clone());
            if let Some(k) = schluessel {
                if !req.contains(&format!("X-Api-Schluessel: {k}\r\n")) {
                    let _ = s.write_all(b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\n\r\n");
                    continue;
                }
            }
            let antwort = if pfad == "/api/v1/staedte" {
                let body = r#"{"staedte":[{"id":1,"name":"Stadt 1"},{"id":2,"name":"Stadt 2"}]}"#;
                // chunked wie bei manchen Servern
                let (a, b) = body.split_at(20);
                format!(
                    "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{a}\r\n{:x}\r\n{b}\r\n0\r\n\r\n",
                    a.len(),
                    b.len()
                )
            } else if pfad == "/api/v1/anzeige" {
                let body = r#"{"ruhe":{"aktiv":true,"art":"bildschirmschoner","minuten":3}}"#;
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
            } else if let Some(id) = pfad
                .strip_prefix("/api/v1/staedte/")
                .and_then(|r| r.strip_suffix("/anzeige"))
                .filter(|id| *id == "1" || *id == "2")
            {
                let body = ANZEIGE.replace("ID", id);
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
            } else {
                "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string()
            };
            let _ = s.write_all(antwort.as_bytes());
        }
    });
    (addr, log)
}

#[derive(Default)]
struct Bilder(Vec<Canvas>);

impl Ausgabe for Bilder {
    fn zeigen(&mut self, c: &Canvas) -> std::io::Result<()> {
        self.0.push(c.clone());
        Ok(())
    }
    fn schalten(&mut self, _an: bool) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn fetches_cities_and_display_data_over_http() {
    let (addr, log) = server(None);
    let q = Quelle::new(&addr, None).unwrap();
    let ids: Vec<u32> = q.staedte().unwrap().iter().map(|s| s.id).collect();
    assert_eq!(ids, [1, 2]);
    let a = q.anzeige(2).unwrap();
    assert_eq!(a.stadt, "Stadt 2");
    assert_eq!(a.karte.raster[1], "SWIS");
    assert!(matches!(q.anzeige(9), Err(Fehler::Status(404))));
    assert!(log.lock().unwrap()[0].starts_with("GET /api/v1/staedte HTTP/1.1"));
}

#[test]
fn sends_the_api_key() {
    let (addr, _) = server(Some("geheim"));
    let ohne = Quelle::new(&addr, None).unwrap();
    assert!(matches!(ohne.staedte(), Err(Fehler::Status(401))));
    let mit = Quelle::new(&addr, Some("geheim".into())).unwrap();
    assert_eq!(mit.staedte().unwrap().len(), 2);
}

#[test]
fn draws_the_city_with_its_map() {
    let (addr, _) = server(None);
    let a = Quelle::new(&addr, None).unwrap().anzeige(1).unwrap();
    let mut c = Canvas::new(480, 320);
    let l = render::zeichne_stadt(&mut c, &a, (1, 2));
    for (i, j, ch) in [(1, 1, 'W'), (2, 1, 'I'), (1, 2, 'V'), (2, 2, 'O')] {
        let r = l.kachel(i, j);
        assert_eq!(
            c.punkt(r.x + r.w / 2, r.y + r.h / 2),
            layout::farbe_kachel(ch)
        );
    }
    assert!(c.px.contains(&layout::WARNUNG), "Vorwarnung in Gelb");
}

#[test]
fn runs_the_rotation_against_the_server() {
    let (addr, log) = server(None);
    let cfg = Config {
        server: addr.clone(),
        ..Config::default()
    };
    let q = Quelle::new(&addr, None).unwrap();
    let t = Instant::now();
    let mut st = Steuerung::new(&cfg, q, Bilder::default(), true, t);
    st.takt(t);
    st.takt(t + Duration::from_secs(60));
    st.takt(t + Duration::from_secs(120));
    let pfade: Vec<String> = log
        .lock()
        .unwrap()
        .iter()
        .map(|r| r.split_whitespace().nth(1).unwrap().to_string())
        .filter(|p| p.starts_with("/api/v1/staedte/"))
        .collect();
    assert_eq!(
        pfade,
        [
            "/api/v1/staedte/1/anzeige",
            "/api/v1/staedte/2/anzeige",
            "/api/v1/staedte/1/anzeige"
        ]
    );
    assert_eq!(st.ausgabe().0.len(), 3);
    assert_eq!(st.ruhe().art, RuheArt::Bildschirmschoner);
}

#[test]
fn reads_the_rest_mode_from_the_setup_page() {
    let (addr, _) = server(None);
    let r = Quelle::new(&addr, None).unwrap().einstellungen().unwrap();
    assert!(r.aktiv);
    assert_eq!(r.art, RuheArt::Bildschirmschoner);
    assert_eq!(r.minuten, 3);
}
