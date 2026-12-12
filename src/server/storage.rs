//! Spielstand (Version 4): eine gzip-komprimierte JSON-Datei mit allen Städten.
//!
//! Jeder Speichervorgang schreibt einen neuen Stand mit Zeitstempel nach
//! `<daten>/spielstaende/welt-<Zeit>.json.gz` und daneben eine kleine Beschreibung
//! (`.meta.json`: Zeit, Tag und Einwohner je Stadt) für die Liste auf der
//! Einrichtungsseite. Es bleiben die letzten 10 Stände; der elfte älteste wird gelöscht.
//!
//! Ein Stand der Version 3 (`<daten>/stadt.json.gz`, Node-Fassung und Rust bis M5)
//! wird beim Start gelesen und in eine Welt mit einer Stadt eingepackt (Migration).
//! Nach dem ersten Speichern als Version 4 heißt die alte Datei `stadt-v3.json.gz`.

use crate::config::DAY;
use crate::sim::state::SavedState;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

pub const WORLD_VERSION: u32 = 4;
/// Spielstand der Version 3 (eine Stadt).
pub const LEGACY_FILE: &str = "stadt.json.gz";
/// Name der alten Datei, sobald sie als Version 4 gespeichert wurde.
pub const LEGACY_DONE: &str = "stadt-v3.json.gz";
pub const SAVE_DIR: &str = "spielstaende";
/// So viele Stände bleiben als Sicherung.
pub const KEEP_SAVES: usize = 10;
const PREFIX: &str = "welt-";
const SUFFIX: &str = ".json.gz";
const META_SUFFIX: &str = ".meta.json";

/// Alle Städte in einer Datei.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedWorld {
    pub version: u32,
    /// Zeitpunkt des Speicherns (ms seit 1970)
    pub gespeichert: i64,
    /// Nummer der nächsten neuen Stadt
    pub naechste_stadt: u32,
    pub staedte: Vec<SavedCity>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedCity {
    pub id: u32,
    pub name: String,
    pub stand: SavedState,
}

/// Beschreibung eines Stands für die Liste auf der Einrichtungsseite.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveMeta {
    pub datei: String,
    pub zeit: i64,
    pub bytes: u64,
    pub staedte: Vec<CityMeta>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CityMeta {
    pub id: u32,
    pub name: String,
    pub tag: i64,
    pub einwohner: usize,
}

/// Größe und Dauer eines Speichervorgangs.
#[derive(Debug, Clone, Copy)]
pub struct SaveInfo {
    pub bytes: usize,
    pub ms: u128,
}

impl SavedWorld {
    /// Migration: ein Stand der Version 3 wird Stadt 1 einer neuen Welt.
    pub fn from_v3(mut state: SavedState, name: &str, now_ms: i64) -> Self {
        state.version = crate::sim::state::STATE_VERSION;
        Self {
            version: WORLD_VERSION,
            gespeichert: now_ms,
            naechste_stadt: 2,
            staedte: vec![SavedCity {
                id: 1,
                name: name.to_string(),
                stand: state,
            }],
        }
    }

    pub fn meta(&self, datei: &str, bytes: u64) -> SaveMeta {
        SaveMeta {
            datei: datei.to_string(),
            zeit: self.gespeichert,
            bytes,
            staedte: self
                .staedte
                .iter()
                .map(|c| CityMeta {
                    id: c.id,
                    name: c.name.clone(),
                    tag: (c.stand.sim_ms / DAY).floor() as i64 + 1,
                    einwohner: c.stand.residents.len(),
                })
                .collect(),
        }
    }
}

#[derive(Deserialize)]
struct Peek {
    version: u32,
}

