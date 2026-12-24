//! Lesende API für VR-Openworld unter `/api/v1` (Spezifikation Einwohner, R10–R13).
//!
//! Die API liefert nur Daten (Katalogschlüssel, Stufe, Position, Drehung, Wege), keine
//! Modelle. Sie ist getrennt von den Abfragen der Browser-Ansicht und bleibt stabil,
//! wenn sich die Ansicht ändert.
//!
//! - nur `GET` (und `OPTIONS` für CORS); alles andere ergibt 405
//! - CORS ist offen (`Access-Control-Allow-Origin: *`)
//! - mit `API_SCHLUESSEL` nur mit Kopfzeile `X-Api-Schluessel` oder `?schluessel=`
//! - Koordinaten in Kacheln, Mittelpunkt der Karte = (0, 0); Drehung in Grad
//! - alle Zeiten sind Serverzeit in Millisekunden (Bewegungen und Fahrplan umgerechnet)

use crate::server::http::{send_json, to_json, with_sim, AppState};
use crate::server::hub::RETRY;
use crate::server::settings::TftEinstellungen;
use crate::server::ticker::json_frame;
use crate::server::uebersicht;
use crate::server::welt::Stadt;
use crate::sim::catalog::{self, CATALOG};
use crate::sim::disaster::Stufe;
use crate::sim::model::{Building, BuildingKind, Event};
use crate::sim::names::EMOTES;
use crate::sim::transit::LineKind;
use crate::sim::world::{BLOCK, DISTRICTS, MARGIN, PARK, PLOT};
use crate::sim::Simulation;
use axum::body::{Body, Bytes};
use axum::extract::{Path as UrlPath, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, Response, StatusCode};
use axum::middleware::{self, Next};
use axum::routing::{any, get};
use axum::Router;
use serde_json::{json, Value};
use std::sync::Arc;

pub const VERSION: &str = "1.4";
const PREFIX: &str = "/api/v1";

/// Endpunkte (Pfad unter /api/v1, Kurzbeschreibung) – Quelle für `/api/v1` und OpenAPI.
const ENDPUNKTE: &[(&str, &str)] = &[
    ("", "Version, Liste der Endpunkte, Serverzeit"),
    ("/katalog", "Gebäude-, Fahrzeug-, Figuren- und Emote-Typen mit Schlüssel, Name und Grundfläche"),
    ("/staedte", "alle Städte: id, Name, Status, Einwohner, Wirtschaftsart"),
    ("/staedte/{id}/karte", "Kartengröße, Straßenraster Kachel für Kachel, Viertel, Park, Gleise"),
    ("/staedte/{id}/gebaeude", "alle Gebäude mit Typ, Stufe, Position, Drehung, Viertel, Bewohnern, Arbeitern"),
    ("/staedte/{id}/verkehr", "Linien (Ringbahn, Straßenbahn) mit Gleisverlauf, Haltestellen und Fahrplan"),
    ("/staedte/{id}/zustand", "Uhrzeit, Tag, Jahr, Jahreszeit, Tag oder Nacht, Wetter, Luftqualität, Kennzahlen"),
    ("/staedte/{id}/anzeige", "Kurzfassung für kleine Anzeigen: wichtigste Kennzahlen und Karte mit Gebäudearten"),
    ("/anzeige", "Einstellungen der TFT-Anzeige: Standby oder Bildschirmschoner und Wartezeit"),
    ("/staedte/{id}/personen/{pid}", "Lebenslauf einer Person wie im Lebenslauf-Fenster"),
    ("/welt/anzeige", "alle Städte in einem Abruf: Kopf (Modus, Jahr, Restzeit, CPU, Zahl der Städte), Kacheln wie /staedte/{id}/anzeige, Orte auf der Weltkarte, beendete Städte"),
    ("/welt/staedte/{nr}/verlauf", "Schnelldurchlauf: Einwohner und Zufriedenheit je Jahr, Jahre der Kartenaufnahmen"),
    ("/welt/staedte/{nr}/aufnahmen", "Schnelldurchlauf: Kartenaufnahmen (alle 10 Jahre) ab einem Jahr, höchstens 100 je Abruf"),
    ("/staedte/{id}/strom", "Live-Datenstrom (Server-Sent Events): gebaeude, abriss, figur, figur_weg, emote, wetter, uhr, meldung, strassen, verkehr"),
    ("/beschreibung", "diese Beschreibung im OpenAPI-Format"),
];

pub fn routes(state: AppState) -> Router<AppState> {
    Router::new()
        .route(PREFIX, get(root))
        .route("/api/v1/katalog", get(katalog_route))
        .route("/api/v1/beschreibung", get(beschreibung_route))
        .route("/api/v1/staedte", get(staedte))
        .route("/api/v1/staedte/{id}/karte", get(karte_route))
        .route("/api/v1/staedte/{id}/gebaeude", get(gebaeude_route))
        .route("/api/v1/staedte/{id}/verkehr", get(verkehr_route))
        .route("/api/v1/staedte/{id}/zustand", get(zustand_route))
        .route("/api/v1/staedte/{id}/anzeige", get(anzeige_route))
        .route("/api/v1/anzeige", get(anzeige_einstellungen_route))
        .route("/api/v1/staedte/{id}/personen/{pid}", get(person_route))
        .route("/api/v1/staedte/{id}/strom", get(strom))
        .route("/api/v1/welt/anzeige", get(uebersicht::anzeige_route))
        .route(
            "/api/v1/welt/staedte/{nr}/verlauf",
            get(uebersicht::verlauf_route),
        )
        .route(
            "/api/v1/welt/staedte/{nr}/aufnahmen",
            get(uebersicht::aufnahmen_route),
        )
        .route("/api/v1/{*rest}", any(unbekannt))
        .layer(middleware::from_fn_with_state(state, guard))
}

fn cors(res: &mut Response<Body>) {
    let h = res.headers_mut();
    h.insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("*"),
    );
    h.insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static("GET, OPTIONS"),
    );
    h.insert(
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static("X-Api-Schluessel, Content-Type"),
    );
}

fn fehler(code: StatusCode, text: &str) -> Response<Body> {
    send_json(&HeaderMap::new(), code, to_json(&json!({ "fehler": text })))
}

fn query_key(query: Option<&str>) -> Option<String> {
    query?.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=')?;
        (k == "schluessel").then(|| crate::server::web::percent_decode(v).unwrap_or_default())
    })
}

