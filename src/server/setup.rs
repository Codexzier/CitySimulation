//! Einrichtungsseite: Einstellungen, Gründen der Städte, Spielstände und Pause.
//!
//! Vor dem ersten Start ist alles offen. Danach braucht jede Änderung das Kennwort
//! `ADMIN_KENNWORT` (Feld `kennwort` oder Kopfzeile `X-Admin-Kennwort`). Ist kein
//! Kennwort gesetzt, bleibt die Seite offen und zeigt einen Hinweis.

use crate::server::http::{send_json, to_json, AppState};
use crate::server::settings::{einwohner_fuer, Aenderung, GRUND_MB, KB_JE_EINWOHNER};
use crate::server::storage::list_saves;
use crate::sim::economy::SYSTEME;
use crate::sim::steering::FORSCHUNGSWAHLEN;
use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{HeaderMap, Response, StatusCode};
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use serde_json::{json, Value};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/einrichtung", get(view))
        .route("/api/einrichtung/einstellungen", post(einstellungen))
        .route("/api/einrichtung/gruenden", post(gruenden))
        .route("/api/einrichtung/speichern", post(speichern))
        .route("/api/einrichtung/fortsetzen", post(fortsetzen))
        .route("/api/einrichtung/laden", post(laden))
        .route("/api/einrichtung/neu", post(neu))
        .route("/api/einrichtung/folgestadt", post(folgestadt))
        .route(
            "/api/einrichtung/schnelldurchlauf/start",
            post(schnell_start),
        )
        .route(
            "/api/einrichtung/schnelldurchlauf/pause",
            post(schnell_pause),
        )
        .route(
            "/api/einrichtung/schnelldurchlauf/abbrechen",
            post(schnell_abbrechen),
        )
        .route("/api/schnelldurchlauf", get(schnell_status))
        .route("/api/schnelldurchlauf/bericht", get(schnell_bericht))
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// Alles, was die Einrichtungsseite zeigt.
pub fn setup_view(st: &AppState) -> Value {
    let welt = &st.welt;
    let e = welt.einstellungen();
    let gegruendet = welt.gegruendet();
    let kennwort = welt.cfg.admin_kennwort.is_some();
    let staedte = welt.infos();
    let wirtschaften: Vec<Value> = SYSTEME
        .iter()
        .map(|s| json!({ "key": s.key(), "name": s.name() }))
        .collect();
    let forschungswahlen: Vec<Value> = FORSCHUNGSWAHLEN
        .iter()
        .map(|w| json!({ "key": w.key(), "name": w.name() }))
        .collect();
    json!({
        "gegruendet": gegruendet,
        "kennwortGesetzt": kennwort,
        "kennwortNoetig": gegruendet && kennwort,
        "einstellungen": e,
        "ram": welt.ram,
        "grundMb": GRUND_MB,
        "kbJeEinwohner": KB_JE_EINWOHNER,
        "einwohnerMoeglich": einwohner_fuer(e.ram_mb),
        "cpuKerne": welt.cfg.cpu_kerne,
        "testTempo": welt.cfg.test_tempo && staedte.len() <= 1,
        "staedte": staedte,
        "speicher": welt.speicherstand(),
        "spielstaende": list_saves(&welt.data_dir),
        "wirtschaften": wirtschaften,
        "forschungswahlen": forschungswahlen,
        "apiSchluessel": welt.cfg.api_schluessel.is_some(),
        "folgestadt": welt.folgestadt(),
        "schnelldurchlauf": schnell_view(st),
    })
}

