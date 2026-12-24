//! HTTP-Routen: Live-Datenstrom, Abfragen und die Webseite.
//!
//! Jede Stadt ist unter `/stadt/<nr>/` erreichbar; die Webseite benutzt nur relative
//! Pfade, daher gelten dort alle Abfragen für diese Stadt. Ohne Präfix gilt die erste
//! Stadt. Läuft keine Stadt, führt `/` zur Einrichtungsseite.

use crate::server::export::{city_export_dir, export_files, write_files_to};
use crate::server::hub::RETRY;
use crate::server::ticker::json_frame;
use crate::server::web::{content_type, StaticFiles};
use crate::server::welt::{pause_frame, Stadt, Welt};
use crate::sim::model::History;
use crate::sim::stats::Stats;
use crate::sim::Simulation;
use crate::util::r2;
use axum::body::{Body, Bytes};
use axum::extract::{FromRequestParts, Path as UrlPath, Query, Request, State};
use axum::http::request::Parts;
use axum::http::{header, HeaderMap, Method, Response, StatusCode, Uri};
use axum::routing::{any, get, post};
use axum::Router;
use flate2::write::GzEncoder;
use flate2::Compression;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::io::Write;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;
use tower::ServiceExt;

pub type SharedSim = Arc<Mutex<Simulation>>;

/// Sperrt die Simulation; ein früherer Absturz im Takt sperrt sie nicht dauerhaft.
pub fn lock(sim: &SharedSim) -> MutexGuard<'_, Simulation> {
    sim.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone)]
pub struct AppState {
    pub web: Arc<StaticFiles>,
    pub welt: Arc<Welt>,
    pub started: Instant,
}

impl AppState {
    pub fn new(web: StaticFiles, welt: Arc<Welt>) -> Self {
        Self {
            web: Arc::new(web),
            welt,
            started: Instant::now(),
        }
    }
}

/// Stadt aus dem Pfad `/stadt/<nr>/…` (als Erweiterung der Anfrage).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StadtWahl(pub u32);

/// Zerlegt `/stadt/<nr>/rest` in Nummer und Rest (`""` ohne Schrägstrich am Ende).
pub fn split_city_prefix(path: &str) -> Option<(u32, &str)> {
    let rest = path.strip_prefix("/stadt/")?;
    let (nr, tail) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    if nr.is_empty() || nr.len() > 9 || !nr.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((nr.parse().ok()?, tail))
}

/// Die gewählte (oder erste) Stadt; ohne Stadt antwortet der Server mit 503.
pub struct CityRef(pub Arc<Stadt>);

fn no_city(gewaehlt: Option<u32>) -> Response<Body> {
    let (code, text) = match gewaehlt {
        Some(nr) => (StatusCode::NOT_FOUND, format!("Stadt {nr} gibt es nicht")),
        None => (
            StatusCode::SERVICE_UNAVAILABLE,
            "Es läuft keine Stadt – bitte auf der Einrichtungsseite gründen".to_string(),
        ),
    };
    send_json(
        &HeaderMap::new(),
        code,
        to_json(&json!({ "fehler": text, "einrichtung": "/einrichtung.html" })),
    )
}

impl FromRequestParts<AppState> for CityRef {
    type Rejection = Response<Body>;

    async fn from_request_parts(parts: &mut Parts, st: &AppState) -> Result<Self, Self::Rejection> {
        let id = parts.extensions.get::<StadtWahl>().map(|w| w.0);
        st.welt.stadt(id).map(CityRef).ok_or_else(|| no_city(id))
    }
}

/// Alle Routen; `/stadt/<nr>/…` wird auf die gleichen Routen für diese Stadt geleitet.
pub fn router(state: AppState) -> Router {
    let inner = city_routes(state);
    Router::new().fallback(dispatch).with_state(inner)
}

