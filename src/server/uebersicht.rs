//! Städteübersicht als 2D-Seite `/staedte.html` (Baustein B14).
//!
//! - `welt/anzeige`: ein Abruf für alle Städte (Kopf, Weltkarte, Stadtkacheln mit den
//!   Werten und der Karte wie auf der TFT-Anzeige, beendete Städte). Im
//!   Schnelldurchlauf alle 2 s, im Normalbetrieb alle 15 s.
//! - `welt/staedte/{nr}/verlauf`: Einwohner und Zufriedenheit je Jahr und die Jahre
//!   der Kartenaufnahmen (alle 10 Jahre, nur im Schnelldurchlauf).
//! - `welt/staedte/{nr}/aufnahmen?ab=&anzahl=`: die Aufnahmen selbst, in Stücken.
//!
//! Die Seite liest unter `/api/welt/…` (ohne API-Schlüssel, wie die übrigen Abfragen
//! der eigenen Webseite); dieselben Daten stehen unter `/api/v1/welt/…`.

use crate::server::api_v1;
use crate::server::http::{lock, send_json, to_json, AppState};
use crate::server::schnell::{self, AUFNAHME_JAHRE};
use crate::server::welt::Welt;
use crate::util::r1;
use axum::body::Body;
use axum::extract::{Path as UrlPath, Query, State};
use axum::http::{HeaderMap, Response, StatusCode};
use axum::routing::get;
use axum::Router;
use serde::Deserialize;
use serde_json::{json, Value};

/// Abfrage der Seite im Schnelldurchlauf und im Normalbetrieb (s).
pub const ABRUF_SCHNELL_S: u32 = 2;
pub const ABRUF_NORMAL_S: u32 = 15;
/// Abstand der Städte vom Mittelpunkt der Weltkarte im Normalbetrieb (km); dort
/// haben die Städte keinen Ort, sie stehen im Kreis.
pub const KREIS_KM: f64 = 50.0;
/// Aufnahmen je Abruf höchstens.
pub const AUFNAHMEN_JE_ABRUF: usize = 100;

/// Interne Routen für die eigene Seite.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/welt/anzeige", get(anzeige_route))
        .route("/api/welt/staedte/{nr}/verlauf", get(verlauf_route))
        .route("/api/welt/staedte/{nr}/aufnahmen", get(aufnahmen_route))
}

fn fehler(headers: &HeaderMap, code: StatusCode, text: &str) -> Response<Body> {
    send_json(headers, code, to_json(&json!({ "fehler": text })))
}

pub async fn anzeige_route(State(st): State<AppState>, headers: HeaderMap) -> Response<Body> {
    let welt = st.welt.clone();
    match tokio::task::spawn_blocking(move || welt_anzeige(&welt)).await {
        Ok(v) => send_json(&headers, StatusCode::OK, to_json(&v)),
        Err(_) => fehler(
            &headers,
            StatusCode::INTERNAL_SERVER_ERROR,
            "Interner Fehler",
        ),
    }
}