/// Reiter „Schnelldurchlauf“: Einstellungen, Schätzung und Stand des Laufs.
pub fn schnell_view(st: &AppState) -> Value {
    let welt = &st.welt;
    let e = welt.einstellungen();
    let lauf = welt.schnell();
    json!({
        "einstellungen": e.schnelldurchlauf,
        "aktiv": lauf.is_some(),
        "lauf": lauf.as_ref().map(|l| l.uebersicht(welt)),
        "kerne": welt.cfg.cpu_kerne,
        "einwohnerJeStadt": e.max_einwohner_je_stadt().floor(),
        "msJeEinwohnerTag": crate::server::schnell::MS_JE_EINWOHNER_TAG,
        "jahre": { "min": crate::server::schnell::JAHRE_MIN, "max": crate::server::schnell::JAHRE_MAX, "schritt": crate::server::schnell::JAHRE_SCHRITT },
        "staedteMax": crate::server::schnell::STAEDTE_MAX,
    })
}

fn fehler(headers: &HeaderMap, code: StatusCode, text: impl Into<String>) -> Response<Body> {
    send_json(
        headers,
        code,
        to_json(&json!({ "ok": false, "fehler": text.into() })),
    )
}

/// Prüft das Kennwort; `Err` ist die fertige Antwort.
fn check(st: &AppState, headers: &HeaderMap, body: &Value) -> Result<(), Response<Body>> {
    let Some(want) = &st.welt.cfg.admin_kennwort else {
        return Ok(());
    };
    if !st.welt.gegruendet() {
        return Ok(());
    }
    let given = body
        .get("kennwort")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| {
            headers
                .get("x-admin-kennwort")
                .and_then(|v| v.to_str().ok())
                .map(str::to_string)
        });
    if given.as_deref() == Some(want.as_str()) {
        Ok(())
    } else {
        Err(fehler(
            headers,
            StatusCode::FORBIDDEN,
            "Kennwort fehlt oder ist falsch (ADMIN_KENNWORT)",
        ))
    }
}

fn parse(headers: &HeaderMap, body: &Bytes) -> Result<Value, Response<Body>> {
    if body.is_empty() {
        return Ok(json!({}));
    }
    serde_json::from_slice(body)
        .map_err(|_| fehler(headers, StatusCode::BAD_REQUEST, "Erwartet JSON"))
}

/// Führt eine Aktion außerhalb der Webserver-Threads aus und antwortet mit der Ansicht.
async fn act<F>(st: AppState, headers: HeaderMap, body: Bytes, f: F) -> Response<Body>
where
    F: FnOnce(&AppState, &Value) -> Result<(), (StatusCode, String)> + Send + 'static,
{
    let body = match parse(&headers, &body) {
        Ok(b) => b,
        Err(res) => return res,
    };
    if let Err(res) = check(&st, &headers, &body) {
        return res;
    }
    let done = tokio::task::spawn_blocking(move || f(&st, &body).map(|()| setup_view(&st))).await;
    match done {
        Ok(Ok(v)) => send_json(&headers, StatusCode::OK, to_json(&v)),
        Ok(Err((code, text))) => fehler(&headers, code, text),
        Err(_) => fehler(
            &headers,
            StatusCode::INTERNAL_SERVER_ERROR,
            "Interner Fehler",
        ),
    }
}

async fn view(State(st): State<AppState>, headers: HeaderMap) -> Response<Body> {
    match tokio::task::spawn_blocking(move || setup_view(&st)).await {
        Ok(v) => send_json(&headers, StatusCode::OK, to_json(&v)),
        Err(_) => fehler(
            &headers,
            StatusCode::INTERNAL_SERVER_ERROR,
            "Interner Fehler",
        ),
    }
}

fn aenderung(body: &Value) -> Result<Aenderung, (StatusCode, String)> {
    let mut b = body.clone();
    if let Some(o) = b.as_object_mut() {
        o.remove("kennwort");
    }
    serde_json::from_value(b)
        .map_err(|e| (StatusCode::BAD_REQUEST, format!("Ungültige Angaben: {e}")))
}