/// Nur lesen, CORS offen, optionaler Schlüssel.
async fn guard(State(st): State<AppState>, req: Request, next: Next) -> Response<Body> {
    let mut res = if req.method() == Method::OPTIONS {
        Response::builder()
            .status(StatusCode::NO_CONTENT)
            .body(Body::empty())
            .unwrap_or_default()
    } else if req.method() != Method::GET && req.method() != Method::HEAD {
        let mut r = fehler(
            StatusCode::METHOD_NOT_ALLOWED,
            "Die API ist nur lesend (GET)",
        );
        r.headers_mut()
            .insert(header::ALLOW, HeaderValue::from_static("GET, OPTIONS"));
        r
    } else {
        let erlaubt = match &st.welt.cfg.api_schluessel {
            None => true,
            Some(want) => {
                let given = req
                    .headers()
                    .get("x-api-schluessel")
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_string)
                    .or_else(|| query_key(req.uri().query()));
                given.as_deref() == Some(want.as_str())
            }
        };
        if erlaubt {
            next.run(req).await
        } else {
            fehler(
                StatusCode::UNAUTHORIZED,
                "API-Schlüssel fehlt oder ist falsch (X-Api-Schluessel)",
            )
        }
    };
    cors(&mut res);
    res
}

async fn unbekannt() -> Response<Body> {
    fehler(StatusCode::NOT_FOUND, "Unbekannter Endpunkt, siehe /api/v1")
}

