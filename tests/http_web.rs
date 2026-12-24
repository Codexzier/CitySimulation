//! Der Rust-Server liefert die bestehende Webseite aus.

use axum::body::{to_bytes, Body};
use axum::http::{header, Request, StatusCode};
use citysimulation::config::Config;
use citysimulation::server::http::{router, AppState};
use citysimulation::server::settings::{Einstellungen, RamBereich};
use citysimulation::server::web::StaticFiles;
use citysimulation::server::welt::Welt;
use citysimulation::sim::{FixedClock, Simulation};
use std::path::PathBuf;
use std::sync::Arc;
use tower::ServiceExt;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn app() -> axum::Router {
    let cfg = Config {
        seed: Some(1),
        ..Config::default()
    };
    let clock = || FixedClock(chrono::DateTime::from_timestamp(1_765_368_000, 0).unwrap());
    let ram = RamBereich::default();
    let welt = Arc::new(Welt::new(
        cfg.clone(),
        std::env::temp_dir().join("citysim-http-web"),
        ram,
        Einstellungen::vorgabe(&cfg, ram),
        Box::new(move |c| Simulation::new(c, Box::new(clock()), Box::new(|_| {}))),
        Arc::new(|_| {}),
    ));
    let mut sim = Simulation::new(cfg, Box::new(clock()), Box::new(|_| {}));
    sim.init(None);
    welt.add(sim);
    router(AppState::new(StaticFiles::new(&repo_root()), welt))
}

async fn get(path: &str, headers: &[(&str, &str)]) -> axum::http::Response<Body> {
    let mut req = Request::builder().uri(path);
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    app()
        .oneshot(req.body(Body::empty()).unwrap())
        .await
        .unwrap()
}

#[tokio::test]
async fn root_serves_existing_index_html() {
    let res = get("/", &[]).await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(
        res.headers()[header::CONTENT_TYPE],
        "text/html; charset=utf-8"
    );
    assert_eq!(res.headers()[header::CACHE_CONTROL], "no-cache");
    let body = to_bytes(res.into_body(), usize::MAX).await.unwrap();
    let html = String::from_utf8(body.to_vec()).unwrap();
    assert!(html.contains("<canvas id=\"szene\""));
    assert!(html.contains("vendor/three/build/three.module.min.js"));
}

#[tokio::test]
async fn client_script_has_javascript_type() {
    let res = get("/js/main.js", &[]).await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(
        res.headers()[header::CONTENT_TYPE],
        "text/javascript; charset=utf-8"
    );
}

#[tokio::test]
async fn unchanged_file_answers_304() {
    let res = get("/css/style.css", &[]).await;
    let lm = res.headers()[header::LAST_MODIFIED]
        .to_str()
        .unwrap()
        .to_string();
    let res = get("/css/style.css", &[("if-modified-since", &lm)]).await;
    assert_eq!(res.status(), StatusCode::NOT_MODIFIED);
}

#[tokio::test]
async fn unknown_path_and_traversal_answer_404() {
    assert_eq!(
        get("/gibt-es-nicht.js", &[]).await.status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        get("/../Cargo.toml", &[]).await.status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        get("/%2e%2e/Cargo.toml", &[]).await.status(),
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn overview_page_is_served() {
    let res = get("/staedte.html", &[]).await;
    assert_eq!(res.status(), StatusCode::OK);
    let body = to_bytes(res.into_body(), usize::MAX).await.unwrap();
    let html = String::from_utf8(body.to_vec()).unwrap();
    assert!(html.contains("<canvas id=\"weltkarte\""));
    assert!(html.contains("/js/staedte.js"));
    assert!(!html.contains("three"), "2D ohne three.js");
}

/// `Zeichen => rgb(0x.., 0x.., 0x..)` aus `farbe_kachel` der TFT-Anzeige.
fn tft_farben(layout: &str) -> Vec<(String, String)> {
    let start = layout.find("pub fn farbe_kachel").expect("farbe_kachel");
    let ende = start + layout[start..].find("\n}").unwrap();
    layout[start..ende]
        .lines()
        .filter_map(|l| {
            let (links, rechts) = l.split_once("=> rgb(")?;
            let zeichen = match links.trim() {
                "_" => ".".to_string(),
                z => z.trim_matches('\'').to_string(),
            };
            let hex: String = rechts
                .split(')')
                .next()?
                .split(',')
                .map(|h| h.trim().trim_start_matches("0x").to_string())
                .collect();
            Some((zeichen, format!("#{hex}")))
        })
        .collect()
}

#[test]
fn overview_tiles_use_the_colors_of_the_tft_display() {
    let root = repo_root();
    let layout = std::fs::read_to_string(root.join("tft/src/layout.rs")).unwrap();
    let js = std::fs::read_to_string(root.join("client/js/staedte.js")).unwrap();
    let tft = tft_farben(&layout);
    assert_eq!(tft.len(), 10, "neun Zeichen und Land");
    let start = js.find("const FARBEN = {").expect("FARBEN in staedte.js");
    let tabelle = &js[start..start + js[start..].find("};").unwrap()];
    for (zeichen, farbe) in tft {
        let eintrag = if zeichen == "." {
            format!("'.': '{farbe}'")
        } else {
            format!("{zeichen}: '{farbe}'")
        };
        assert!(tabelle.contains(&eintrag), "{eintrag} fehlt in staedte.js");
    }
}
