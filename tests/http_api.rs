//! Abfragen und Live-Datenstrom des Rust-Servers (gleiche Pfade wie die Node-Fassung).

use axum::body::{to_bytes, Body};
use axum::http::{header, Request, StatusCode};
use citysimulation::config::Config;
use citysimulation::server::http::{router, AppState};
use citysimulation::server::hub::Hub;
use citysimulation::server::settings::{Einstellungen, RamBereich};
use citysimulation::server::web::StaticFiles;
use citysimulation::server::welt::Welt;
use citysimulation::sim::life::Reisender;
use citysimulation::sim::model::Familienstand;
use citysimulation::sim::steering::Forschungswahl;
use citysimulation::sim::{FixedClock, Simulation};
use futures_util::StreamExt;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tower::ServiceExt;

struct TestApp {
    router: axum::Router,
    sim: Arc<Mutex<Simulation>>,
    hub: Hub,
    data_dir: PathBuf,
    welt: Arc<Welt>,
}

fn test_clock() -> FixedClock {
    FixedClock(chrono::DateTime::from_timestamp(1_765_368_000, 0).unwrap())
}

/// Welt ohne Stadt, wie nach dem ersten Start des Containers.
fn empty_world(cfg: &Config, data_dir: &std::path::Path) -> Arc<Welt> {
    let ram = RamBereich::default();
    Arc::new(Welt::new(
        cfg.clone(),
        data_dir.to_path_buf(),
        ram,
        Einstellungen::vorgabe(cfg, ram),
        Box::new(|c| Simulation::new(c, Box::new(test_clock()), Box::new(|_| {}))),
        Arc::new(|_| {}),
    ))
}

fn app(name: &str) -> TestApp {
    app_with(name, Forschungswahl::Hand)
}