async fn dispatch(State(inner): State<Router>, mut req: Request) -> Response<Body> {
    let prefixed = split_city_prefix(req.uri().path()).map(|(nr, rest)| (nr, rest.to_string()));
    if let Some((nr, rest)) = prefixed {
        let query = req
            .uri()
            .query()
            .map(|q| format!("?{q}"))
            .unwrap_or_default();
        if rest.is_empty() {
            return redirect(
                &format!("/stadt/{nr}/{query}"),
                StatusCode::PERMANENT_REDIRECT,
            );
        }
        let Ok(uri) = format!("{rest}{query}").parse::<Uri>() else {
            return not_found();
        };
        *req.uri_mut() = uri;
        req.extensions_mut().insert(StadtWahl(nr));
    }
    match inner.oneshot(req).await {
        Ok(res) => res,
        Err(never) => match never {},
    }
}

fn redirect(to: &str, code: StatusCode) -> Response<Body> {
    Response::builder()
        .status(code)
        .header(header::LOCATION, to)
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::empty())
        .unwrap_or_default()
}

fn city_routes(state: AppState) -> Router {
    Router::new()
        .route("/events", get(events))
        .route("/api/info", any(info))
        .route("/api/status", any(status))
        .route("/api/statistik", any(statistik))
        .route("/api/export", any(export))
        .route("/api/forschung", get(forschung))
        .route("/api/endauswertung", get(endauswertung))
        .route("/api/forschung/wahl", post(forschung_wahl))
        .route("/api/tempo", get(tempo).post(tempo_wahl))
        .route("/api/ereignisse", get(ereignisse))
        .route("/api/politik", get(politik))
        .route("/export/{name}", get(export_file))
        .route("/api/staedte", get(staedte))
        .merge(crate::server::setup::routes())
        .merge(crate::server::uebersicht::routes())
        .merge(crate::server::api_v1::routes(state.clone()))
        .fallback(fallback)
        .with_state(state)
}

fn text_response(status: StatusCode, text: &'static str) -> Response<Body> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(Body::from(text))
        .unwrap_or_default()
}

pub fn not_found() -> Response<Body> {
    text_response(StatusCode::NOT_FOUND, "Nicht gefunden")
}

fn internal_error() -> Response<Body> {
    text_response(StatusCode::INTERNAL_SERVER_ERROR, "Interner Fehler")
}

fn accepts_gzip(headers: &HeaderMap) -> bool {
    headers
        .get(header::ACCEPT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.split(',').any(|p| p.trim().starts_with("gzip")))
        .unwrap_or(false)
}

/// JSON-Antwort; größere Antworten werden komprimiert, wenn der Browser es kann.
pub fn send_json(headers: &HeaderMap, status: StatusCode, body: Vec<u8>) -> Response<Body> {
    let builder = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/json; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store");
    if body.len() > 2048 && accepts_gzip(headers) {
        let mut enc = GzEncoder::new(Vec::with_capacity(body.len() / 4), Compression::new(4));
        if enc.write_all(&body).is_ok() {
            if let Ok(gz) = enc.finish() {
                return builder
                    .header(header::CONTENT_ENCODING, "gzip")
                    .body(Body::from(gz))
                    .unwrap_or_default();
            }
        }
    }
    builder.body(Body::from(body)).unwrap_or_default()
}

pub fn to_json<T: Serialize>(v: &T) -> Vec<u8> {
    serde_json::to_vec(v).unwrap_or_else(|_| b"null".to_vec())
}

/// Führt `f` mit gesperrter Simulation außerhalb der Webserver-Threads aus.
pub async fn with_sim<T, F>(city: &Stadt, f: F) -> Option<T>
where
    T: Send + 'static,
    F: FnOnce(&mut Simulation) -> T + Send + 'static,
{
    let sim = city.sim.clone();
    tokio::task::spawn_blocking(move || f(&mut lock(&sim)))
        .await
        .ok()
}

async fn events(State(st): State<AppState>, CityRef(city): CityRef) -> Response<Body> {
    let hub = city.hub.clone();
    let pause = st.welt.speicherstand().pausiert;
    // Startbild und Anmeldung unter derselben Sperre: keine Änderung geht verloren
    let stream = with_sim(&city, move |sim| {
        let mut first = vec![
            Bytes::from_static(RETRY.as_bytes()),
            json_frame("init", &sim.client_init()),
            json_frame("w", sim.current_weather()),
        ];
        if let Some(fehler) = pause {
            first.push(pause_frame(Some(&fehler)));
        }
        hub.subscribe(first)
    })
    .await;
    let Some(stream) = stream else {
        return internal_error();
    };
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/event-stream; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-cache, no-transform")
        .header("X-Accel-Buffering", "no")
        .body(Body::from_stream(stream))
        .unwrap_or_default()
}