/// Liest JSON aus gzip und erkennt die Version; v3 wird zur Welt mit einer Stadt.
pub fn decode_world(raw: &[u8], name: &str, now_ms: i64) -> Result<SavedWorld, String> {
    let mut json = String::new();
    GzDecoder::new(raw)
        .read_to_string(&mut json)
        .map_err(|e| format!("keine gzip-Datei: {e}"))?;
    let peek: Peek = serde_json::from_str(&json).map_err(|e| format!("kein Spielstand: {e}"))?;
    match peek.version {
        WORLD_VERSION => {
            let w: SavedWorld = serde_json::from_str(&json).map_err(|e| e.to_string())?;
            if w.staedte.is_empty() {
                return Err("Spielstand ohne Stadt".into());
            }
            Ok(w)
        }
        3 => {
            let s: SavedState = serde_json::from_str(&json).map_err(|e| e.to_string())?;
            Ok(SavedWorld::from_v3(s, name, now_ms))
        }
        v => Err(format!("Version {v} wird nicht unterstützt")),
    }
}

pub fn save_dir(data_dir: &Path) -> PathBuf {
    data_dir.join(SAVE_DIR)
}

/// Ist `name` ein Dateiname eines Stands (ohne Pfad)?
pub fn is_save_name(name: &str) -> bool {
    name.starts_with(PREFIX)
        && name.ends_with(SUFFIX)
        && name.len() > PREFIX.len() + SUFFIX.len()
        && !name.contains(['/', '\\', '\0'])
        && !name.contains("..")
}

fn meta_name(datei: &str) -> String {
    format!("{}{META_SUFFIX}", datei.trim_end_matches(SUFFIX))
}

/// Dateiname aus der Zeit, sortierbar: `welt-20261212-153012-123.json.gz`.
pub fn save_name(ms: i64) -> String {
    let t = chrono::DateTime::from_timestamp_millis(ms).unwrap_or_default();
    format!("{PREFIX}{}{SUFFIX}", t.format("%Y%m%d-%H%M%S-%3f"))
}

fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, path)
}

/// Schreibt einen neuen Stand mit Zeitstempel und löscht alles über 10 Stände.
pub fn save_world(data_dir: &Path, world: &SavedWorld) -> std::io::Result<(SaveMeta, SaveInfo)> {
    let t0 = Instant::now();
    let dir = save_dir(data_dir);
    std::fs::create_dir_all(&dir)?;
    let json = serde_json::to_vec(world).map_err(std::io::Error::other)?;
    let mut enc = GzEncoder::new(Vec::with_capacity(json.len() / 6), Compression::new(6));
    enc.write_all(&json)?;
    drop(json);
    let data = enc.finish()?;
    // gleiche Millisekunde (Laden direkt nach dem Speichern): Name eindeutig machen
    let mut name = save_name(world.gespeichert);
    let mut n = 1;
    while dir.join(&name).exists() {
        name = format!(
            "{}-{n}{SUFFIX}",
            save_name(world.gespeichert).trim_end_matches(SUFFIX)
        );
        n += 1;
    }
    write_atomic(&dir.join(&name), &data)?;
    let meta = world.meta(&name, data.len() as u64);
    let meta_json = serde_json::to_vec(&meta).map_err(std::io::Error::other)?;
    write_atomic(&dir.join(meta_name(&name)), &meta_json)?;
    rotate(&dir, KEEP_SAVES);
    Ok((
        meta,
        SaveInfo {
            bytes: data.len(),
            ms: t0.elapsed().as_millis(),
        },
    ))
}

/// Dateinamen aller Stände, neueste zuerst.
fn save_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| is_save_name(n))
                .collect()
        })
        .unwrap_or_default();
    names.sort_by(|a, b| b.cmp(a));
    names
}

/// Löscht die ältesten Stände über `keep`.
fn rotate(dir: &Path, keep: usize) {
    for old in save_names(dir).into_iter().skip(keep) {
        let _ = std::fs::remove_file(dir.join(&old));
        let _ = std::fs::remove_file(dir.join(meta_name(&old)));
    }
}

