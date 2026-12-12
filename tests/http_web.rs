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