#[derive(Deserialize)]
struct InfoQuery {
    typ: Option<String>,
    id: Option<String>,
}

async fn info(
    CityRef(city): CityRef,
    Query(q): Query<InfoQuery>,
    headers: HeaderMap,
) -> Response<Body> {
    let typ = q.typ.unwrap_or_default();
    let id = q.id.unwrap_or_default();
    let Some(found) = with_sim(&city, move |sim| sim.info(&typ, &id)).await else {
        return internal_error();
    };
    match found {
        Some(v) => send_json(&headers, StatusCode::OK, to_json(&v)),
        None => send_json(
            &headers,
            StatusCode::NOT_FOUND,
            to_json(&json!({ "fehler": "nicht gefunden" })),
        ),
    }
}

/// Zustand der gewählten Stadt; ohne Stadt trotzdem 200 (Gesundheitsprüfung).
async fn status(State(st): State<AppState>, req: Request) -> Response<Body> {
    let headers = req.headers().clone();
    let uptime = st.started.elapsed().as_secs_f64().round() as u64;
    let gewaehlt = req.extensions().get::<StadtWahl>().map(|w| w.0);
    let pausiert = st.welt.pausiert();
    let Some(city) = st.welt.stadt(gewaehlt) else {
        if gewaehlt.is_some() {
            return no_city(gewaehlt);
        }
        return send_json(
            &headers,
            StatusCode::OK,
            to_json(&json!({
                "stadt": null,
                "staedte": 0,
                "einrichtung": true,
                "pausiert": pausiert,
                "laufzeitS": uptime,
            })),
        );
    };
    let clients = city.hub.clients();
    let staedte = st.welt.anzahl();
    let id = city.id;
    let body = with_sim(&city, move |sim| {
        to_json(&json!({
            "id": id,
            "staedte": staedte,
            "pausiert": pausiert,
            "stadt": sim.cfg.stadt_name,
            "einwohner": sim.residents.len(),
            "gebaeude": sim.buildings.len(),
            "tag": sim.day_index() + 1,
            "clients": clients,
            "cpuProzent": r2(sim.perf.cpu),
            "cpuLimitProzent": sim.cfg.cpu_limit_prozent,
            "zeitraffer": sim.cfg.zeitraffer,
            "testTempo": sim.tempo,
            "laufzeitS": uptime,
        }))
    })
    .await;
    match body {
        Some(b) => send_json(&headers, StatusCode::OK, b),
        None => internal_error(),
    }
}

#[derive(Serialize)]
struct Statistik<'a> {
    stats: Stats,
    historie: &'a History,
}

async fn statistik(CityRef(city): CityRef, headers: HeaderMap) -> Response<Body> {
    let body = with_sim(&city, |sim| {
        to_json(&Statistik {
            stats: sim.compute_stats(),
            historie: &sim.history,
        })
    })
    .await;
    match body {
        Some(b) => send_json(&headers, StatusCode::OK, b),
        None => internal_error(),
    }
}

/// Technologiebaum mit Stand je Stufe.
async fn forschung(CityRef(city): CityRef, headers: HeaderMap) -> Response<Body> {
    match with_sim(&city, |sim| to_json(&sim.research_view())).await {
        Some(b) => send_json(&headers, StatusCode::OK, b),
        None => internal_error(),
    }
}

/// Endauswertung der Stadt (nach dem Aussterben endgültig, vorher Zwischenstand).
async fn endauswertung(CityRef(city): CityRef, headers: HeaderMap) -> Response<Body> {
    match with_sim(&city, |sim| to_json(&sim.final_report())).await {
        Some(b) => send_json(&headers, StatusCode::OK, b),
        None => internal_error(),
    }
}