/// Übernimmt eine Änderung der Einstellungen (Regeln siehe `Einstellungen::aendern`).
fn apply(st: &AppState, body: &Value) -> Result<(), (StatusCode, String)> {
    let a = aenderung(body)?;
    let welt = &st.welt;
    let mut e = welt.einstellungen();
    e.aendern(a, welt.gegruendet(), welt.anzahl() as u32, welt.ram)
        .map_err(|m| (StatusCode::CONFLICT, m))?;
    welt.set_einstellungen(e).map_err(|err| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Einstellungen nicht gespeichert: {err}"),
        )
    })
}

async fn einstellungen(
    State(st): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response<Body> {
    act(st, headers, body, apply).await
}

/// „Städte gründen“: übernimmt die Angaben und gründet die Startstädte.
async fn gruenden(State(st): State<AppState>, headers: HeaderMap, body: Bytes) -> Response<Body> {
    act(st, headers, body, |st, body| {
        if st.welt.anzahl() > 0 {
            return Err((StatusCode::CONFLICT, "Es laufen schon Städte".into()));
        }
        apply(st, body)?;
        st.welt.gruenden().map_err(|m| (StatusCode::CONFLICT, m))?;
        // gleich sichern, damit ein Neustart die neuen Städte findet
        st.welt
            .save(now_ms())
            .map(|_| ())
            .map_err(|m| (StatusCode::INTERNAL_SERVER_ERROR, m))
    })
    .await
}

async fn speichern(State(st): State<AppState>, headers: HeaderMap, body: Bytes) -> Response<Body> {
    act(st, headers, body, |st, _| {
        if st.welt.schnellmodus() {
            return Err((
                StatusCode::CONFLICT,
                "Im Schnelldurchlauf speichert der Lauf selbst alle 100 Jahre".into(),
            ));
        }
        if st.welt.pausiert() {
            return Err((
                StatusCode::CONFLICT,
                "Pausiert nach einem Speicherfehler – bitte „Fortsetzen“".into(),
            ));
        }
        match st.welt.save(now_ms()) {
            Ok(Some(_)) => Ok(()),
            Ok(None) => Err((StatusCode::CONFLICT, "Es läuft keine Stadt".into())),
            Err(m) => Err((StatusCode::INTERNAL_SERVER_ERROR, m)),
        }
    })
    .await
}

async fn fortsetzen(State(st): State<AppState>, headers: HeaderMap, body: Bytes) -> Response<Body> {
    act(st, headers, body, |st, _| {
        st.welt
            .fortsetzen(now_ms())
            .map(|_| ())
            .map_err(|m| (StatusCode::INTERNAL_SERVER_ERROR, m))
    })
    .await
}

#[derive(Deserialize)]
struct Datei {
    datei: String,
}

async fn laden(State(st): State<AppState>, headers: HeaderMap, body: Bytes) -> Response<Body> {
    act(st, headers, body, |st, body| {
        let d: Datei = serde_json::from_value(body.clone()).map_err(|_| {
            (
                StatusCode::BAD_REQUEST,
                "Erwartet {\"datei\":\"welt-….json.gz\"}".to_string(),
            )
        })?;
        st.welt
            .laden(&d.datei, now_ms())
            .map_err(|m| (StatusCode::CONFLICT, m))
    })
    .await
}

/// Alle Städte beenden (vorher speichern) und zur Gründung zurück.
async fn neu(State(st): State<AppState>, headers: HeaderMap, body: Bytes) -> Response<Body> {
    act(st, headers, body, |st, _| {
        st.welt
            .neu_beginnen(now_ms())
            .map_err(|m| (StatusCode::INTERNAL_SERVER_ERROR, m))
    })
    .await
}

/// Folgestadt aus allen Reisenden gründen (Vorschlag oder geänderte Angaben).
async fn folgestadt(State(st): State<AppState>, headers: HeaderMap, body: Bytes) -> Response<Body> {
    act(st, headers, body, |st, body| {
        let mut b = body.clone();
        if let Some(o) = b.as_object_mut() {
            o.remove("kennwort");
        }
        let wahl: crate::server::welt::FolgeWahl = serde_json::from_value(b)
            .map_err(|e| (StatusCode::BAD_REQUEST, format!("Ungültige Angaben: {e}")))?;
        st.welt
            .folgestadt_gruenden(wahl)
            .map_err(|m| (StatusCode::CONFLICT, m))?;
        st.welt
            .save(now_ms())
            .map(|_| ())
            .map_err(|m| (StatusCode::INTERNAL_SERVER_ERROR, m))
    })
    .await
}

// ------------------------------------------------------------ Schnelldurchlauf (B12)

/// Startet den Schnelldurchlauf mit den Angaben des Reiters (sie werden gespeichert).
async fn schnell_start(
    State(st): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response<Body> {
    act(st, headers, body, |st, body| {
        let mut b = body.clone();
        if let Some(o) = b.as_object_mut() {
            o.remove("kennwort");
        }
        let einst: crate::server::schnell::SchnellEinstellungen = serde_json::from_value(b)
            .map_err(|e| (StatusCode::BAD_REQUEST, format!("Ungültige Angaben: {e}")))?;
        let welt = &st.welt;
        let mut e = welt.einstellungen();
        e.schnelldurchlauf = einst;
        e.begrenzen(welt.ram);
        welt.set_einstellungen(e.clone()).map_err(|err| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Einstellungen nicht gespeichert: {err}"),
            )
        })?;
        welt.schnell_starten(e.schnelldurchlauf, now_ms())
            .map(|_| ())
            .map_err(|m| (StatusCode::CONFLICT, m))
    })
    .await
}

