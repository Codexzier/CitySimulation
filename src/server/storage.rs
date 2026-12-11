//! Spielstand als gzip-komprimiertes JSON im Datenverzeichnis (`stadt.json.gz`).

use crate::sim::state::SavedState;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

pub const STATE_FILE: &str = "stadt.json.gz";

pub fn state_path(data_dir: &Path) -> PathBuf {
    data_dir.join(STATE_FILE)
}

/// Größe und Dauer eines Speichervorgangs.
#[derive(Debug, Clone, Copy)]
pub struct SaveInfo {
    pub bytes: usize,
    pub ms: u128,
}

/// Liest den Spielstand. Fehlt die Datei, gibt es `None`. Ist sie defekt, wird sie
/// als `.defekt-<Zeit>` beiseitegelegt und ebenfalls `None` geliefert.
pub fn load_state(path: &Path, log: &dyn Fn(&str)) -> Option<SavedState> {
    if !path.exists() {
        return None;
    }
    match read_state(path) {
        Ok(s) => Some(s),
        Err(e) => {
            log(&format!(
                "[speichern] Spielstand konnte nicht gelesen werden: {e}"
            ));
            let ts = chrono::Utc::now().timestamp_millis();
            let mut backup = path.as_os_str().to_owned();
            backup.push(format!(".defekt-{ts}"));
            let _ = std::fs::copy(path, PathBuf::from(backup));
            None
        }
    }
}

fn read_state(path: &Path) -> Result<SavedState, Box<dyn std::error::Error>> {
    let raw = std::fs::read(path)?;
    let mut json = String::new();
    GzDecoder::new(raw.as_slice()).read_to_string(&mut json)?;
    Ok(serde_json::from_str(&json)?)
}

/// Schreibt den Spielstand atomar (erst `.tmp`, dann umbenennen).
pub fn save_state(path: &Path, state: &SavedState) -> std::io::Result<SaveInfo> {
    let t0 = Instant::now();
    let json = serde_json::to_vec(state).map_err(std::io::Error::other)?;
    let mut enc = GzEncoder::new(Vec::with_capacity(json.len() / 6), Compression::new(6));
    enc.write_all(&json)?;
    let data = enc.finish()?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, &data)?;
    std::fs::rename(&tmp, path)?;
    Ok(SaveInfo {
        bytes: data.len(),
        ms: t0.elapsed().as_millis(),
    })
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

    mod save_state {
        use super::*;

        #[test]
        fn writes_file_that_loads_again() {
            let dir = temp_dir("save-ok");
            let path = state_path(&dir);
            let s = sim(5);
            let info = save_state(&path, &s.serialize()).unwrap();
            assert!(info.bytes > 100);
            assert!(
                !dir.join("stadt.json.gz.tmp").exists(),
                "keine Zwischendatei übrig"
            );
            let loaded = load_state(&path, &|_| {}).unwrap();
            assert_eq!(loaded.residents.len(), s.residents.len());
            assert_eq!(loaded.seed, 5);
        }

        #[test]
        fn creates_missing_directory() {
            let dir = temp_dir("save-mkdir").join("neu");
            let path = state_path(&dir);
            save_state(&path, &sim(5).serialize()).unwrap();
            assert!(path.exists());
        }
    }

    mod load_state {
        use super::*;

        #[test]
        fn missing_file_gives_none() {
            let dir = temp_dir("load-missing");
            assert!(load_state(&state_path(&dir), &|_| {}).is_none());
        }

        #[test]
        fn corrupt_file_is_moved_aside() {
            let dir = temp_dir("load-corrupt");
            let path = state_path(&dir);
            std::fs::write(&path, b"kein gzip").unwrap();
            let logged = std::sync::Mutex::new(Vec::new());
            let res = load_state(&path, &|m| logged.lock().unwrap().push(m.to_string()));
            assert!(res.is_none());
            assert_eq!(logged.lock().unwrap().len(), 1);
            let backups = std::fs::read_dir(&dir)
                .unwrap()
                .filter_map(|e| e.ok())
                .filter(|e| e.file_name().to_string_lossy().contains(".defekt-"))
                .count();
            assert_eq!(backups, 1);
        }
    }
}