/// Die vorhandenen Stände, neueste zuerst. Fehlt eine Beschreibung, bleibt die
/// Städteliste leer.
pub fn list_saves(data_dir: &Path) -> Vec<SaveMeta> {
    let dir = save_dir(data_dir);
    save_names(&dir)
        .into_iter()
        .map(|name| {
            let meta = std::fs::read(dir.join(meta_name(&name)))
                .ok()
                .and_then(|raw| serde_json::from_slice::<SaveMeta>(&raw).ok());
            meta.unwrap_or_else(|| {
                let file = std::fs::metadata(dir.join(&name)).ok();
                SaveMeta {
                    zeit: file
                        .as_ref()
                        .and_then(|m| m.modified().ok())
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_millis() as i64)
                        .unwrap_or(0),
                    bytes: file.map(|m| m.len()).unwrap_or(0),
                    datei: name,
                    staedte: Vec::new(),
                }
            })
        })
        .collect()
}

/// Lädt einen Stand aus der Liste.
pub fn load_save(
    data_dir: &Path,
    datei: &str,
    name: &str,
    now_ms: i64,
) -> Result<SavedWorld, String> {
    if !is_save_name(datei) {
        return Err("unbekannter Spielstand".into());
    }
    let raw = std::fs::read(save_dir(data_dir).join(datei))
        .map_err(|e| format!("{datei} nicht lesbar: {e}"))?;
    decode_world(&raw, name, now_ms)
}

/// Spielstand beim Start: der neueste lesbare Stand, sonst die alte Datei der
/// Version 3. Eine defekte alte Datei wird als `.defekt-<Zeit>` beiseitegelegt.
pub fn load_startup(
    data_dir: &Path,
    name: &str,
    now_ms: i64,
    log: &dyn Fn(&str),
) -> Option<SavedWorld> {
    for meta in list_saves(data_dir) {
        match load_save(data_dir, &meta.datei, name, now_ms) {
            Ok(w) => return Some(w),
            Err(e) => log(&format!(
                "[speichern] {} nicht lesbar, nehme den älteren Stand: {e}",
                meta.datei
            )),
        }
    }
    let legacy = data_dir.join(LEGACY_FILE);
    let raw = std::fs::read(&legacy).ok()?;
    match decode_world(&raw, name, now_ms) {
        Ok(w) => {
            log("[speichern] Spielstand Version 3 gefunden, wird als Version 4 weitergeführt");
            Some(w)
        }
        Err(e) => {
            log(&format!(
                "[speichern] Spielstand konnte nicht gelesen werden: {e}"
            ));
            let mut backup = legacy.as_os_str().to_owned();
            backup.push(format!(".defekt-{now_ms}"));
            let _ = std::fs::rename(&legacy, PathBuf::from(backup));
            None
        }
    }
}