#[derive(Deserialize)]
struct Wahl {
    id: String,
    #[serde(default)]
    schluessel: Option<String>,
}

/// Wählt die nächste Forschung: `{"id":"T1"}`, mit `FORSCHUNG_SCHLUESSEL` zusätzlich
/// `"schluessel"` (oder Kopfzeile `X-Forschung-Schluessel`).
async fn forschung_wahl(CityRef(city): CityRef, headers: HeaderMap, body: Bytes) -> Response<Body> {
    let fehler = |code: StatusCode, text: String| {
        send_json(
            &headers,
            code,
            to_json(&json!({ "ok": false, "fehler": text })),
        )
    };
    let Ok(wahl) = serde_json::from_slice::<Wahl>(&body) else {
        return fehler(
            StatusCode::BAD_REQUEST,
            "Erwartet JSON wie {\"id\":\"T1\"}".into(),
        );
    };
    let header_key = headers
        .get("x-forschung-schluessel")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let result = with_sim(&city, move |sim| {
        if let Some(want) = &sim.cfg.forschung_schluessel {
            let given = wahl.schluessel.or(header_key);
            if given.as_deref() != Some(want.as_str()) {
                return Err((
                    StatusCode::FORBIDDEN,
                    "Forschungsschlüssel fehlt oder ist falsch".to_string(),
                ));
            }
        }
        sim.select_by_hand(wahl.id.trim())
            .map(|()| to_json(&sim.research_view()))
            .map_err(|e| (StatusCode::CONFLICT, e))
    })
    .await;
    match result {
        Some(Ok(b)) => send_json(&headers, StatusCode::OK, b),
        Some(Err((code, text))) => fehler(code, text),
        None => internal_error(),
    }
}

#[derive(Deserialize)]
struct EreignisQuery {
    kat: Option<String>,
    n: Option<usize>,
}

/// Ereignislog: `?kat=katastrophe&n=200` (Standard alle Kategorien, 200 Einträge).
async fn ereignisse(
    CityRef(city): CityRef,
    Query(q): Query<EreignisQuery>,
    headers: HeaderMap,
) -> Response<Body> {
    let kat = match q.kat.as_deref().filter(|k| !k.is_empty()) {
        None => None,
        Some(k) => match crate::sim::model::Kat::parse(k) {
            Some(k) => Some(k),
            None => {
                return send_json(
                    &headers,
                    StatusCode::BAD_REQUEST,
                    to_json(&json!({ "fehler": format!("unbekannte Kategorie {k}") })),
                )
            }
        },
    };
    let n = q.n.unwrap_or(200).clamp(1, crate::sim::NEWS_MAX);
    match with_sim(&city, move |sim| to_json(&sim.event_log(kat, n))).await {
        Some(b) => send_json(&headers, StatusCode::OK, b),
        None => internal_error(),
    }
}

/// Politik: Stadtrat mit Wissen und Überzeugungen, Anträge mit Stimmen und Gründen.
async fn politik(CityRef(city): CityRef, headers: HeaderMap) -> Response<Body> {
    match with_sim(&city, |sim| to_json(&sim.politics_view())).await {
        Some(b) => send_json(&headers, StatusCode::OK, b),
        None => internal_error(),
    }
}

/// Stand des Test-Tempos.
async fn tempo(CityRef(city): CityRef, headers: HeaderMap) -> Response<Body> {
    match with_sim(&city, |sim| to_json(&sim.tempo_view())).await {
        Some(b) => send_json(&headers, StatusCode::OK, b),
        None => internal_error(),
    }
}

#[derive(Deserialize)]
struct TempoWahl {
    faktor: u32,
}