pub async fn verlauf_route(
    State(st): State<AppState>,
    UrlPath(nr): UrlPath<String>,
    headers: HeaderMap,
) -> Response<Body> {
    let Ok(nr) = nr.parse::<u32>() else {
        return fehler(&headers, StatusCode::NOT_FOUND, "Stadt nicht gefunden");
    };
    let welt = st.welt.clone();
    match tokio::task::spawn_blocking(move || verlauf(&welt, nr)).await {
        Ok(Ok(v)) => send_json(&headers, StatusCode::OK, to_json(&v)),
        Ok(Err(text)) => fehler(&headers, StatusCode::NOT_FOUND, text),
        Err(_) => fehler(
            &headers,
            StatusCode::INTERNAL_SERVER_ERROR,
            "Interner Fehler",
        ),
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct AufnahmenQuery {
    ab: Option<u32>,
    anzahl: Option<usize>,
}

pub async fn aufnahmen_route(
    State(st): State<AppState>,
    UrlPath(nr): UrlPath<String>,
    Query(q): Query<AufnahmenQuery>,
    headers: HeaderMap,
) -> Response<Body> {
    let Ok(nr) = nr.parse::<u32>() else {
        return fehler(&headers, StatusCode::NOT_FOUND, "Stadt nicht gefunden");
    };
    let welt = st.welt.clone();
    let anzahl = q
        .anzahl
        .unwrap_or(AUFNAHMEN_JE_ABRUF)
        .clamp(1, AUFNAHMEN_JE_ABRUF);
    let ab = q.ab.unwrap_or(0);
    match tokio::task::spawn_blocking(move || aufnahmen(&welt, nr, ab, anzahl)).await {
        Ok(Ok(v)) => send_json(&headers, StatusCode::OK, to_json(&v)),
        Ok(Err(text)) => fehler(&headers, StatusCode::NOT_FOUND, text),
        Err(_) => fehler(
            &headers,
            StatusCode::INTERNAL_SERVER_ERROR,
            "Interner Fehler",
        ),
    }
}

const NUR_SCHNELL: &str = "Verlauf und Kartenaufnahmen gibt es nur im Schnelldurchlauf";
const UNBEKANNT: &str = "Stadt nicht gefunden";

/// Ort einer Stadt im Normalbetrieb: im Kreis um die Mitte, eine Stadt in der Mitte.
pub fn kreis_ort(i: usize, n: usize) -> (f64, f64) {
    if n <= 1 {
        return (0.0, 0.0);
    }
    let w = std::f64::consts::TAU * i as f64 / n as f64 - std::f64::consts::FRAC_PI_2;
    (r1(KREIS_KM * w.cos()), r1(KREIS_KM * w.sin()))
}

/// Alles für die Seite in einem Abruf.
pub fn welt_anzeige(welt: &Welt) -> Value {
    // erst die Städte (je eine Sperre), dann der Stand des Laufs
    let mut kacheln: Vec<Value> = Vec::new();
    let mut tote: Vec<(u32, String, i64)> = Vec::new();
    for stadt in welt.staedte() {
        let sim = lock(&stadt.sim);
        if sim.residents.is_empty() {
            tote.push((stadt.id, sim.cfg.stadt_name.clone(), sim.clock_info().jahr));
            continue;
        }
        let mut v = api_v1::anzeige(&sim, stadt.id);
        if let Some(o) = v.as_object_mut() {
            o.insert("system".into(), json!(sim.economy.system.key()));
            o.insert(
                "zusammenhalt".into(),
                json!(sim.economy.kennzahlen.zusammenhalt),
            );
            // Krieg kommt mit M8 (B16); bis dahin herrscht überall Frieden
            o.insert("krieg".into(), json!(false));
        }
        kacheln.push(v);
    }
    let lauf = welt.schnell();
    let kopf = match &lauf {
        Some(l) => {
            let mut k = l.uebersicht(welt);
            k["modus"] = json!("schnelldurchlauf");
            k
        }
        None => json!({
            "modus": "normal",
            "jahr": kacheln.first().map(|k| k["uhr"]["jahr"].clone()),
            "staedte": {
                "laufend": kacheln.len(),
                "ausgestorben": tote.len(),
                "erobert": 0,
                "gesamt": kacheln.len() + tote.len(),
            },
        }),
    };
    let (orte, verbindungen, beendet) = match &lauf {
        Some(l) => l.mit_stand(|st| {
            let orte: Vec<Value> = st
                .staedte
                .iter()
                .map(|s| {
                    json!({
                        "nr": s.nr,
                        "name": s.name,
                        "xKm": s.x_km,
                        "yKm": s.y_km,
                        "einwohner": s.einwohner,
                        "lebt": s.ende.as_ref().is_none_or(|e| e.grund == "lebt"),
                        "herkunft": s.herkunft,
                        "gruendungJahr": s.gruendung_jahr,
                    })
                })
                .collect();
            let verbindungen: Vec<Value> = st
                .staedte
                .iter()
                .filter_map(|s| {
                    let h = s.herkunft?;
                    st.staedte
                        .iter()
                        .any(|o| o.nr == h)
                        .then(|| json!({ "von": h, "nach": s.nr, "art": "folge" }))
                })
                .collect();
            let beendet: Vec<Value> = st
                .staedte
                .iter()
                .filter_map(|s| {
                    let e = s.ende.as_ref().filter(|e| e.grund != "lebt")?;
                    Some(json!({
                        "nr": s.nr,
                        "name": s.name,
                        "von": s.gruendung_jahr,
                        "bis": e.jahr,
                        "grund": e.grund,
                        "link": format!("/ergebnis.html#stadt-{}", s.nr),
                    }))
                })
                .collect();
            (orte, verbindungen, beendet)
        }),
        None => {
            let n = kacheln.len();
            let orte = kacheln
                .iter()
                .enumerate()
                .map(|(i, k)| {
                    let (x, y) = kreis_ort(i, n);
                    json!({
                        "nr": k["id"],
                        "name": k["stadt"],
                        "xKm": x,
                        "yKm": y,
                        "einwohner": k["einwohner"],
                        "lebt": true,
                        "herkunft": null,
                    })
                })
                .collect();
            let beendet = tote
                .iter()
                .map(|(nr, name, jahr)| {
                    json!({
                        "nr": nr,
                        "name": name,
                        "von": null,
                        "bis": jahr,
                        "grund": "ausgestorben",
                        "link": format!("/stadt/{nr}/"),
                    })
                })
                .collect();
            (orte, Vec::new(), beendet)
        }
    };
    // Lage der Kacheln auf der Weltkarte
    for k in &mut kacheln {
        let nr = k["id"].clone();
        if let Some(o) = orte.iter().find(|o| o["nr"] == nr) {
            k["xKm"] = o["xKm"].clone();
            k["yKm"] = o["yKm"].clone();
            k["herkunft"] = o["herkunft"].clone();
        }
    }
    json!({
        "modus": kopf["modus"],
        "abrufSekunden": if lauf.is_some() { ABRUF_SCHNELL_S } else { ABRUF_NORMAL_S },
        "kopf": kopf,
        "staedte": kacheln,
        "orte": orte,
        "verbindungen": verbindungen,
        "beendet": beendet,
    })
}

/// Einwohner und Zufriedenheit je Jahr und die Jahre der Kartenaufnahmen.
pub fn verlauf(welt: &Welt, nr: u32) -> Result<Value, &'static str> {
    let lauf = welt.schnell().ok_or(NUR_SCHNELL)?;
    let v = lauf.mit_stand(|st| {
        let s = st.staedte.iter().find(|s| s.nr == nr)?;
        let jahre: Vec<Value> = s
            .jahre
            .iter()
            .map(|j| json!({ "jahr": j.jahr, "einwohner": j.einwohner, "zufriedenheit": j.zufriedenheit }))
            .collect();
        Some(json!({
            "nr": s.nr,
            "name": s.name,
            "gruendungJahr": s.gruendung_jahr,
            "ende": s.ende,
            "system": s.system,
            "jahre": jahre,
        }))
    });
    let mut v = v.ok_or(UNBEKANNT)?;
    v["aufnahmen"] = json!(schnell::aufnahme_jahre(&lauf.dir, nr));
    v["aufnahmeJahre"] = json!(AUFNAHME_JAHRE);
    Ok(v)
}

/// Bis zu `anzahl` Kartenaufnahmen ab Jahr `ab`; `weiter` ist das Jahr der nächsten.
pub fn aufnahmen(welt: &Welt, nr: u32, ab: u32, anzahl: usize) -> Result<Value, &'static str> {
    let lauf = welt.schnell().ok_or(NUR_SCHNELL)?;
    if !lauf.mit_stand(|st| st.staedte.iter().any(|s| s.nr == nr)) {
        return Err(UNBEKANNT);
    }
    let (liste, weiter) = schnell::aufnahmen_lesen(&lauf.dir, nr, ab, anzahl);
    Ok(json!({ "nr": nr, "aufnahmen": liste, "weiter": weiter }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::schnell::{Lauf, SchnellEinstellungen, StadtEnde};
    use crate::server::settings::{Einstellungen, RamBereich};
    use crate::sim::testutil::{cfg, quiet_sim};
    use std::sync::Arc;

    fn welt(name: &str) -> Arc<Welt> {
        let mut c = cfg(7);
        c.start_einwohner = 8;
        c.cpu_kerne = 4;
        let d =
            std::env::temp_dir().join(format!("citysim-uebersicht-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let ram = RamBereich {
            min_mb: 100.0,
            max_mb: 300.0,
        };
        let e = Einstellungen::vorgabe(&c, ram);
        Arc::new(Welt::new(
            c,
            d,
            ram,
            e,
            Box::new(quiet_sim),
            Arc::new(|_| {}),
        ))
    }

    fn normal(name: &str, n: usize) -> Arc<Welt> {
        let w = welt(name);
        for i in 0..n {
            let mut c = cfg(10 + i as u32);
            c.start_einwohner = 8;
            c.stadt_name = format!("Stadt {}", i + 1);
            let mut sim = quiet_sim(c);
            sim.init(None);
            w.add(sim);
        }
        w
    }

    fn schnell(name: &str, n: u32) -> (Arc<Welt>, Arc<Lauf>) {
        let w = welt(name);
        let mut e = SchnellEinstellungen {
            start_staedte: n,
            seed: Some(3),
            ..SchnellEinstellungen::default()
        };
        for v in &mut e.staedte {
            v.einwohner = 50;
            v.bloecke = 6;
        }
        let l = Lauf::neu(&w, e, 0);
        *w.schnell_slot().lock().unwrap() = Some(l.clone());
        l.gruenden(&w);
        w.apply_limits();
        (w, l)
    }

    mod kreis_ort {
        use super::*;

        #[test]
        fn a_single_city_sits_in_the_middle() {
            assert_eq!(kreis_ort(0, 1), (0.0, 0.0));
        }

        #[test]
        fn four_cities_stand_on_a_circle_starting_at_the_top() {
            assert_eq!(kreis_ort(0, 4), (0.0, -KREIS_KM));
            assert_eq!(kreis_ort(1, 4), (KREIS_KM, 0.0));
            let (x, y) = kreis_ort(3, 4);
            assert!((x.hypot(y) - KREIS_KM).abs() < 0.1);
        }
    }

    mod welt_anzeige {
        use super::*;

        #[test]
        fn one_request_delivers_every_city_with_its_map() {
            let w = normal("alle", 3);
            let v = welt_anzeige(&w);
            assert_eq!(v["modus"], "normal");
            assert_eq!(v["abrufSekunden"], ABRUF_NORMAL_S);
            let staedte = v["staedte"].as_array().unwrap();
            assert_eq!(staedte.len(), 3);
            for (i, s) in staedte.iter().enumerate() {
                assert_eq!(s["stadt"], format!("Stadt {}", i + 1));
                let n = s["karte"]["groesse"].as_u64().unwrap() as usize;
                assert_eq!(s["karte"]["raster"].as_array().unwrap().len(), n);
                assert_eq!(s["krieg"], false);
                assert!(s["xKm"].is_number());
            }
            assert_eq!(v["orte"].as_array().unwrap().len(), 3);
            assert_eq!(v["kopf"]["staedte"]["laufend"], 3);
            assert!(v["beendet"].as_array().unwrap().is_empty());
        }

        #[test]
        fn an_extinct_city_moves_to_the_finished_list() {
            let w = normal("tot", 2);
            {
                let s = w.stadt(Some(2)).unwrap();
                let mut sim = lock(&s.sim);
                let ids: Vec<u32> = sim.residents.keys().copied().collect();
                for id in ids {
                    sim.remove_resident(id, true);
                }
            }
            let v = welt_anzeige(&w);
            assert_eq!(v["staedte"].as_array().unwrap().len(), 1);
            let b = &v["beendet"][0];
            assert_eq!(b["name"], "Stadt 2");
            assert_eq!(b["grund"], "ausgestorben");
            assert_eq!(b["link"], "/stadt/2/");
            assert_eq!(v["kopf"]["staedte"]["ausgestorben"], 1);
        }

        #[test]
        fn the_fast_run_adds_places_links_and_its_head() {
            let (w, l) = schnell("lauf", 3);
            {
                let mut st = l.stand_mut();
                st.staedte[2].herkunft = Some(1);
                st.staedte[1].ende = Some(StadtEnde {
                    jahr: 40,
                    grund: "ausgestorben".into(),
                });
            }
            let v = welt_anzeige(&w);
            assert_eq!(v["modus"], "schnelldurchlauf");
            assert_eq!(v["abrufSekunden"], ABRUF_SCHNELL_S);
            assert_eq!(v["kopf"]["zielJahre"], 1000);
            assert_eq!(v["kopf"]["staedte"]["ausgestorben"], 1);
            let st = l.stand();
            assert_eq!(v["orte"][0]["xKm"], st.staedte[0].x_km);
            assert_eq!(v["staedte"][0]["yKm"], st.staedte[0].y_km);
            assert_eq!(v["orte"][1]["lebt"], false);
            assert_eq!(
                v["verbindungen"],
                json!([{ "von": 1, "nach": 3, "art": "folge" }])
            );
            assert_eq!(v["beendet"][0]["nr"], 2);
            assert_eq!(v["beendet"][0]["link"], "/ergebnis.html#stadt-2");
        }
    }

    mod verlauf {
        use super::*;

        #[test]
        fn exists_only_in_the_fast_run() {
            let w = normal("verlauf-normal", 1);
            assert_eq!(verlauf(&w, 1), Err(NUR_SCHNELL));
            assert_eq!(aufnahmen(&w, 1, 0, 10), Err(NUR_SCHNELL));
        }

        #[test]
        fn lists_years_and_the_founding_snapshot() {
            let (w, l) = schnell("verlauf", 1);
            l.stand_mut().tag = 79;
            l.tag_rechnen(&w, 1);
            let v = verlauf(&w, 1).unwrap();
            assert_eq!(v["jahre"].as_array().unwrap().len(), 1);
            assert!(v["jahre"][0]["einwohner"].as_u64().unwrap() > 0);
            assert_eq!(v["aufnahmen"], json!([0]));
            let a = aufnahmen(&w, 1, 0, 10).unwrap();
            assert_eq!(a["aufnahmen"][0]["jahr"], 0);
            assert_eq!(a["weiter"], Value::Null);
            assert_eq!(verlauf(&w, 9), Err(UNBEKANNT));
            assert_eq!(aufnahmen(&w, 9, 0, 10), Err(UNBEKANNT));
        }
    }
}