/// Pause an oder aus: `{"pause": true}`; ohne Angabe umschalten.
async fn schnell_pause(
    State(st): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response<Body> {
    act(st, headers, body, |st, body| {
        let lauf = st.welt.schnell().filter(|l| !l.ist_beendet()).ok_or((
            StatusCode::CONFLICT,
            "Es läuft kein Schnelldurchlauf".to_string(),
        ))?;
        let an = body
            .get("pause")
            .and_then(Value::as_bool)
            .unwrap_or(!lauf.pausiert());
        lauf.set_pause(an);
        Ok(())
    })
    .await
}

/// Abbrechen: der Lauf schreibt den Endbericht bis zum erreichten Jahr.
async fn schnell_abbrechen(
    State(st): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response<Body> {
    act(st, headers, body, |st, _| {
        let lauf = st.welt.schnell().filter(|l| !l.ist_beendet()).ok_or((
            StatusCode::CONFLICT,
            "Es läuft kein Schnelldurchlauf".to_string(),
        ))?;
        lauf.abbrechen();
        lauf.warten();
        Ok(())
    })
    .await
}

async fn schnell_status(State(st): State<AppState>, headers: HeaderMap) -> Response<Body> {
    match tokio::task::spawn_blocking(move || schnell_view(&st)).await {
        Ok(v) => send_json(&headers, StatusCode::OK, to_json(&v)),
        Err(_) => fehler(
            &headers,
            StatusCode::INTERNAL_SERVER_ERROR,
            "Interner Fehler",
        ),
    }
}

/// Endbericht (nach dem Ende) oder Zwischenbericht des laufenden Schnelldurchlaufs.
async fn schnell_bericht(State(st): State<AppState>, headers: HeaderMap) -> Response<Body> {
    let done = tokio::task::spawn_blocking(move || st.welt.schnell().map(|l| l.bericht())).await;
    match done {
        Ok(Some(v)) => send_json(&headers, StatusCode::OK, to_json(&v)),
        Ok(None) => fehler(&headers, StatusCode::NOT_FOUND, "Kein Schnelldurchlauf"),
        Err(_) => fehler(
            &headers,
            StatusCode::INTERNAL_SERVER_ERROR,
            "Interner Fehler",
        ),
    }
}