/// Stellt das Test-Tempo um: `{"faktor":50}` (1, 10, 50 … 100.000).
/// Mit `TEST_TEMPO=aus` oder mehreren Städten antwortet der Server mit 403.
async fn tempo_wahl(CityRef(city): CityRef, headers: HeaderMap, body: Bytes) -> Response<Body> {
    let fehler = |code: StatusCode, text: String| {
        send_json(
            &headers,
            code,
            to_json(&json!({ "ok": false, "fehler": text })),
        )
    };
    let Ok(wahl) = serde_json::from_slice::<TempoWahl>(&body) else {
        return fehler(
            StatusCode::BAD_REQUEST,
            "Erwartet JSON wie {\"faktor\":10}".into(),
        );
    };
    let result = with_sim(&city, move |sim| {
        let code = if sim.cfg.test_tempo {
            StatusCode::BAD_REQUEST
        } else {
            StatusCode::FORBIDDEN
        };
        sim.set_tempo(wahl.faktor)
            .map(|()| to_json(&sim.tempo_view()))
            .map_err(|e| (code, e))
    })
    .await;
    match result {
        Some(Ok(b)) => send_json(&headers, StatusCode::OK, b),
        Some(Err((code, text))) => fehler(code, text),
        None => internal_error(),
    }
}

/// Ordner für den Export dieser Stadt.
fn export_target(st: &AppState, city: &Stadt) -> std::path::PathBuf {
    let first = st.welt.stadt(None).map(|f| f.id) == Some(city.id);
    city_export_dir(&st.welt.data_dir, city.id, first)
}

async fn export(
    State(st): State<AppState>,
    CityRef(city): CityRef,
    headers: HeaderMap,
) -> Response<Body> {
    let Some(files) = with_sim(&city, |sim| export_files(sim)).await else {
        return internal_error();
    };
    let dir = export_target(&st, &city);
    let written = tokio::task::spawn_blocking(move || write_files_to(&dir, &files)).await;
    match written {
        Ok(Ok(res)) => send_json(
            &headers,
            StatusCode::OK,
            to_json(&json!({ "ok": true, "dir": res.dir, "files": res.files })),
        ),
        Ok(Err(e)) => send_json(
            &headers,
            StatusCode::INTERNAL_SERVER_ERROR,
            to_json(&json!({ "ok": false, "fehler": e.to_string() })),
        ),
        Err(_) => internal_error(),
    }
}

async fn export_file(
    State(st): State<AppState>,
    UrlPath(name): UrlPath<String>,
    req: Request,
) -> Response<Body> {
    let safe = !name.is_empty() && !name.contains(['/', '\\', '\0']) && name != ".." && name != ".";
    let gewaehlt = req.extensions().get::<StadtWahl>().map(|w| w.0);
    let city = st.welt.stadt(gewaehlt);
    if let (true, Some(city)) = (safe, city) {
        let file = export_target(&st, &city).join(&name);
        if let Ok(data) = tokio::fs::read(&file).await {
            return Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, content_type(&file))
                .header(header::CACHE_CONTROL, "no-cache")
                .body(Body::from(data))
                .unwrap_or_default();
        }
    }
    fallback(State(st), req).await
}

/// Alle Städte für den Umschalter in der Ansicht.
async fn staedte(State(st): State<AppState>, headers: HeaderMap) -> Response<Body> {
    let welt = st.welt.clone();
    let infos = tokio::task::spawn_blocking(
        move || json!({ "staedte": welt.infos(), "pausiert": welt.speicherstand().pausiert }),
    )
    .await;
    match infos {
        Ok(v) => send_json(&headers, StatusCode::OK, to_json(&v)),
        Err(_) => internal_error(),
    }
}

async fn fallback(State(st): State<AppState>, req: Request) -> Response<Body> {
    if req.method() == Method::GET || req.method() == Method::HEAD {
        let path = req.uri().path();
        if path == "/" || path == "/index.html" {
            let gewaehlt = req.extensions().get::<StadtWahl>().map(|w| w.0);
            // im Schnelldurchlauf ist die 2D-Übersicht die Hauptansicht (R27)
            if gewaehlt.is_none() && st.welt.schnellmodus() {
                return redirect("/staedte.html", StatusCode::FOUND);
            }
            if st.welt.stadt(gewaehlt).is_none() {
                let ziel = if gewaehlt.is_some() && st.welt.anzahl() > 0 {
                    "/"
                } else {
                    "/einrichtung.html"
                };
                return redirect(ziel, StatusCode::FOUND);
            }
        }
        if let Some(res) = st.web.serve(req.uri().path(), req.headers()).await {
            return res;
        }
    }
    not_found()
}