/// Benennt die alte v3-Datei um, sobald die Welt als Version 4 gespeichert ist.
pub fn retire_legacy(data_dir: &Path) {
    let legacy = data_dir.join(LEGACY_FILE);
    if legacy.exists() {
        let _ = std::fs::rename(&legacy, data_dir.join(LEGACY_DONE));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::testutil::sim;

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("citysim-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn gz(json: &[u8]) -> Vec<u8> {
        let mut enc = GzEncoder::new(Vec::new(), Compression::fast());
        enc.write_all(json).unwrap();
        enc.finish().unwrap()
    }

    fn world(seed: u32, at: i64) -> SavedWorld {
        let mut w = SavedWorld::from_v3(sim(seed).serialize(), "Teststadt", at);
        w.staedte.push(SavedCity {
            id: 2,
            name: "Zweitstadt".into(),
            stand: sim(seed + 1).serialize(),
        });
        w.naechste_stadt = 3;
        w
    }

    const T0: i64 = 1_765_368_000_000;

    mod decode_world {
        use super::*;

        #[test]
        fn version_3_becomes_a_world_with_one_city() {
            let mut v3 = sim(5).serialize();
            v3.version = 3;
            let raw = gz(&serde_json::to_vec(&v3).unwrap());
            let w = decode_world(&raw, "Altstadt", T0).unwrap();
            assert_eq!(w.version, 4);
            assert_eq!(w.staedte.len(), 1);
            assert_eq!(w.staedte[0].id, 1);
            assert_eq!(w.staedte[0].name, "Altstadt");
            assert_eq!(w.staedte[0].stand.version, 4);
            assert_eq!(w.staedte[0].stand.residents.len(), v3.residents.len());
            assert_eq!(w.naechste_stadt, 2);
        }

        #[test]
        fn version_4_keeps_all_cities() {
            let w = world(5, T0);
            let raw = gz(&serde_json::to_vec(&w).unwrap());
            let back = decode_world(&raw, "egal", T0).unwrap();
            assert_eq!(back.staedte.len(), 2);
            assert_eq!(back.staedte[1].name, "Zweitstadt");
            assert_eq!(back.naechste_stadt, 3);
        }

        #[test]
        fn unknown_version_and_garbage_are_errors() {
            assert!(decode_world(b"kein gzip", "x", T0).is_err());
            let raw = gz(br#"{"version":2,"seed":1}"#);
            assert!(decode_world(&raw, "x", T0)
                .unwrap_err()
                .contains("Version 2"));
            let raw = gz(br#"{"version":4,"gespeichert":1,"naechsteStadt":1,"staedte":[]}"#);
            assert!(decode_world(&raw, "x", T0).is_err(), "Welt ohne Stadt");
        }
    }

    mod save_world {
        use super::*;

        #[test]
        fn writes_file_and_description_that_load_again() {
            let dir = temp_dir("save-ok");
            let w = world(5, T0);
            let (meta, info) = save_world(&dir, &w).unwrap();
            assert!(info.bytes > 100);
            assert_eq!(meta.datei, "welt-20251210-120000-000.json.gz");
            assert_eq!(meta.staedte.len(), 2);
            assert_eq!(
                meta.staedte[0].einwohner,
                w.staedte[0].stand.residents.len()
            );
            assert_eq!(meta.staedte[0].tag, 1);
            let names: Vec<String> = std::fs::read_dir(save_dir(&dir))
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            assert!(names.iter().all(|n| !n.ends_with(".tmp")), "{names:?}");
            assert_eq!(list_saves(&dir), vec![meta.clone()]);
            let back = load_save(&dir, &meta.datei, "x", T0).unwrap();
            assert_eq!(back.staedte[1].stand.seed, w.staedte[1].stand.seed);
        }

        #[test]
        fn keeps_only_the_ten_newest() {
            let dir = temp_dir("save-rotate");
            let w = world(5, T0);
            for i in 0..12 {
                let mut wi = w.clone();
                wi.gespeichert = T0 + i * 60_000;
                save_world(&dir, &wi).unwrap();
            }
            let list = list_saves(&dir);
            assert_eq!(list.len(), 10);
            assert_eq!(list[0].zeit, T0 + 11 * 60_000, "neueste zuerst");
            assert_eq!(
                list[9].zeit,
                T0 + 2 * 60_000,
                "die zwei ältesten sind gelöscht"
            );
            let metas = std::fs::read_dir(save_dir(&dir))
                .unwrap()
                .filter(|e| {
                    e.as_ref()
                        .unwrap()
                        .file_name()
                        .to_string_lossy()
                        .ends_with(META_SUFFIX)
                })
                .count();
            assert_eq!(metas, 10, "Beschreibungen werden mit gelöscht");
        }

        #[test]
        fn same_millisecond_gets_a_second_file() {
            let dir = temp_dir("save-same");
            let w = world(5, T0);
            let (a, _) = save_world(&dir, &w).unwrap();
            let (b, _) = save_world(&dir, &w).unwrap();
            assert_ne!(a.datei, b.datei);
            assert!(is_save_name(&b.datei));
            assert_eq!(list_saves(&dir).len(), 2);
        }
    }

    mod load_save {
        use super::*;

        #[test]
        fn rejects_paths_and_foreign_files() {
            let dir = temp_dir("load-names");
            assert!(load_save(&dir, "../stadt.json.gz", "x", T0).is_err());
            assert!(load_save(&dir, "welt-/../../x.json.gz", "x", T0).is_err());
            assert!(load_save(&dir, "einstellungen.json", "x", T0).is_err());
        }

        #[test]
        fn missing_file_is_an_error() {
            let dir = temp_dir("load-missing");
            let err = load_save(&dir, "welt-20990101-000000-000.json.gz", "x", T0).unwrap_err();
            assert!(err.contains("nicht lesbar"));
        }
    }

    mod load_startup {
        use super::*;

        #[test]
        fn nothing_saved_gives_none() {
            let dir = temp_dir("start-empty");
            assert!(load_startup(&dir, "x", T0, &|_| {}).is_none());
        }

        #[test]
        fn version_3_file_is_migrated_and_retired_after_saving() {
            let dir = temp_dir("start-v3");
            let mut v3 = sim(5).serialize();
            v3.version = 3;
            std::fs::write(dir.join(LEGACY_FILE), gz(&serde_json::to_vec(&v3).unwrap())).unwrap();
            let w = load_startup(&dir, "Neustadt", T0, &|_| {}).unwrap();
            assert_eq!(w.staedte[0].name, "Neustadt");
            save_world(&dir, &w).unwrap();
            retire_legacy(&dir);
            assert!(!dir.join(LEGACY_FILE).exists());
            assert!(dir.join(LEGACY_DONE).exists());
            let again = load_startup(&dir, "anders", T0, &|_| {}).unwrap();
            assert_eq!(again.staedte[0].name, "Neustadt", "jetzt aus dem v4-Stand");
        }

        #[test]
        fn newest_readable_save_wins_and_broken_ones_are_skipped() {
            let dir = temp_dir("start-newest");
            let mut old = world(5, T0);
            old.staedte[0].name = "Alt".into();
            save_world(&dir, &old).unwrap();
            let broken = save_name(T0 + 1_000);
            std::fs::write(save_dir(&dir).join(&broken), b"kaputt").unwrap();
            let logged = std::sync::Mutex::new(Vec::new());
            let w = load_startup(&dir, "x", T0, &|m| {
                logged.lock().unwrap().push(m.to_string())
            })
            .unwrap();
            assert_eq!(w.staedte[0].name, "Alt");
            assert_eq!(logged.lock().unwrap().len(), 1);
        }

        #[test]
        fn corrupt_version_3_file_is_moved_aside() {
            let dir = temp_dir("start-corrupt");
            std::fs::write(dir.join(LEGACY_FILE), b"kein gzip").unwrap();
            assert!(load_startup(&dir, "x", T0, &|_| {}).is_none());
            let moved = std::fs::read_dir(&dir)
                .unwrap()
                .filter_map(|e| e.ok())
                .filter(|e| e.file_name().to_string_lossy().contains(".defekt-"))
                .count();
            assert_eq!(moved, 1);
            assert!(!dir.join(LEGACY_FILE).exists());
        }
    }

    mod is_save_name {
        use super::*;

        #[test]
        fn accepts_generated_names() {
            assert!(is_save_name(&save_name(T0)));
            assert!(is_save_name("welt-20261212-101010-000-2.json.gz"));
        }

        #[test]
        fn rejects_other_files() {
            assert!(!is_save_name("welt-.json.gz"));
            assert!(!is_save_name("stadt.json.gz"));
            assert!(!is_save_name("welt-x.json.gz.tmp"));
            assert!(!is_save_name("welt-../x.json.gz"));
        }
    }
}