fn app_with(name: &str, forschungswahl: Forschungswahl) -> TestApp {
    let cfg = Config {
        seed: Some(42),
        stadt_name: "Teststadt".into(),
        start_einwohner: 8,
        forschungswahl,
        ..Config::default()
    };
    let data_dir = std::env::temp_dir().join(format!("citysim-api-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data_dir);
    let welt = empty_world(&cfg, &data_dir);
    let mut sim = Simulation::new(cfg, Box::new(test_clock()), Box::new(|_| {}));
    sim.init(None);
    let stadt = welt.add(sim);
    let router = router(AppState::new(
        StaticFiles::new(&PathBuf::from(env!("CARGO_MANIFEST_DIR"))),
        welt.clone(),
    ));
    TestApp {
        router,
        sim: stadt.sim.clone(),
        hub: stadt.hub.clone(),
        data_dir,
        welt,
    }
}

async fn call(app: &TestApp, path: &str, headers: &[(&str, &str)]) -> axum::http::Response<Body> {
    let mut req = Request::builder().uri(path);
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    app.router
        .clone()
        .oneshot(req.body(Body::empty()).unwrap())
        .await
        .unwrap()
}

async fn json(res: axum::http::Response<Body>) -> Value {
    let body = to_bytes(res.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&body).unwrap()
}

#[tokio::test]
async fn status_reports_city_and_clients() {
    let a = app("status");
    let res = call(&a, "/api/status", &[]).await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers()[header::CACHE_CONTROL], "no-store");
    let v = json(res).await;
    assert_eq!(v["stadt"], "Teststadt");
    assert_eq!(v["einwohner"], 8);
    assert_eq!(v["tag"], 1);
    assert_eq!(v["clients"], 0);
    assert!(v["laufzeitS"].is_u64());
}

#[tokio::test]
async fn info_finds_building_and_answers_404_for_unknown() {
    let a = app("info");
    let res = call(&a, "/api/info?typ=gebaeude&id=1", &[]).await;
    assert_eq!(res.status(), StatusCode::OK);
    let v = json(res).await;
    assert!(v.is_object());
    let z = v["zustand"].as_u64().expect("Gebäudezustand");
    assert!((1..=100).contains(&z));
    let res = call(&a, "/api/info?typ=person&id=1", &[]).await;
    assert_eq!(res.status(), StatusCode::OK);
    let p = json(res).await;
    assert!(p["einkommen"].is_number() && p["haushaltseinkommen"].is_number());
    let res = call(&a, "/api/info?typ=person&id=99999", &[]).await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
    assert_eq!(json(res).await["fehler"], "nicht gefunden");
    let res = call(&a, "/api/info", &[]).await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn statistik_is_gzipped_when_large_and_accepted() {
    let a = app("statistik");
    let res = call(&a, "/api/statistik", &[]).await;
    assert_eq!(res.status(), StatusCode::OK);
    let v = json(res).await;
    assert_eq!(v["stats"]["einwohner"], 8);
    assert!(v["historie"]["stunden"].is_array());
    // nach einem Tag ist der Verlauf > 2 KB: mit gzip-Angebot komprimiert
    {
        let mut s = a.sim.lock().unwrap();
        for _ in 0..5000 {
            if s.history.stunden.len() >= 24 {
                break;
            }
            s.step(30_000.0);
        }
        assert!(s.history.stunden.len() >= 24);
    }
    let res = call(
        &a,
        "/api/statistik",
        &[("accept-encoding", "gzip, deflate")],
    )
    .await;
    assert_eq!(res.headers()[header::CONTENT_ENCODING], "gzip");
}

#[tokio::test]
async fn export_writes_files_that_can_be_downloaded() {
    let a = app("export");
    let res = call(&a, "/api/export", &[]).await;
    assert_eq!(res.status(), StatusCode::OK);
    let v = json(res).await;
    assert_eq!(v["ok"], true);
    assert_eq!(v["files"].as_array().unwrap().len(), 5);
    assert!(a.data_dir.join("export/stadt_karte.svg").exists());
    assert!(a.data_dir.join("export/stadt_endauswertung.json").exists());
    let res = call(&a, "/export/stadt_aktuell.json", &[]).await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(
        res.headers()[header::CONTENT_TYPE],
        "application/json; charset=utf-8"
    );
    assert_eq!(json(res).await["stadt"], "Teststadt");
    let res = call(&a, "/export/gibt-es-nicht.json", &[]).await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn events_start_with_retry_init_and_weather_then_follow_hub() {
    let a = app("events");
    let res = call(&a, "/events", &[]).await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(
        res.headers()[header::CONTENT_TYPE],
        "text/event-stream; charset=utf-8"
    );
    assert_eq!(a.hub.clients(), 1);
    let mut body = res.into_body().into_data_stream();
    let retry = body.next().await.unwrap().unwrap();
    assert_eq!(&retry[..], b"retry: 3000\n\n");
    let init = String::from_utf8(body.next().await.unwrap().unwrap().to_vec()).unwrap();
    assert!(init.starts_with("event: init\ndata: {"));
    let data: Value =
        serde_json::from_str(init.trim_start_matches("event: init\ndata: ").trim()).unwrap();
    assert_eq!(data["name"], "Teststadt");
    assert!(data["world"]["size"].as_u64().unwrap() > 0);
    let w = String::from_utf8(body.next().await.unwrap().unwrap().to_vec()).unwrap();
    assert!(w.starts_with("event: w\ndata: {"));
    assert!(w.contains("\"quelle\":\"zufall\""));
    a.hub.send(axum::body::Bytes::from_static(b": ping\n\n"));
    assert_eq!(&body.next().await.unwrap().unwrap()[..], b": ping\n\n");
    drop(body);
    assert_eq!(a.hub.clients(), 0);
}

async fn post(app: &TestApp, path: &str, body: &str) -> axum::http::Response<Body> {
    let req = Request::builder()
        .method("POST")
        .uri(path)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    app.router.clone().oneshot(req).await.unwrap()
}

#[tokio::test]
async fn final_report_is_an_interim_result_while_the_city_lives() {
    let app = app("ende");
    let res = call(&app, "/api/endauswertung", &[]).await;
    assert_eq!(res.status(), StatusCode::OK);
    let v = json(res).await;
    assert_eq!(v["ausgestorben"], false);
    assert_eq!(v["eckdaten"]["einwohner"], 8);
    assert_eq!(v["eckdaten"]["hoechsteEinwohnerzahl"], 8);
    assert_eq!(v["technologie"]["gesamt"], 83);
}

#[tokio::test]
async fn research_tree_lists_all_stages_with_state() {
    let app = app("forschung");
    let v = json(call(&app, "/api/forschung", &[]).await).await;
    let zweige = v["zweige"].as_array().unwrap();
    assert_eq!(zweige.len(), 8);
    let total: usize = zweige
        .iter()
        .map(|z| z["stufen"].as_array().unwrap().len())
        .sum();
    assert_eq!(total, 83);
    let t1 = &zweige[0]["stufen"][0];
    assert_eq!(t1["id"], "T1");
    assert_eq!(t1["status"], "waehlbar");
    assert_eq!(t1["kosten"], 100.0);
    assert_eq!(v["stand"]["gesamt"], 83);
    assert_eq!(v["schluessel"], false);
}

#[tokio::test]
async fn research_choice_is_checked_and_applied() {
    let app = app("forschung-wahl");
    let res = post(&app, "/api/forschung/wahl", r#"{"id":"T11"}"#).await;
    assert_eq!(res.status(), StatusCode::CONFLICT);
    assert!(json(res).await["fehler"]
        .as_str()
        .unwrap()
        .contains("gesperrt"));
    let res = post(&app, "/api/forschung/wahl", "kein json").await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    let res = post(&app, "/api/forschung/wahl", r#"{"id":"M1"}"#).await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(json(res).await["stand"]["id"], "M1");
    assert_eq!(
        app.sim.lock().unwrap().research.aktiv.as_deref(),
        Some("M1")
    );
}

#[tokio::test]
async fn manual_research_choice_is_refused_when_the_city_decides() {
    let app = app_with("forschung-selbst", Forschungswahl::Buergermeister);
    let res = post(&app, "/api/forschung/wahl", r#"{"id":"M1"}"#).await;
    assert_eq!(res.status(), StatusCode::CONFLICT);
    assert!(json(res).await["fehler"]
        .as_str()
        .unwrap()
        .contains("Bürgermeister"));
    let v = json(call(&app, "/api/forschung", &[]).await).await;
    assert_eq!(v["wahl"]["art"], "buergermeister");
    assert_eq!(
        v["wahl"]["jetzt"], "einwohner",
        "8 Einwohner haben keinen Rat"
    );
}

#[tokio::test]
async fn research_choice_needs_the_key_when_one_is_set() {
    let app = app("forschung-key");
    app.sim.lock().unwrap().cfg.forschung_schluessel = Some("geheim".into());
    let res = post(&app, "/api/forschung/wahl", r#"{"id":"T1"}"#).await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    let res = post(
        &app,
        "/api/forschung/wahl",
        r#"{"id":"T1","schluessel":"geheim"}"#,
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
}

#[tokio::test]
async fn test_tempo_can_be_read_and_switched() {
    let app = app("tempo");
    let v = json(call(&app, "/api/tempo", &[]).await).await;
    assert_eq!(v["erlaubt"], true);
    assert_eq!(v["faktor"], 1);
    assert_eq!(
        v["stufen"],
        serde_json::json!([1, 10, 50, 100, 1000, 10000, 100000])
    );
    assert_eq!(v["figuren"], true);
    let res = post(&app, "/api/tempo", r#"{"faktor":50}"#).await;
    assert_eq!(res.status(), StatusCode::OK);
    let v = json(res).await;
    assert_eq!(v["faktor"], 50);
    assert_eq!(v["rate"], 50.0);
    let res = post(&app, "/api/tempo", r#"{"faktor":100000}"#).await;
    assert_eq!(json(res).await["figuren"], false);
    let res = post(&app, "/api/tempo", r#"{"faktor":50}"#).await;
    assert_eq!(res.status(), StatusCode::OK);
    let res = post(&app, "/api/tempo", r#"{"faktor":7}"#).await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    let res = post(&app, "/api/tempo", "schnell").await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    assert_eq!(app.sim.lock().unwrap().tempo, 50);
    let v = json(call(&app, "/api/status", &[]).await).await;
    assert_eq!(v["testTempo"], 50);
}

#[tokio::test]
async fn test_tempo_is_forbidden_when_switched_off() {
    let app = app("tempo-aus");
    app.sim.lock().unwrap().cfg.test_tempo = false;
    let v = json(call(&app, "/api/tempo", &[]).await).await;
    assert_eq!(v["erlaubt"], false);
    let res = post(&app, "/api/tempo", r#"{"faktor":10}"#).await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    assert_eq!(app.sim.lock().unwrap().tempo, 1);
}

#[tokio::test]
async fn event_log_filters_by_category_and_rejects_unknown_ones() {
    use citysimulation::sim::model::Kat;
    let app = app("ereignisse");
    {
        let mut sim = app.sim.lock().unwrap();
        sim.push_news(Kat::Katastrophe, "Vorwarnung Stromausfall".into());
        sim.push_news(Kat::Leben, "Hochzeit".into());
    }
    let res = call(&app, "/api/ereignisse?kat=katastrophe&n=5", &[]).await;
    assert_eq!(res.status(), StatusCode::OK);
    let v = json(res).await;
    let list = v["ereignisse"].as_array().unwrap();
    assert!(!list.is_empty());
    assert!(list.iter().all(|e| e["kat"] == "katastrophe"));
    assert_eq!(list[0]["text"], "Vorwarnung Stromausfall");
    assert_eq!(v["kategorien"].as_array().unwrap().len(), 8);
    let res = call(&app, "/api/ereignisse?kat=krimi", &[]).await;
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn statistics_include_disasters_and_sickness() {
    let app = app("katastrophen");
    let v = json(call(&app, "/api/statistik", &[]).await).await;
    let k = &v["stats"]["katastrophen"];
    assert_eq!(k["lagen"].as_array().unwrap().len(), 4);
    assert_eq!(k["lagen"][0]["art"], "hungersnot");
    assert_eq!(k["lagen"][0]["stufe"], "normal");
    assert!(k["kranke"].is_number());
}

#[tokio::test]
async fn politics_shows_the_council_once_the_town_is_big_enough() {
    let app = app("politik");
    let v = json(call(&app, "/api/politik", &[]).await).await;
    assert_eq!(v["aktiv"], false);
    assert_eq!(v["abEinwohner"], 20);
    assert!(v["steuern"]["einkommen"].is_number());
    {
        let mut sim = app.sim.lock().unwrap();
        for _ in 0..25 {
            sim.spawn_resident(0.0);
        }
        let ende = sim.sim_ms + citysimulation::config::DAY;
        while sim.sim_ms < ende {
            sim.step(600_000.0);
        }
    }
    let v = json(call(&app, "/api/politik", &[]).await).await;
    assert_eq!(v["aktiv"], true);
    assert_eq!(v["rat"].as_array().unwrap().len(), 3);
    assert!(!v["rat"][0]["wissen"].as_array().unwrap().is_empty());
    let s = json(call(&app, "/api/statistik", &[]).await).await;
    assert_eq!(s["stats"]["politik"]["sitze"], 3);
}

#[tokio::test]
async fn each_city_has_its_own_prefix_and_the_first_is_the_default() {
    let a = app("staedte");
    let cfg = Config {
        seed: Some(43),
        stadt_name: "Zweitstadt".into(),
        start_einwohner: 8,
        ..Config::default()
    };
    let mut sim = Simulation::new(cfg, Box::new(test_clock()), Box::new(|_| {}));
    sim.init(None);
    let zweite = a.welt.add(sim);
    assert_eq!(zweite.id, 2);
    let v = json(call(&a, "/stadt/2/api/status", &[]).await).await;
    assert_eq!(v["stadt"], "Zweitstadt");
    assert_eq!(v["id"], 2);
    assert_eq!(v["staedte"], 2);
    let v = json(call(&a, "/api/status", &[]).await).await;
    assert_eq!(v["stadt"], "Teststadt");
    let v = json(call(&a, "/stadt/1/api/ereignisse?n=5", &[]).await).await;
    assert!(v.is_object() || v.is_array());
    let list = json(call(&a, "/api/staedte", &[]).await).await;
    assert_eq!(list["staedte"].as_array().unwrap().len(), 2);
    assert_eq!(list["staedte"][1]["name"], "Zweitstadt");
    let res = call(&a, "/stadt/9/api/status", &[]).await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn city_prefix_without_slash_redirects_and_serves_the_page() {
    let a = app("prefix-page");
    let res = call(&a, "/stadt/1", &[]).await;
    assert_eq!(res.status(), StatusCode::PERMANENT_REDIRECT);
    assert_eq!(res.headers()[header::LOCATION], "/stadt/1/");
    let res = call(&a, "/stadt/1/", &[]).await;
    assert_eq!(res.status(), StatusCode::OK);
    let res = call(&a, "/stadt/1/js/main.js", &[]).await;
    assert_eq!(res.status(), StatusCode::OK);
    let res = call(&a, "/stadt/7/", &[]).await;
    assert_eq!(
        res.status(),
        StatusCode::FOUND,
        "unbekannte Stadt führt zur ersten"
    );
    assert_eq!(res.headers()[header::LOCATION], "/");
}

#[tokio::test]
async fn without_a_city_the_page_leads_to_setup_and_status_stays_healthy() {
    let cfg = Config::default();
    let dir = std::env::temp_dir().join(format!("citysim-api-leer-{}", std::process::id()));
    let welt = empty_world(&cfg, &dir);
    let r = router(AppState::new(
        StaticFiles::new(&PathBuf::from(env!("CARGO_MANIFEST_DIR"))),
        welt,
    ));
    let get = |p: &'static str| {
        r.clone()
            .oneshot(Request::builder().uri(p).body(Body::empty()).unwrap())
    };
    let res = get("/").await.unwrap();
    assert_eq!(res.status(), StatusCode::FOUND);
    assert_eq!(res.headers()[header::LOCATION], "/einrichtung.html");
    let res = get("/api/status").await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let v = json(res).await;
    assert_eq!(v["einrichtung"], true);
    let res = get("/api/statistik").await.unwrap();
    assert_eq!(res.status(), StatusCode::SERVICE_UNAVAILABLE);
    let res = get("/events").await.unwrap();
    assert_eq!(res.status(), StatusCode::SERVICE_UNAVAILABLE);
}

/// Leere Welt wie nach dem ersten Start, mit Kennwort.
fn setup_app(name: &str) -> TestApp {
    let cfg = Config {
        seed: Some(42),
        admin_kennwort: Some("geheim".into()),
        ..Config::default()
    };
    let data_dir =
        std::env::temp_dir().join(format!("citysim-setup-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data_dir);
    let welt = empty_world(&cfg, &data_dir);
    let router = router(AppState::new(
        StaticFiles::new(&PathBuf::from(env!("CARGO_MANIFEST_DIR"))),
        welt.clone(),
    ));
    TestApp {
        router,
        sim: Arc::new(Mutex::new(Simulation::new(
            cfg,
            Box::new(test_clock()),
            Box::new(|_| {}),
        ))),
        hub: Hub::new(1),
        data_dir,
        welt,
    }
}

const ZWEI_STAEDTE: &str = r#"{"startStaedte":2,"vorlagen":[
  {"name":"Erststadt","wirtschaft":"kommunismus","einwohner":50,"bloecke":6,"steuer":10},
  {"name":"Zweitstadt","wirtschaft":"kapitalismus","einwohner":50,"bloecke":6,"steuer":20}]}"#;

#[tokio::test]
async fn setup_is_open_before_founding_and_needs_the_password_afterwards() {
    let a = setup_app("found");
    let v = json(call(&a, "/api/einrichtung", &[]).await).await;
    assert_eq!(v["gegruendet"], false);
    assert_eq!(v["kennwortNoetig"], false);
    assert_eq!(v["einstellungen"]["speicherMinuten"], 60);
    let res = post(&a, "/api/einrichtung/gruenden", ZWEI_STAEDTE).await;
    assert_eq!(res.status(), StatusCode::OK);
    let v = json(res).await;
    assert_eq!(v["staedte"].as_array().unwrap().len(), 2);
    assert_eq!(v["staedte"][1]["name"], "Zweitstadt");
    assert_eq!(v["kennwortNoetig"], true);
    assert_eq!(
        v["spielstaende"].as_array().unwrap().len(),
        1,
        "gleich gesichert"
    );
    let res = post(&a, "/api/einrichtung/einstellungen", r#"{"cpuProzent":50}"#).await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    let res = post(
        &a,
        "/api/einrichtung/einstellungen",
        r#"{"cpuProzent":50,"speicherMinuten":0,"kennwort":"geheim"}"#,
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    let v = json(res).await;
    assert_eq!(v["einstellungen"]["cpuProzent"], 50.0);
    assert_eq!(v["einstellungen"]["speicherMinuten"], 1);
    let s = a.welt.stadt(Some(2)).unwrap();
    assert_eq!(s.sim.lock().unwrap().cfg.cpu_limit_prozent, 25.0);
    let res = post(
        &a,
        "/api/einrichtung/einstellungen",
        r#"{"maxStaedte":1,"kennwort":"geheim"}"#,
    )
    .await;
    assert_eq!(
        res.status(),
        StatusCode::CONFLICT,
        "Obergrenze nur nach oben"
    );
    let res = post(&a, "/api/einrichtung/gruenden", r#"{"kennwort":"geheim"}"#).await;
    assert_eq!(res.status(), StatusCode::CONFLICT, "es laufen schon Städte");
}

#[tokio::test]
async fn setup_changes_the_tft_rest_mode_and_api_v1_shows_it() {
    let a = setup_app("tft");
    let v = json(call(&a, "/api/v1/anzeige", &[]).await).await;
    assert_eq!(v["ruhe"]["aktiv"], true);
    assert_eq!(v["ruhe"]["art"], "standby");
    assert_eq!(v["ruhe"]["minuten"], 120);
    let v = json(call(&a, "/api/einrichtung", &[]).await).await;
    assert_eq!(v["einstellungen"]["tft"]["ruheArt"], "standby");
    post(&a, "/api/einrichtung/gruenden", ZWEI_STAEDTE).await;
    let body = r#"{"tft":{"ruheAktiv":true,"ruheArt":"bildschirmschoner","ruheMinuten":5}}"#;
    let res = post(&a, "/api/einrichtung/einstellungen", body).await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    let body = r#"{"kennwort":"geheim","tft":{"ruheAktiv":true,"ruheArt":"bildschirmschoner","ruheMinuten":5}}"#;
    let res = post(&a, "/api/einrichtung/einstellungen", body).await;
    assert_eq!(res.status(), StatusCode::OK);
    let v = json(res).await;
    assert_eq!(v["einstellungen"]["tft"]["ruheMinuten"], 5);
    let v = json(call(&a, "/api/v1/anzeige", &[]).await).await;
    assert_eq!(v["ruhe"]["art"], "bildschirmschoner");
    assert_eq!(v["ruhe"]["minuten"], 5);
    let body =
        r#"{"kennwort":"geheim","tft":{"ruheAktiv":false,"ruheArt":"standby","ruheMinuten":0}}"#;
    post(&a, "/api/einrichtung/einstellungen", body).await;
    let v = json(call(&a, "/api/v1/anzeige", &[]).await).await;
    assert_eq!(v["ruhe"]["aktiv"], false);
    assert_eq!(v["ruhe"]["minuten"], 1, "auf 1 Minute begrenzt");
    let gespeichert = std::fs::read_to_string(a.data_dir.join("einstellungen.json")).unwrap();
    assert!(
        gespeichert.contains("\"ruheAktiv\": false") || gespeichert.contains("\"ruheAktiv\":false")
    );
}

#[tokio::test]
async fn setup_saves_restarts_and_loads_a_save_again() {
    let a = setup_app("load");
    post(&a, "/api/einrichtung/gruenden", ZWEI_STAEDTE).await;
    let pw = r#"{"kennwort":"geheim"}"#;
    let v = json(post(&a, "/api/einrichtung/speichern", pw).await).await;
    assert_eq!(v["spielstaende"].as_array().unwrap().len(), 2);
    let v = json(post(&a, "/api/einrichtung/neu", pw).await).await;
    assert_eq!(v["staedte"].as_array().unwrap().len(), 0);
    assert_eq!(v["gegruendet"], true);
    let res = call(&a, "/", &[]).await;
    assert_eq!(res.headers()[header::LOCATION], "/einrichtung.html");
    let saves = v["spielstaende"].as_array().unwrap().clone();
    assert_eq!(saves.len(), 3, "beim Beenden gesichert");
    assert_eq!(saves[0]["staedte"][0]["name"], "Erststadt");
    let datei = saves[2]["datei"].as_str().unwrap();
    let body = format!(r#"{{"kennwort":"geheim","datei":"{datei}"}}"#);
    let res = post(&a, "/api/einrichtung/laden", &body).await;
    assert_eq!(res.status(), StatusCode::OK);
    let v = json(res).await;
    assert_eq!(v["staedte"].as_array().unwrap().len(), 2);
    let res = post(
        &a,
        "/api/einrichtung/laden",
        r#"{"kennwort":"geheim","datei":"../einstellungen.json"}"#,
    )
    .await;
    assert_eq!(res.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn save_error_pauses_until_continue_succeeds() {
    let a = setup_app("pause");
    post(&a, "/api/einrichtung/gruenden", ZWEI_STAEDTE).await;
    let dir = a.data_dir.join("spielstaende");
    std::fs::remove_dir_all(&dir).unwrap();
    std::fs::write(&dir, b"keine Ordner mehr").unwrap();
    let pw = r#"{"kennwort":"geheim"}"#;
    let res = post(&a, "/api/einrichtung/speichern", pw).await;
    assert_eq!(res.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let v = json(call(&a, "/api/einrichtung", &[]).await).await;
    assert!(v["speicher"]["pausiert"]
        .as_str()
        .unwrap()
        .contains("Speichern fehlgeschlagen"));
    let st = json(call(&a, "/api/status", &[]).await).await;
    assert_eq!(st["pausiert"], true);
    let res = post(&a, "/api/einrichtung/fortsetzen", pw).await;
    assert_eq!(
        res.status(),
        StatusCode::INTERNAL_SERVER_ERROR,
        "noch nicht behoben"
    );
    std::fs::remove_file(&dir).unwrap();
    let res = post(&a, "/api/einrichtung/fortsetzen", pw).await;
    assert_eq!(res.status(), StatusCode::OK);
    let v = json(res).await;
    assert!(v["speicher"]["pausiert"].is_null());
    assert_eq!(v["spielstaende"].as_array().unwrap().len(), 1);
}

/// Kopiert die ersten Einwohner jeder Stadt als Reisende (ohne sie zu entfernen).
fn send_travellers(welt: &Welt, je_stadt: usize) {
    for s in welt.staedte() {
        let mut sim = s.sim.lock().unwrap();
        let neu: Vec<Reisender> = sim
            .residents
            .values()
            .take(je_stadt)
            .map(|r| Reisender {
                vn: r.vn.clone(),
                nn: r.nn.clone(),
                w: r.w,
                geb: r.geb,
                tod: r.tod,
                eig: r.eig,
                id: r.id,
                gruppe: r.id,
                partner: None,
                stand: Familienstand::default(),
                eltern: Vec::new(),
                gen: r.gen,
            })
            .collect();
        sim.life.reisende.extend(neu);
    }
}

#[tokio::test]
async fn setup_founds_the_follow_up_city_after_confirmation() {
    let a = setup_app("folgestadt");
    post(&a, "/api/einrichtung/gruenden", ZWEI_STAEDTE).await;
    let pw = r#"{"kennwort":"geheim"}"#;
    let v = json(call(&a, "/api/einrichtung", &[]).await).await;
    assert!(v["folgestadt"].is_null());
    let res = post(&a, "/api/einrichtung/folgestadt", pw).await;
    assert_eq!(res.status(), StatusCode::CONFLICT, "noch niemand reist");
    send_travellers(&a.welt, 30);
    let v = json(call(&a, "/api/einrichtung", &[]).await).await;
    let f = &v["folgestadt"];
    assert_eq!(f["reisende"], 60);
    assert_eq!(f["bereit"], true);
    assert_eq!(f["herkunft"].as_array().unwrap().len(), 2);
    assert!(f["vorschlag"]["name"].as_str().unwrap().starts_with("Neu-"));
    let res = post(&a, "/api/einrichtung/folgestadt", r#"{"name":"Hafen"}"#).await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    let res = post(
        &a,
        "/api/einrichtung/folgestadt",
        r#"{"kennwort":"geheim","name":"Hafen","steuer":15}"#,
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    let v = json(res).await;
    let staedte = v["staedte"].as_array().unwrap();
    assert_eq!(staedte.len(), 3);
    assert_eq!(staedte[2]["name"], "Hafen");
    assert_eq!(staedte[2]["einwohner"], 60);
    assert!(v["folgestadt"].is_null());
    assert_eq!(
        v["spielstaende"].as_array().unwrap().len(),
        2,
        "gleich gesichert"
    );
    let res = call(&a, "/stadt/3/api/status", &[]).await;
    assert_eq!(res.status(), StatusCode::OK);
}

#[tokio::test]
async fn api_v1_is_read_only_with_open_cors() {
    let a = app("v1-read");
    let res = call(&a, "/api/v1", &[]).await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN], "*");
    let v = json(res).await;
    assert_eq!(v["version"], "1.4");
    assert!(v["serverzeit"].as_i64().unwrap() > 0);
    assert_eq!(v["endpunkte"].as_array().unwrap().len(), 15);
    let res = post(&a, "/api/v1/staedte", "{}").await;
    assert_eq!(res.status(), StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(res.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN], "*");
    let res = post(&a, "/api/v1", "{}").await;
    assert_eq!(res.status(), StatusCode::METHOD_NOT_ALLOWED);
    let req = Request::builder()
        .method("OPTIONS")
        .uri("/api/v1/katalog")
        .body(Body::empty())
        .unwrap();
    let res = a.router.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    assert!(res.headers()[header::ACCESS_CONTROL_ALLOW_HEADERS]
        .to_str()
        .unwrap()
        .contains("X-Api-Schluessel"));
    let res = call(&a, "/api/v1/gibtsnicht", &[]).await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn api_v1_serves_city_data() {
    let a = app("v1-data");
    let v = json(call(&a, "/api/v1/staedte", &[]).await).await;
    assert_eq!(v["staedte"][0]["id"], 1);
    assert_eq!(v["staedte"][0]["name"], "Teststadt");
    let v = json(call(&a, "/api/v1/staedte/1/gebaeude", &[]).await).await;
    let g = &v["gebaeude"][0];
    assert!(g["typ"].is_string() && g["x"].is_number() && g["drehung"].is_number());
    let v = json(call(&a, "/api/v1/staedte/1/karte", &[]).await).await;
    assert!(v["raster"].as_array().unwrap().len() > 20);
    let v = json(call(&a, "/api/v1/staedte/1/verkehr", &[]).await).await;
    assert_eq!(v["linien"][0]["typ"], "zug_ring");
    let v = json(call(&a, "/api/v1/staedte/1/zustand", &[]).await).await;
    assert!(v["uhr"]["uhr"].is_string());
    let v = json(call(&a, "/api/v1/staedte/1/anzeige", &[]).await).await;
    assert_eq!(v["id"], 1);
    assert_eq!(v["stadt"], "Teststadt");
    assert!(v["karte"]["raster"].as_array().unwrap().len() > 20);
    assert!(v["lage"]["text"].is_string());
    let res = call(&a, "/api/v1/staedte/7/anzeige", &[]).await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
    let pid = *a.sim.lock().unwrap().residents.keys().next().unwrap();
    let res = call(&a, &format!("/api/v1/staedte/1/personen/{pid}"), &[]).await;
    assert_eq!(res.status(), StatusCode::OK);
    let res = call(&a, "/api/v1/staedte/1/personen/999999", &[]).await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
    let res = call(&a, "/api/v1/staedte/7/karte", &[]).await;
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
    let v = json(call(&a, "/api/v1/katalog", &[]).await).await;
    assert!(v["gebaeude"].as_array().unwrap().len() > 20);
    let v = json(call(&a, "/api/v1/beschreibung", &[]).await).await;
    assert_eq!(v["openapi"], "3.0.3");
}

#[tokio::test]
async fn api_v1_key_is_required_when_set() {
    let cfg = Config {
        seed: Some(42),
        start_einwohner: 8,
        api_schluessel: Some("abc".into()),
        ..Config::default()
    };
    let dir = std::env::temp_dir().join(format!("citysim-api-key-{}", std::process::id()));
    let welt = empty_world(&cfg, &dir);
    let mut sim = Simulation::new(cfg, Box::new(test_clock()), Box::new(|_| {}));
    sim.init(None);
    welt.add(sim);
    let r = router(AppState::new(
        StaticFiles::new(&PathBuf::from(env!("CARGO_MANIFEST_DIR"))),
        welt,
    ));
    let get = |p: &str, key: Option<&str>| {
        let mut b = Request::builder().uri(p);
        if let Some(k) = key {
            b = b.header("X-Api-Schluessel", k);
        }
        r.clone().oneshot(b.body(Body::empty()).unwrap())
    };
    let res = get("/api/v1/staedte", None).await.unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(res.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN], "*");
    assert_eq!(
        get("/api/v1/staedte", Some("falsch"))
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        get("/api/v1/staedte", Some("abc")).await.unwrap().status(),
        StatusCode::OK
    );
    assert_eq!(
        get("/api/v1/staedte?schluessel=abc", None)
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        get("/api/status", None).await.unwrap().status(),
        StatusCode::OK,
        "Ansicht ohne Schlüssel"
    );
    assert_eq!(
        get("/api/v1/welt/anzeige", None).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        get("/api/welt/anzeige", None).await.unwrap().status(),
        StatusCode::OK,
        "die eigene Städteübersicht ohne Schlüssel"
    );
}

#[tokio::test]
async fn api_v1_stream_sends_clock_then_changes_in_api_format() {
    use citysimulation::server::welt::Takt;
    let a = app("v1-strom");
    let res = call(&a, "/api/v1/staedte/1/strom", &[]).await;
    assert_eq!(res.status(), StatusCode::OK);
    let mut body = res.into_body().into_data_stream();
    let mut text = String::new();
    while !text.contains("event: wetter") {
        let chunk = body.next().await.unwrap().unwrap();
        text.push_str(&String::from_utf8_lossy(&chunk));
    }
    assert!(text.contains("event: uhr"));
    let mut takt = Takt::new(0, 0);
    let mut t = 0;
    let mut seen = String::new();
    for _ in 0..80 {
        t += 30_000;
        takt.run(&a.welt, t, 0, 0, &|| 0);
        while let Ok(Some(Ok(chunk))) =
            tokio::time::timeout(std::time::Duration::from_millis(5), body.next()).await
        {
            seen.push_str(&String::from_utf8_lossy(&chunk));
        }
        if seen.contains("event: figur\n") {
            break;
        }
    }
    assert!(seen.contains("event: figur\n"), "Figuren im API-Format");
    assert!(!seen.contains("event: a\n"), "keine Browser-Nachrichten");
}

#[tokio::test]
async fn the_world_display_delivers_every_city_in_one_request() {
    let a = app("welt-anzeige");
    for (seed, name) in [(43, "Zweitstadt"), (44, "Drittstadt")] {
        let cfg = Config {
            seed: Some(seed),
            stadt_name: name.into(),
            start_einwohner: 8,
            ..Config::default()
        };
        let mut sim = Simulation::new(cfg, Box::new(test_clock()), Box::new(|_| {}));
        sim.init(None);
        a.welt.add(sim);
    }
    let res = call(&a, "/api/v1/welt/anzeige", &[]).await;
    assert_eq!(res.status(), StatusCode::OK);
    let v = json(res).await;
    assert_eq!(v["modus"], "normal");
    assert_eq!(v["abrufSekunden"], 15);
    let staedte = v["staedte"].as_array().unwrap();
    let namen: Vec<&str> = staedte
        .iter()
        .map(|s| s["stadt"].as_str().unwrap())
        .collect();
    assert_eq!(namen, ["Teststadt", "Zweitstadt", "Drittstadt"]);
    for s in staedte {
        let einzeln =
            json(call(&a, &format!("/api/v1/staedte/{}/anzeige", s["id"]), &[]).await).await;
        assert_eq!(s["karte"]["raster"], einzeln["karte"]["raster"]);
        assert_eq!(s["einwohner"], einzeln["einwohner"]);
    }
    assert_eq!(
        json(call(&a, "/api/welt/anzeige", &[]).await).await["staedte"],
        v["staedte"]
    );
    let res = call(&a, "/api/v1/welt/staedte/1/verlauf", &[]).await;
    assert_eq!(
        res.status(),
        StatusCode::NOT_FOUND,
        "Verlauf nur im Schnelldurchlauf"
    );
    let beschreibung = json(call(&a, "/api/v1/beschreibung", &[]).await).await;
    assert!(beschreibung["paths"]["/welt/anzeige"].is_object());
}

const SCHNELL: &str = r#"{"jahre":500,"startStaedte":2,"cpuProzent":10,"seed":5,"staedte":[
  {"name":"Alpha","wirtschaft":"zufaellig","einwohner":50,"bloecke":6,"steuer":10,"forschungswahl":"einwohner"},
  {"name":"Beta","wirtschaft":"anarchie","einwohner":50,"bloecke":6,"steuer":10,"forschungswahl":"hand"}]}"#;

async fn schnell_tag(a: &TestApp) -> u64 {
    let v = json(call(a, "/api/schnelldurchlauf", &[]).await).await;
    v["lauf"]["tag"].as_u64().unwrap_or(0)
}

#[tokio::test]
async fn a_fast_run_starts_shows_nine_in_the_morning_and_reports_after_cancelling() {
    let a = setup_app("schnell");
    let res = post(&a, "/api/einrichtung/schnelldurchlauf/start", SCHNELL).await;
    assert_eq!(res.status(), StatusCode::OK);
    let v = json(res).await;
    assert_eq!(v["schnelldurchlauf"]["aktiv"], true);
    assert_eq!(v["staedte"].as_array().unwrap().len(), 2);
    assert_eq!(v["staedte"][1]["wirtschaft"], "anarchie");
    assert_eq!(
        v["schnelldurchlauf"]["einstellungen"]["staedte"][1]["forschungswahl"],
        "buergermeister"
    );
    // warten, bis ein Tag gerechnet ist
    for _ in 0..200 {
        if schnell_tag(&a).await > 0 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(schnell_tag(&a).await > 0);
    let z = json(call(&a, "/api/v1/staedte/1/zustand", &[]).await).await;
    assert_eq!(z["uhr"]["uhr"], "09:00");
    assert_eq!(z["uhr"]["nacht"], false);
    let s = json(call(&a, "/stadt/1/api/statistik", &[]).await).await;
    assert_eq!(s["stats"]["zeit"]["tageszeit"], 9.0);
    assert_eq!(s["stats"]["zeit"]["schnelldurchlauf"], true);
    // Speichern wie im Normalbetrieb gibt es nicht, Pause braucht das Kennwort
    let res = post(&a, "/api/einrichtung/speichern", r#"{"kennwort":"geheim"}"#).await;
    assert_eq!(res.status(), StatusCode::CONFLICT);
    let res = post(
        &a,
        "/api/einrichtung/schnelldurchlauf/pause",
        r#"{"pause":true}"#,
    )
    .await;
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    let res = post(
        &a,
        "/api/einrichtung/schnelldurchlauf/pause",
        r#"{"pause":true,"kennwort":"geheim"}"#,
    )
    .await;
    let v = json(res).await;
    assert_eq!(v["schnelldurchlauf"]["lauf"]["status"], "pausiert");
    // die 2D-Übersicht ist die Hauptansicht, mit Gründungsaufnahme je Stadt
    let res = call(&a, "/", &[]).await;
    assert_eq!(res.status(), StatusCode::FOUND);
    assert_eq!(res.headers()[header::LOCATION], "/staedte.html");
    let res = call(&a, "/stadt/1/", &[]).await;
    assert_eq!(res.status(), StatusCode::OK, "3D-Ansicht bleibt offen");
    let w = json(call(&a, "/api/welt/anzeige", &[]).await).await;
    assert_eq!(w["modus"], "schnelldurchlauf");
    assert_eq!(w["abrufSekunden"], 2);
    assert_eq!(w["kopf"]["status"], "pausiert");
    assert_eq!(w["staedte"].as_array().unwrap().len(), 2);
    assert_eq!(w["orte"].as_array().unwrap().len(), 2);
    let verlauf = json(call(&a, "/api/welt/staedte/1/verlauf", &[]).await).await;
    assert_eq!(verlauf["name"], "Alpha");
    assert_eq!(verlauf["aufnahmen"][0], 0);
    let teil = json(call(&a, "/api/v1/welt/staedte/2/aufnahmen?ab=0&anzahl=5", &[]).await).await;
    let aufnahme = &teil["aufnahmen"][0];
    assert_eq!(aufnahme["jahr"], 0);
    assert_eq!(
        aufnahme["raster"].as_array().unwrap().len() as u64,
        aufnahme["groesse"].as_u64().unwrap()
    );
    let res = post(
        &a,
        "/api/einrichtung/schnelldurchlauf/abbrechen",
        r#"{"kennwort":"geheim"}"#,
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    let b = json(call(&a, "/api/schnelldurchlauf/bericht", &[]).await).await;
    assert_eq!(b["lauf"]["status"], "abgebrochen");
    assert_eq!(b["staedte"].as_array().unwrap().len(), 2);
    assert_eq!(b["staedte"][0]["name"], "Alpha");
    let ordner = std::fs::read_dir(a.data_dir.join("ergebnisse"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    for f in ["bericht.json", "staedte.csv", "jahre.csv"] {
        assert!(ordner.join(f).exists(), "{f} fehlt");
    }
    // danach: neu beginnen ohne Speichern der Lauf-Städte
    let res = post(&a, "/api/einrichtung/neu", r#"{"kennwort":"geheim"}"#).await;
    assert_eq!(res.status(), StatusCode::OK);
    let v = json(res).await;
    assert_eq!(v["schnelldurchlauf"]["aktiv"], false);
    assert_eq!(v["staedte"].as_array().unwrap().len(), 0);
}