fn ok(headers: &HeaderMap, v: &Value) -> Response<Body> {
    send_json(headers, StatusCode::OK, to_json(v))
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

async fn root(headers: HeaderMap) -> Response<Body> {
    let endpunkte: Vec<Value> = ENDPUNKTE
        .iter()
        .map(|(p, s)| json!({ "pfad": format!("{PREFIX}{p}"), "inhalt": s }))
        .collect();
    ok(
        &headers,
        &json!({
            "version": VERSION,
            "serverzeit": now_ms(),
            "endpunkte": endpunkte,
            "hinweis": "Nur lesend. Koordinaten in Kacheln (Mitte der Karte = 0,0), Drehung in Grad, Zeiten in Serverzeit (ms).",
        }),
    )
}

async fn katalog_route(headers: HeaderMap) -> Response<Body> {
    ok(&headers, &katalog())
}

async fn beschreibung_route(headers: HeaderMap) -> Response<Body> {
    ok(&headers, &beschreibung())
}

async fn staedte(State(st): State<AppState>, headers: HeaderMap) -> Response<Body> {
    let welt = st.welt.clone();
    match tokio::task::spawn_blocking(move || welt.infos()).await {
        Ok(infos) => {
            let list: Vec<Value> = infos
                .iter()
                .map(|s| {
                    json!({
                        "id": s.id,
                        "name": s.name,
                        "status": s.status,
                        "einwohner": s.einwohner,
                        "tag": s.tag,
                        "wirtschaft": s.wirtschaft,
                        "wirtschaftName": s.wirtschaft_name,
                    })
                })
                .collect();
            ok(&headers, &json!({ "staedte": list }))
        }
        Err(_) => fehler(StatusCode::INTERNAL_SERVER_ERROR, "Interner Fehler"),
    }
}

fn find(st: &AppState, id: &str) -> Result<Arc<Stadt>, Response<Body>> {
    id.parse::<u32>()
        .ok()
        .and_then(|n| st.welt.stadt(Some(n)))
        .ok_or_else(|| fehler(StatusCode::NOT_FOUND, "Stadt nicht gefunden"))
}

/// Antwort aus einer Funktion der Simulation für die Stadt `id`.
async fn per_city<F>(st: &AppState, id: &str, headers: &HeaderMap, f: F) -> Response<Body>
where
    F: FnOnce(&Simulation) -> Option<Value> + Send + 'static,
{
    let city = match find(st, id) {
        Ok(c) => c,
        Err(r) => return r,
    };
    match with_sim(&city, move |sim| f(sim)).await {
        Some(Some(v)) => ok(headers, &v),
        Some(None) => fehler(StatusCode::NOT_FOUND, "nicht gefunden"),
        None => fehler(StatusCode::INTERNAL_SERVER_ERROR, "Interner Fehler"),
    }
}

async fn karte_route(
    State(st): State<AppState>,
    UrlPath(id): UrlPath<String>,
    headers: HeaderMap,
) -> Response<Body> {
    per_city(&st, &id, &headers, |s| Some(karte(s))).await
}

async fn gebaeude_route(
    State(st): State<AppState>,
    UrlPath(id): UrlPath<String>,
    headers: HeaderMap,
) -> Response<Body> {
    per_city(&st, &id, &headers, |s| {
        let list: Vec<Value> = s.buildings.values().map(|b| gebaeude(s, b)).collect();
        Some(json!({ "gebaeude": list }))
    })
    .await
}

async fn verkehr_route(
    State(st): State<AppState>,
    UrlPath(id): UrlPath<String>,
    headers: HeaderMap,
) -> Response<Body> {
    per_city(&st, &id, &headers, |s| {
        Some(verkehr(s, s.clock.now().timestamp_millis()))
    })
    .await
}

async fn zustand_route(
    State(st): State<AppState>,
    UrlPath(id): UrlPath<String>,
    headers: HeaderMap,
) -> Response<Body> {
    per_city(&st, &id, &headers, |s| Some(zustand(s))).await
}

async fn anzeige_route(
    State(st): State<AppState>,
    UrlPath(id): UrlPath<String>,
    headers: HeaderMap,
) -> Response<Body> {
    let nr = id.parse::<u32>().unwrap_or(0);
    per_city(&st, &id, &headers, move |s| Some(anzeige(s, nr))).await
}

async fn anzeige_einstellungen_route(
    State(st): State<AppState>,
    headers: HeaderMap,
) -> Response<Body> {
    ok(
        &headers,
        &anzeige_einstellungen(&st.welt.einstellungen().tft),
    )
}

async fn person_route(
    State(st): State<AppState>,
    UrlPath((id, pid)): UrlPath<(String, String)>,
    headers: HeaderMap,
) -> Response<Body> {
    per_city(&st, &id, &headers, move |s| s.info("person", &pid)).await
}

/// Live-Datenstrom der Stadt im Format der API.
async fn strom(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> Response<Body> {
    let city = match find(&st, &id) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let hub = city.hub_v1.clone();
    let stream = with_sim(&city, move |sim| {
        let first = vec![
            Bytes::from_static(RETRY.as_bytes()),
            json_frame("uhr", &uhr(sim, sim.clock.now().timestamp_millis())),
            json_frame("wetter", sim.current_weather()),
        ];
        hub.subscribe(first)
    })
    .await;
    let Some(stream) = stream else {
        return fehler(StatusCode::INTERNAL_SERVER_ERROR, "Interner Fehler");
    };
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/event-stream; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-cache, no-transform")
        .header("X-Accel-Buffering", "no")
        .body(Body::from_stream(stream))
        .unwrap_or_default()
}

// =================================================================== Inhalte
fn grad(rad: f64) -> f64 {
    let d = rad.to_degrees().rem_euclid(360.0);
    (d * 10.0).round() / 10.0
}

fn r2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// Simulationszeit in Serverzeit umrechnen.
pub fn server_ms(sim: &Simulation, t_sim: f64, real_now: i64) -> i64 {
    let rate = sim.rate().max(1e-9);
    real_now + ((t_sim - sim.sim_ms) / rate).round() as i64
}

/// Alle Typen, für die VR-Openworld ein Modell braucht.
pub fn katalog() -> Value {
    let gebaeude: Vec<Value> = CATALOG
        .iter()
        .map(|t| {
            let n = f64::from(t.grundstuecke.max(1));
            json!({
                "schluessel": t.key,
                "name": t.name,
                "art": t.art.name(),
                "grundflaeche": [2.0 * n, 2.0],
                "grundstuecke": t.grundstuecke,
                "stufen": if t.key.starts_with("wohnen_") { 3 } else { 1 },
                "funktion": t.funktion,
                "quader": t.quader,
                "farbe": t.farbe,
            })
        })
        .collect();
    let weitere = json!([
        { "schluessel": "park", "name": "Park mit Bäumen, Wegen und Bänken", "art": "Gelände", "grundflaeche": [4, 4] },
        { "schluessel": "strasse", "name": "Straße (gerade, Kurve, T-Stück, Kreuzung, Ende)", "art": "Gelände", "grundflaeche": [1, 1] },
        { "schluessel": "gleis_ring", "name": "Gleis der Ringbahn", "art": "Verkehr", "grundflaeche": [1, 1] },
        { "schluessel": "gleis_tram", "name": "Straßenbahngleis", "art": "Verkehr", "grundflaeche": [1, 1] },
        { "schluessel": "bahnhof", "name": "Bahnhof der Ringbahn", "art": "Verkehr", "grundflaeche": [1, 2] },
        { "schluessel": "haltestelle", "name": "Straßenbahn-Haltestelle", "art": "Verkehr", "grundflaeche": [1, 1] },
    ]);
    let fahrzeuge = json!([
        { "schluessel": "zug_ring", "name": "Ringbahn-Zug" },
        { "schluessel": "tram", "name": "Straßenbahn" },
        { "schluessel": "auto", "name": "Auto", "varianten": 6 },
    ]);
    let figuren = json!([
        { "schluessel": "figur_erwachsen", "name": "Erwachsene Person", "varianten": "6 je Geschlecht" },
        { "schluessel": "figur_kind", "name": "Kind", "varianten": "2 je Geschlecht" },
    ]);
    let emotes: Vec<Value> = EMOTES
        .iter()
        .map(|(k, sym, _)| json!({ "schluessel": k, "symbol": sym }))
        .collect();
    json!({
        "gebaeude": gebaeude,
        "gelaende": weitere,
        "fahrzeuge": fahrzeuge,
        "figuren": figuren,
        "emotes": emotes,
        "wetter": ["klar", "wolken", "regen", "schnee", "nebel", "gewitter"],
    })
}

/// Karte: Raster Kachel für Kachel, Viertel, Park und Gleise.
pub fn karte(sim: &Simulation) -> Value {
    let w = &sim.world;
    let rows = raster(sim, false);
    let viertel: Vec<Value> = DISTRICTS
        .iter()
        .map(|d| {
            let bloecke = blocks_where(w, |z| z == d.id as i32);
            json!({ "id": d.id, "name": d.name, "art": d.typ, "bloecke": bloecke })
        })
        .collect();
    let park = blocks_where(w, |z| z < 0);
    let gleise: Vec<Value> = sim
        .transit
        .lines
        .iter()
        .map(|l| {
            json!({
                "linie": l.id,
                "typ": if l.kind == LineKind::Ring { "gleis_ring" } else { "gleis_tram" },
                "punkte": punkte(&l.pts),
            })
        })
        .collect();
    json!({
        "groesse": w.size,
        "ursprung": [-w.half, -w.half],
        "kachel": 1,
        "bloecke": w.blocks,
        "raster": rows,
        "legende": {
            ".": "Land", "S": "Straße", "B": "Bauland (Grundstück)", "P": "Park",
            "G": "Gleis", "H": "Bahnhof oder Haltestelle"
        },
        "viertel": viertel,
        "park": park,
        "gleise": gleise,
    })
}

/// Raster Kachel für Kachel (eine Zeichenkette je Zeile). Mit `gebaeude` stehen auf
/// bebauten Grundstücken die Gebäudearten W, I, V, O statt B.
pub fn raster(sim: &Simulation, gebaeude: bool) -> Vec<String> {
    let w = &sim.world;
    (0..w.size)
        .map(|j| {
            (0..w.size)
                .map(|i| {
                    let k = j * w.size + i;
                    if w.station[k] >= 0 {
                        'H'
                    } else if w.rail[k] > 0 {
                        'G'
                    } else if w.road_active[k] != 0 {
                        'S'
                    } else if w.typ[k] == PLOT {
                        if gebaeude {
                            art_auf(sim, k).unwrap_or('B')
                        } else {
                            'B'
                        }
                    } else if w.typ[k] == PARK {
                        'P'
                    } else {
                        '.'
                    }
                })
                .collect()
        })
        .collect()
}

/// Gebäudeart auf der Kachel `k`: W Wohnen, I Industrie, V Versorgung, O Öffentlich.
fn art_auf(sim: &Simulation, k: usize) -> Option<char> {
    let plot = usize::try_from(*sim.world.plot_of.get(k)?).ok()?;
    let id = sim.world.plots.get(plot)?.building_id?;
    Some(match sim.buildings.get(&id)?.kind {
        BuildingKind::Wohnen => 'W',
        BuildingKind::Industrie => 'I',
        BuildingKind::Versorgung => 'V',
        BuildingKind::Oeffentlich => 'O',
    })
}

/// Alle Blöcke, deren Viertel-Nummer (−1 = Park) die Bedingung erfüllt.
fn blocks_where(w: &crate::sim::world::World, keep: impl Fn(i32) -> bool) -> Vec<Value> {
    let mut out = Vec::new();
    for (bj, row) in w.block_zone.iter().enumerate() {
        for (bi, z) in row.iter().enumerate() {
            if keep(*z) {
                out.push(block_json(w.half, bi, bj));
            }
        }
    }
    out
}

/// Mittelpunkt und Ecken eines Blocks (4 × 4 Kacheln) in Weltkoordinaten.
fn block_json(half: f64, bi: usize, bj: usize) -> Value {
    let x0 = (MARGIN + bi * BLOCK + 1) as f64 - half;
    let z0 = (MARGIN + bj * BLOCK + 1) as f64 - half;
    let n = (BLOCK - 1) as f64;
    json!({ "x": x0 + n / 2.0, "z": z0 + n / 2.0, "von": [x0, z0], "bis": [x0 + n, z0 + n] })
}

fn punkte(flat: &[f64]) -> Vec<[f64; 2]> {
    flat.chunks_exact(2).map(|p| [r2(p[0]), r2(p[1])]).collect()
}

/// Ein Gebäude im Format der API.
pub fn gebaeude(sim: &Simulation, b: &Building) -> Value {
    let plots: Vec<&crate::sim::world::Plot> = std::iter::once(b.plot)
        .chain(b.extra.iter().copied())
        .filter_map(|p| sim.world.plots.get(p))
        .collect();
    let n = plots.len().max(1) as f64;
    let x = plots.iter().map(|p| p.x).sum::<f64>() / n;
    let z = plots.iter().map(|p| p.z).sum::<f64>() / n;
    let main = sim.world.plots.get(b.plot);
    let viertel = main.map(|p| DISTRICTS[p.district.min(DISTRICTS.len() - 1)].name);
    json!({
        "id": b.id,
        "typ": b.key,
        "name": catalog::get(&b.key).map(|t| t.name),
        "stufe": b.level,
        "variante": b.variante,
        "x": r2(x),
        "z": r2(z),
        "drehung": main.map(|p| grad(p.rot)).unwrap_or(0.0),
        "grundstuecke": plots.len(),
        "viertel": viertel,
        "bewohner": b.bewohner.len(),
        "arbeiter": b.arbeiter.len(),
        "adresse": b.adresse,
    })
}

/// Linien mit Gleisverlauf, Haltestellen und Fahrplan in Serverzeit.
///
/// Position eines Fahrzeugs k: `tau = ((jetzt − epoche) / 1000 + k · runde / fahrzeuge) mod runde`
/// (Sekunden), dann im Fahrplan die Zeile mit `ankunft ≤ tau` suchen.
pub fn verkehr(sim: &Simulation, real_now: i64) -> Value {
    let rate = sim.rate().max(1e-9);
    let linien: Vec<Value> = sim
        .transit
        .lines
        .iter()
        .map(|l| {
            let fahrplan: Vec<Value> = l
                .table
                .iter()
                .map(|t| {
                    json!({
                        "ankunft": r2(t.arr / rate),
                        "abfahrt": r2(t.dep / rate),
                        "strecke": r2(t.s),
                        "abstand": r2(t.dist),
                        "fahrzeit": r2(t.travel / rate),
                    })
                })
                .collect();
            json!({
                "id": l.id,
                "typ": if l.kind == LineKind::Ring { "zug_ring" } else { "tram" },
                "name": l.name,
                "farbe": l.color,
                "punkte": punkte(&l.pts),
                "laenge": r2(l.length),
                "fahrzeuge": l.vehicles,
                "kapazitaet": l.capacity,
                "epoche": server_ms(sim, l.epoch, real_now),
                "runde": r2(l.period / rate),
                "haltestellen": l.stations,
                "fahrplan": fahrplan,
            })
        })
        .collect();
    let haltestellen: Vec<Value> = sim
        .transit
        .stations
        .iter()
        .map(|s| {
            json!({
                "id": s.id,
                "name": s.name,
                "typ": if s.kind == LineKind::Ring { "bahnhof" } else { "haltestelle" },
                "x": r2(s.x),
                "z": r2(s.z),
                "bahnsteig": [r2(s.px), r2(s.pz)],
                "drehung": grad(s.rot),
            })
        })
        .collect();
    json!({
        "serverzeit": real_now,
        "zeiteinheit": "Fahrplan in Sekunden Serverzeit, epoche in ms",
        "linien": linien,
        "haltestellen": haltestellen,
    })
}

/// Uhr der Stadt mit Abgleich von Server- und Simulationszeit.
pub fn uhr(sim: &Simulation, real_now: i64) -> Value {
    let c = sim.clock_info();
    json!({
        "serverzeit": real_now,
        "uhr": c.uhr,
        "tag": c.tag,
        "jahr": c.jahr,
        "jahreszeit": c.jahreszeit,
        "nacht": c.nacht,
        "tempo": r2(sim.rate()),
    })
}

pub fn zustand(sim: &Simulation) -> Value {
    let now = sim.clock.now().timestamp_millis();
    let stats = serde_json::to_value(sim.compute_stats()).unwrap_or(Value::Null);
    json!({
        "stadt": sim.cfg.stadt_name,
        "uhr": uhr(sim, now),
        "wetter": sim.current_weather(),
        "luft": stats.get("luft"),
        "kennzahlen": stats,
    })
}

/// Kurzfassung für kleine Anzeigen (TFT am Raspberry Pi): nur die Werte, die dort
/// stehen, und das Raster mit Gebäudearten. Klein genug für eine Abfrage alle paar
/// Sekunden, ohne Gebäudeliste.
pub fn anzeige(sim: &Simulation, id: u32) -> Value {
    let now = sim.clock.now().timestamp_millis();
    let st = sim.compute_stats();
    let f = &st.forschung;
    let w = &sim.world;
    json!({
        "id": id,
        "stadt": sim.cfg.stadt_name,
        "ausgestorben": st.leben.ausgestorben,
        "uhr": uhr(sim, now),
        "wetter": {
            "typ": st.wetter.typ,
            "text": st.wetter.text,
            "temp": (st.wetter.temp * 10.0).round() / 10.0,
        },
        "einwohner": st.einwohner,
        "arbeit": st.arbeit,
        "unterwegs": st.unterwegs,
        "zuhause": st.zuhause,
        "luft": st.luft,
        "forschung": {
            "aktiv": f.aktiv,
            "prozent": f.prozent,
            "erforscht": f.erforscht,
            "gesamt": f.gesamt,
        },
        "lage": lage(&st.katastrophen),
        "kasse": sim.economy.kasse.round(),
        "wirtschaft": st.wirtschaft.name,
        "zufriedenheit": st.zufriedenheit,
        "karte": {
            "groesse": w.size,
            "raster": raster(sim, true),
            "legende": {
                ".": "Land", "S": "Straße", "B": "freies Grundstück", "P": "Park",
                "G": "Gleis", "H": "Bahnhof oder Haltestelle", "W": "Wohnen",
                "I": "Industrie", "V": "Versorgung", "O": "Öffentlich"
            },
        },
    })
}

/// Einstellungen der TFT-Anzeige von der Einrichtungsseite.
pub fn anzeige_einstellungen(t: &TftEinstellungen) -> Value {
    json!({
        "ruhe": {
            "aktiv": t.ruhe_aktiv,
            "art": t.ruhe_art,
            "minuten": t.ruhe_minuten,
        }
    })
}

/// Stadtlage wie in der Kopfleiste der Ansicht: laufende Katastrophen, sonst
/// Vorwarnung, sonst ruhig.
fn lage(k: &crate::sim::disaster::DisasterStats) -> Value {
    let namen = |f: &dyn Fn(Stufe) -> bool| -> Vec<&str> {
        k.lagen
            .iter()
            .filter(|l| f(l.stufe))
            .map(|l| l.name)
            .collect()
    };
    let laufend = namen(&|s| matches!(s, Stufe::Ausbruch | Stufe::Abklingen));
    let warn = namen(&|s| s == Stufe::Vorwarnung);
    let (stufe, text) = if !laufend.is_empty() {
        ("ausbruch", laufend.join(", "))
    } else if !warn.is_empty() {
        ("vorwarnung", format!("Vorwarnung: {}", warn.join(", ")))
    } else {
        ("ruhig", "Ruhig".to_string())
    };
    json!({ "stufe": stufe, "text": text, "kranke_prozent": k.kranke_prozent })
}

/// Figur im Format der API (Weg mit Startzeit und Dauer in Serverzeit).
fn figur(sim: &Simulation, a: &crate::sim::model::AgentMsg, real_now: i64) -> Value {
    let rate = sim.rate().max(1e-9);
    let kind = sim
        .residents
        .get(&a.id)
        .map(|r| {
            matches!(
                sim.phase(r),
                crate::sim::model::Phase::Kind | crate::sim::model::Phase::Schule
            )
        })
        .unwrap_or(false);
    let (typ, verkehrsmittel) = match a.k {
        "c" => ("auto", "auto"),
        "i" => (
            if kind {
                "figur_kind"
            } else {
                "figur_erwachsen"
            },
            "steht",
        ),
        _ => (
            if kind {
                "figur_kind"
            } else {
                "figur_erwachsen"
            },
            "zu_fuss",
        ),
    };
    json!({
        "id": a.id,
        "typ": typ,
        "variante": a.m,
        "verkehrsmittel": verkehrsmittel,
        "punkte": punkte(&a.p),
        "drehung": a.r.map(grad),
        "t0": server_ms(sim, a.t0, real_now),
        "dauer": (a.d / rate).round() as i64,
    })
}

/// Übersetzt die Änderungen eines Takts in Nachrichten der API.
pub fn translate(sim: &Simulation, events: &[Event], real_now: i64) -> Vec<Bytes> {
    let rate = sim.rate().max(1e-9);
    let mut out = Vec::new();
    for e in events {
        let frame = match e {
            Event::Agent(a) => json_frame("figur", &figur(sim, a, real_now)),
            Event::Hide { id } => json_frame("figur_weg", &json!({ "id": id })),
            Event::Emote { id, k, d } => json_frame(
                "emote",
                &json!({ "ziel": "figur", "id": id, "emote": k, "dauer": (d / rate).round() as i64 }),
            ),
            Event::BuildingEmote { id, k, d } => json_frame(
                "emote",
                &json!({ "ziel": "gebaeude", "id": id, "emote": k, "dauer": (d / rate).round() as i64 }),
            ),
            Event::Building { b } => match sim.buildings.get(&b.id) {
                Some(full) => json_frame("gebaeude", &gebaeude(sim, full)),
                None => continue,
            },
            Event::Demolish { id } => json_frame("abriss", &json!({ "id": id })),
            Event::Roads { .. } => json_frame(
                "strassen",
                &json!({ "groesse": sim.world.size, "raster": karte(sim)["raster"] }),
            ),
            Event::Karte { groesse, bloecke } => json_frame(
                "strassen",
                &json!({
                    "groesse": groesse,
                    "bloecke": bloecke,
                    "gewachsen": true,
                    "raster": karte(sim)["raster"],
                }),
            ),
            Event::Line { .. } => json_frame(
                "verkehr",
                &json!({ "neu_laden": format!("{PREFIX}/staedte/…/verkehr") }),
            ),
            Event::News { text, kat } => {
                json_frame("meldung", &json!({ "text": text, "kategorie": kat }))
            }
            Event::Figuren { an, .. } => json_frame("figuren", &json!({ "an": an })),
            Event::Tempo { .. } => json_frame("uhr", &uhr(sim, real_now)),
            Event::Ende {} => json_frame(
                "meldung",
                &json!({ "text": "Die Stadt ist ausgestorben.", "kategorie": "leben", "ende": true }),
            ),
            Event::Forschung { .. } | Event::Hist { .. } => continue,
        };
        out.push(frame);
    }
    out
}

// ============================================================== OpenAPI
/// Maschinenlesbare Beschreibung (OpenAPI 3.0).
pub fn beschreibung() -> Value {
    let id = json!({ "name": "id", "in": "path", "required": true, "description": "Nummer der Stadt aus /staedte", "schema": { "type": "integer" } });
    let pid = json!({ "name": "pid", "in": "path", "required": true, "description": "Nummer der Person (aus figur-Ereignissen oder Gebäuden)", "schema": { "type": "integer" } });
    let nr = json!({ "name": "nr", "in": "path", "required": true, "description": "Nummer der Stadt aus /welt/anzeige (auch beendete Städte des Schnelldurchlaufs)", "schema": { "type": "integer" } });
    let ab = json!({ "name": "ab", "in": "query", "required": false, "description": "erstes Jahr (Standard 0 = Gründung)", "schema": { "type": "integer" } });
    let anzahl = json!({ "name": "anzahl", "in": "query", "required": false, "description": "höchstens so viele Aufnahmen (1–100, Standard 100)", "schema": { "type": "integer" } });
    let schluessel = json!({ "name": "schluessel", "in": "query", "required": false, "description": "API-Schlüssel, falls API_SCHLUESSEL gesetzt ist (statt Kopfzeile, z. B. für EventSource)", "schema": { "type": "string" } });
    let mut paths = serde_json::Map::new();
    for (p, s) in ENDPUNKTE {
        let mut params = Vec::new();
        if p.contains("{id}") {
            params.push(id.clone());
        }
        if p.contains("{pid}") {
            params.push(pid.clone());
        }
        if p.contains("{nr}") {
            params.push(nr.clone());
        }
        if p.ends_with("/aufnahmen") {
            params.push(ab.clone());
            params.push(anzahl.clone());
        }
        if p.ends_with("/strom") {
            params.push(schluessel.clone());
        }
        let (felder, beschreibung) = felder(p);
        let content = if p.ends_with("/strom") {
            json!({ "text/event-stream": { "schema": { "type": "string" } } })
        } else {
            json!({ "application/json": { "schema": { "type": "object" } } })
        };
        paths.insert(
            if p.is_empty() {
                "/".to_string()
            } else {
                p.to_string()
            },
            json!({
                "get": {
                    "summary": s,
                    "description": beschreibung,
                    "x-felder": felder,
                    "parameters": params,
                    "responses": {
                        "200": { "description": "OK", "content": content },
                        "401": { "description": "API-Schlüssel fehlt oder ist falsch" },
                        "404": { "description": "Stadt oder Person nicht gefunden" }
                    }
                }
            }),
        );
    }
    json!({
        "openapi": "3.0.3",
        "info": {
            "title": "CitySimulation – lesende API",
            "version": VERSION,
            "description": "Daten der laufenden Städte für VR-Openworld. Nur lesend; Koordinaten in Kacheln (Mitte der Karte = 0,0, 1 Kachel empfohlen 8 m), Drehung in Grad um die Hochachse, alle Zeiten in Serverzeit (ms)."
        },
        "servers": [{ "url": PREFIX }],
        "components": {
            "securitySchemes": {
                "apiSchluessel": { "type": "apiKey", "in": "header", "name": "X-Api-Schluessel" }
            }
        },
        "security": [{}, { "apiSchluessel": [] }],
        "paths": paths,
    })
}

/// Felder je Endpunkt für die lesbare Beschreibung.
fn felder(p: &str) -> (&'static str, &'static str) {
    match p {
        "" => ("version, serverzeit, endpunkte[]", "Serverzeit zum Abgleich der eigenen Uhr."),
        "/katalog" => (
            "gebaeude[] (schluessel, name, art, grundflaeche [Breite, Tiefe] in Kacheln, stufen), gelaende[], fahrzeuge[], figuren[], emotes[], wetter[]",
            "Für jeden Schlüssel braucht das Spiel ein eigenes Modell.",
        ),
        "/staedte" => ("staedte[] (id, name, status, einwohner, tag, wirtschaft)", "Status: läuft oder ausgestorben."),
        "/staedte/{id}/karte" => (
            "groesse, ursprung, raster[] (eine Zeichenkette je Zeile, Zeichen siehe legende), viertel[] (name, art, bloecke[]), park[], gleise[]",
            "Straßenformen aus den Nachbarkacheln im Raster ableiten. Kachel (i, j) hat den Mittelpunkt ursprung + (i + 0,5, j + 0,5).",
        ),
        "/staedte/{id}/gebaeude" => (
            "gebaeude[] (id, typ = Katalogschlüssel, stufe, variante, x, z, drehung, grundstuecke, viertel, bewohner, arbeiter)",
            "Position ist die Mitte des Gebäudes.",
        ),
        "/staedte/{id}/verkehr" => (
            "linien[] (typ zug_ring oder tram, punkte[], fahrzeuge, epoche, runde, fahrplan[]), haltestellen[]",
            "Fahrzeug k: tau = ((jetzt − epoche) / 1000 + k · runde / fahrzeuge) mod runde Sekunden.",
        ),
        "/staedte/{id}/zustand" => ("stadt, uhr (uhr, tag, jahr, jahreszeit, nacht, tempo), wetter, luft, kennzahlen", ""),
        "/staedte/{id}/anzeige" => (
            "id, stadt, ausgestorben, uhr, wetter (typ, text, temp), einwohner, arbeit, unterwegs, zuhause, luft (index, text), forschung (aktiv, prozent, erforscht, gesamt), lage (stufe ruhig/vorwarnung/ausbruch, text, kranke_prozent), kasse, wirtschaft, zufriedenheit, karte (groesse, raster[], legende)",
            "Für kleine Anzeigen wie den TFT am Raspberry Pi. Im Raster stehen auf bebauten Grundstücken W, I, V oder O statt B.",
        ),
        "/anzeige" => (
            "ruhe (aktiv, art standby oder bildschirmschoner, minuten)",
            "Wird auf der Einrichtungsseite eingestellt. Nach so vielen Minuten ohne Berührung zeigt die TFT-Anzeige Standby (schwarz) oder den Bildschirmschoner; ein Tipp beendet ihn.",
        ),
        "/welt/anzeige" => (
            "modus (schnelldurchlauf oder normal), abrufSekunden, kopf (jahr, zielJahre, restSekunden, cpuProzent, cpuGrenze, staedte {laufend, ausgestorben, erobert}), staedte[] (wie /staedte/{id}/anzeige, dazu system, zusammenhalt, krieg, xKm, yKm, herkunft), orte[] (nr, name, xKm, yKm, einwohner, lebt, herkunft), verbindungen[] (von, nach, art folge), beendet[] (nr, name, von, bis, grund, link)",
            "Eine Abfrage statt einer je Stadt. Im Normalbetrieb haben die Städte keinen Ort; sie stehen im Kreis um die Mitte. Handel und Krieg folgen mit M8.",
        ),
        "/welt/staedte/{nr}/verlauf" => (
            "nr, name, gruendungJahr, ende, system, jahre[] (jahr, einwohner, zufriedenheit), aufnahmen[] (Jahre), aufnahmeJahre",
            "Jahr 0 ist die Gründung der Startstädte. Im Normalbetrieb 404.",
        ),
        "/welt/staedte/{nr}/aufnahmen" => (
            "nr, aufnahmen[] (jahr, einwohner, groesse, raster[] wie in /staedte/{id}/anzeige), weiter (Jahr der nächsten Aufnahme oder null)",
            "Mit ab = weiter die nächsten holen. Im Normalbetrieb 404.",
        ),
        "/staedte/{id}/personen/{pid}" => ("Lebenslauf: Name, Alter, Familie, Freunde, Gedankenverlauf, Arbeit, Wohnung", ""),
        "/staedte/{id}/strom" => (
            "Ereignisse: gebaeude (wie /gebaeude), abriss {id}, figur {id, typ, punkte[], t0, dauer, verkehrsmittel}, figur_weg {id}, emote {ziel, id, emote, dauer}, wetter, uhr, meldung {text, kategorie}, strassen {groesse, raster; nach dem Wachsen der Karte zusätzlich bloecke, gewachsen: true}, verkehr (neu laden)",
            "Server-Sent Events. Position einer Figur selbst aus t0, dauer und punkte berechnen. Nach einem Abbruch neu verbinden und den Grundstand neu laden.",
        ),
        _ => ("", ""),
    }
}

/// Beim Takt: hat die Stadt Zuhörer im API-Datenstrom?
pub fn listeners(city: &Stadt) -> bool {
    city.hub_v1.clients() > 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::testutil::sim;

    mod katalog {
        use super::*;

        #[test]
        fn lists_every_building_key_with_footprint() {
            let k = katalog();
            let keys: Vec<&str> = k["gebaeude"]
                .as_array()
                .unwrap()
                .iter()
                .map(|g| g["schluessel"].as_str().unwrap())
                .collect();
            assert_eq!(keys.len(), CATALOG.len());
            assert!(keys.contains(&"wohnen_1") && keys.contains(&"forschungszentrum"));
            let klaer = k["gebaeude"]
                .as_array()
                .unwrap()
                .iter()
                .find(|g| g["schluessel"] == "klaerwerk")
                .unwrap();
            assert_eq!(klaer["grundflaeche"], json!([4.0, 2.0]));
        }

        #[test]
        fn has_vehicles_figures_and_all_emotes() {
            let k = katalog();
            assert_eq!(k["emotes"].as_array().unwrap().len(), EMOTES.len());
            assert!(k["fahrzeuge"].to_string().contains("zug_ring"));
            assert!(k["figuren"].to_string().contains("figur_kind"));
        }
    }

    mod karte {
        use super::*;

        #[test]
        fn grid_matches_the_map_size_and_shows_roads() {
            let s = sim(3);
            let k = karte(&s);
            let rows = k["raster"].as_array().unwrap();
            assert_eq!(rows.len(), s.world.size);
            assert!(rows
                .iter()
                .all(|r| r.as_str().unwrap().len() == s.world.size));
            let all: String = rows.iter().map(|r| r.as_str().unwrap()).collect();
            assert!(
                all.contains('S') && all.contains('G'),
                "Straßen und Ringbahn"
            );
        }

        #[test]
        fn plots_lie_inside_their_block() {
            let s = sim(3);
            for p in s.world.plots.iter().take(40) {
                let b = block_json(s.world.half, p.bi, p.bj);
                let (x0, z0) = (b["von"][0].as_f64().unwrap(), b["von"][1].as_f64().unwrap());
                let (x1, z1) = (b["bis"][0].as_f64().unwrap(), b["bis"][1].as_f64().unwrap());
                assert!(
                    (x0..=x1).contains(&p.x) && (z0..=z1).contains(&p.z),
                    "Grundstück {} ({}, {}) außerhalb {b}",
                    p.id,
                    p.x,
                    p.z
                );
            }
        }

        #[test]
        fn lists_six_districts_and_the_park() {
            let s = sim(3);
            let k = karte(&s);
            assert_eq!(k["viertel"].as_array().unwrap().len(), 6);
            assert!(!k["park"].as_array().unwrap().is_empty());
            assert!(!k["viertel"][0]["bloecke"].as_array().unwrap().is_empty());
        }
    }

    mod anzeige {
        use super::*;

        #[test]
        fn grid_shows_building_kinds_on_built_plots() {
            let s = sim(3);
            let a = anzeige(&s, 1);
            let all: String = a["karte"]["raster"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| r.as_str().unwrap())
                .collect();
            assert_eq!(a["karte"]["groesse"], s.world.size);
            assert_eq!(all.chars().count(), s.world.size * s.world.size);
            assert!(
                all.contains('W') && all.contains('I'),
                "Wohnen und Industrie"
            );
            let b = s.buildings.values().next().unwrap();
            let k = s.world.plots[b.plot].tiles[0];
            let ch = all.chars().nth(k).unwrap();
            assert!("WIVO".contains(ch), "Kachel {k} zeigt {ch}");
        }

        #[test]
        fn has_every_value_of_the_display() {
            let s = sim(3);
            let a = anzeige(&s, 2);
            assert_eq!(a["id"], 2);
            assert_eq!(a["stadt"], "Teststadt");
            assert_eq!(a["einwohner"], 8);
            for key in [
                "arbeit",
                "unterwegs",
                "kasse",
                "zufriedenheit",
                "wirtschaft",
            ] {
                assert!(a.get(key).is_some(), "{key}");
            }
            assert!(a["wetter"]["text"].is_string());
            assert!(a["luft"]["text"].is_string());
            assert!(a["forschung"]["gesamt"].as_u64().unwrap() > 0);
            assert!(a["uhr"]["uhr"].is_string());
        }

        #[test]
        fn plain_map_keeps_free_plot_letter() {
            let s = sim(3);
            let k = karte(&s);
            let all: String = k["raster"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| r.as_str().unwrap())
                .collect();
            assert!(!all.contains('W') && all.contains('B'));
        }
    }

    mod anzeige_einstellungen {
        use super::*;
        use crate::server::settings::RuheArt;

        #[test]
        fn default_is_standby_after_120_minutes() {
            let v = anzeige_einstellungen(&TftEinstellungen::default());
            assert_eq!(
                v,
                json!({ "ruhe": { "aktiv": true, "art": "standby", "minuten": 120 } })
            );
        }

        #[test]
        fn screensaver_is_named_bildschirmschoner() {
            let t = TftEinstellungen {
                ruhe_aktiv: false,
                ruhe_art: RuheArt::Bildschirmschoner,
                ruhe_minuten: 15,
            };
            let v = anzeige_einstellungen(&t);
            assert_eq!(v["ruhe"]["art"], "bildschirmschoner");
            assert_eq!(v["ruhe"]["aktiv"], false);
            assert_eq!(v["ruhe"]["minuten"], 15);
        }
    }

    mod lage {
        use super::*;
        use crate::sim::disaster::{Art, Lage};

        fn with(stufen: &[(Art, Stufe)]) -> Value {
            let mut s = sim(3);
            for (art, stufe) in stufen {
                s.disasters.lagen.insert(
                    *art,
                    Lage {
                        stufe: *stufe,
                        ..Lage::default()
                    },
                );
            }
            anzeige(&s, 1)["lage"].clone()
        }

        #[test]
        fn calm_city_is_ruhig() {
            let l = with(&[]);
            assert_eq!(l["stufe"], "ruhig");
            assert_eq!(l["text"], "Ruhig");
        }

        #[test]
        fn running_disasters_win_over_warnings() {
            let l = with(&[
                (Art::Pandemie, Stufe::Ausbruch),
                (Art::Stromausfall, Stufe::Abklingen),
                (Art::Hungersnot, Stufe::Vorwarnung),
            ]);
            assert_eq!(l["stufe"], "ausbruch");
            let text = l["text"].as_str().unwrap();
            assert!(
                text.contains("Pandemie") && text.contains("Stromausfall"),
                "{text}"
            );
            assert!(!text.contains("Hungersnot"), "{text}");
        }

        #[test]
        fn warning_names_the_disaster() {
            let l = with(&[(Art::Hungersnot, Stufe::Vorwarnung)]);
            assert_eq!(l["stufe"], "vorwarnung");
            assert!(l["text"].as_str().unwrap().starts_with("Vorwarnung: "));
        }
    }

    mod gebaeude {
        use super::*;

        #[test]
        fn has_key_position_and_rotation_in_degrees() {
            let s = sim(3);
            let b = s.buildings.values().next().unwrap();
            let g = gebaeude(&s, b);
            assert_eq!(g["typ"], b.key.as_str());
            let p = &s.world.plots[b.plot];
            assert_eq!(g["x"].as_f64().unwrap(), r2(p.x));
            let d = g["drehung"].as_f64().unwrap();
            assert!((0.0..360.0).contains(&d));
        }

        #[test]
        fn large_buildings_sit_in_the_middle_of_their_plots() {
            let s = sim(3);
            let mut b = s.buildings.values().next().unwrap().clone();
            let other = s.world.plots.iter().find(|p| p.id != b.plot).unwrap().id;
            b.extra = vec![other];
            let g = gebaeude(&s, &b);
            let mid = (s.world.plots[b.plot].x + s.world.plots[other].x) / 2.0;
            assert_eq!(g["x"].as_f64().unwrap(), r2(mid));
            assert_eq!(g["grundstuecke"], 2);
        }
    }

    mod server_ms {
        use super::*;

        #[test]
        fn converts_simulation_time_with_the_rate() {
            let mut s = sim(3);
            s.cfg.zeitraffer = 1.0;
            let now = 1_000_000;
            assert_eq!(server_ms(&s, s.sim_ms + 500.0, now), now + 500);
            s.cfg.zeitraffer = 10.0;
            assert_eq!(server_ms(&s, s.sim_ms + 500.0, now), now + 50);
        }

        #[test]
        fn past_times_lie_before_now() {
            let mut s = sim(3);
            s.cfg.zeitraffer = 2.0;
            s.sim_ms = 10_000.0;
            assert_eq!(server_ms(&s, 6_000.0, 0), -2_000);
        }
    }

    mod translate {
        use super::*;

        fn names(frames: &[Bytes]) -> Vec<String> {
            frames
                .iter()
                .map(|f| {
                    String::from_utf8(f.to_vec())
                        .unwrap()
                        .lines()
                        .next()
                        .unwrap()
                        .trim_start_matches("event: ")
                        .to_string()
                })
                .collect()
        }

        #[test]
        fn maps_internal_events_to_api_names() {
            let s = sim(3);
            let bid = *s.buildings.keys().next().unwrap();
            let events = vec![
                Event::Hide { id: 1 },
                Event::Demolish { id: 9 },
                Event::News {
                    text: "x".into(),
                    kat: crate::sim::model::Kat::Leben,
                },
                Event::Building {
                    b: s.client_building(bid).unwrap(),
                },
                Event::Emote {
                    id: 1,
                    k: "singen",
                    d: 2000.0,
                },
            ];
            assert_eq!(
                names(&translate(&s, &events, 0)),
                ["figur_weg", "abriss", "meldung", "gebaeude", "emote"]
            );
        }

        #[test]
        fn a_grown_map_reports_its_new_size_in_strassen() {
            let mut s = sim(3);
            s.grow_map().unwrap();
            let events = vec![
                Event::Karte {
                    groesse: s.world.size,
                    bloecke: s.blocks,
                },
                Event::Roads {
                    roads: s.world.road_string(),
                },
            ];
            let frames = translate(&s, &events, 0);
            assert_eq!(names(&frames), ["strassen", "strassen"]);
            let data = |f: &Bytes| -> Value {
                let text = String::from_utf8(f.to_vec()).unwrap();
                let line = text.lines().find(|l| l.starts_with("data: ")).unwrap();
                serde_json::from_str(line.trim_start_matches("data: ")).unwrap()
            };
            let grown = data(&frames[0]);
            assert_eq!(grown["groesse"], s.world.size);
            assert_eq!(grown["bloecke"], 12);
            assert_eq!(grown["gewachsen"], true);
            assert_eq!(grown["raster"].as_array().unwrap().len(), s.world.size);
            assert_eq!(data(&frames[1])["groesse"], s.world.size);
        }

        #[test]
        fn walking_figure_gets_server_times() {
            let mut s = sim(3);
            s.cfg.zeitraffer = 2.0;
            s.sim_ms = 1_000.0;
            let rid = *s.residents.keys().next().unwrap();
            let a = crate::sim::model::AgentMsg {
                id: rid,
                k: "w",
                m: 2,
                p: vec![0.0, 0.0, 1.0, 0.0],
                r: None,
                t0: 1_000.0,
                d: 4_000.0,
            };
            let f = figur(&s, &a, 50_000);
            assert_eq!(f["t0"], 50_000);
            assert_eq!(f["dauer"], 2_000);
            assert_eq!(f["typ"], "figur_erwachsen");
            assert_eq!(f["verkehrsmittel"], "zu_fuss");
            assert_eq!(f["punkte"], json!([[0.0, 0.0], [1.0, 0.0]]));
        }
    }

    mod beschreibung {
        use super::*;

        #[test]
        fn is_openapi_with_every_endpoint() {
            let d = beschreibung();
            assert_eq!(d["openapi"], "3.0.3");
            let paths = d["paths"].as_object().unwrap();
            assert_eq!(paths.len(), ENDPUNKTE.len());
            assert!(paths.contains_key("/staedte/{id}/strom"));
        }

        #[test]
        fn path_parameters_are_declared() {
            let d = beschreibung();
            let p = &d["paths"]["/staedte/{id}/personen/{pid}"]["get"]["parameters"];
            let names: Vec<&str> = p
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x["name"].as_str().unwrap())
                .collect();
            assert_eq!(names, ["id", "pid"]);
        }
    }
}
