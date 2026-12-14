//! Daten der Simulation: Liste der Städte (`/api/v1/staedte`), Kurzfassung einer
//! Stadt (`/api/v1/staedte/{id}/anzeige`) und die Einstellungen der Anzeige aus der
//! Einrichtungsseite (`/api/v1/anzeige`).

use crate::http::{self, Adresse, Fehler};
use serde::Deserialize;

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct StaedteListe {
    pub staedte: Vec<StadtKurz>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct StadtKurz {
    pub id: u32,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Default)]
pub struct Anzeige {
    pub id: u32,
    pub stadt: String,
    #[serde(default)]
    pub ausgestorben: bool,
    pub uhr: Uhr,
    pub wetter: Wetter,
    pub einwohner: u64,
    pub arbeit: u64,
    pub unterwegs: u64,
    pub luft: Luft,
    pub forschung: Forschung,
    pub lage: Lage,
    pub kasse: f64,
    #[serde(default)]
    pub wirtschaft: String,
    pub zufriedenheit: f64,
    pub karte: Karte,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Default)]
pub struct Uhr {
    pub uhr: String,
    pub tag: i64,
    #[serde(default)]
    pub jahreszeit: String,
    #[serde(default)]
    pub nacht: bool,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Default)]
pub struct Wetter {
    #[serde(default)]
    pub typ: String,
    pub text: String,
    pub temp: f64,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Default)]
pub struct Luft {
    pub index: f64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Default)]
pub struct Forschung {
    pub aktiv: Option<String>,
    pub prozent: f64,
    pub erforscht: u32,
    pub gesamt: u32,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Default)]
pub struct Lage {
    /// `ruhig`, `vorwarnung` oder `ausbruch`
    pub stufe: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Default)]
pub struct Karte {
    pub groesse: usize,
    /// eine Zeichenkette je Zeile (Zeichen siehe `layout::farbe_kachel`)
    pub raster: Vec<String>,
}

/// Was nach der Wartezeit ohne Berührung kommt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RuheArt {
    /// schwarzes Bild
    #[default]
    Standby,
    /// Karte einer Stadt über den ganzen Bildschirm, die Kamera fährt langsam darüber
    Bildschirmschoner,
}

/// Standby oder Bildschirmschoner, eingestellt auf der Einrichtungsseite.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Ruhe {
    pub aktiv: bool,
    pub art: RuheArt,
    /// Minuten nach der letzten Berührung
    pub minuten: u32,
}

impl Default for Ruhe {
    /// wie auf dem Server: Standby nach zwei Stunden
    fn default() -> Self {
        Self {
            aktiv: true,
            art: RuheArt::Standby,
            minuten: 120,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
pub struct AnzeigeEinstellungen {
    #[serde(default)]
    pub ruhe: Ruhe,
}

/// Zugang zur API der laufenden Simulation.
pub struct Quelle {
    adresse: Adresse,
    schluessel: Option<String>,
}

impl Quelle {
    pub fn new(server: &str, schluessel: Option<String>) -> Result<Self, String> {
        Ok(Self {
            adresse: http::parse_adresse(server)?,
            schluessel,
        })
    }

    fn get<T: for<'de> Deserialize<'de>>(&self, pfad: &str) -> Result<T, Fehler> {
        let text = http::get(&self.adresse, pfad, self.schluessel.as_deref())?;
        serde_json::from_str(&text).map_err(|e| Fehler::Format(e.to_string()))
    }

    /// Nummern aller laufenden Städte.
    pub fn staedte(&self) -> Result<Vec<StadtKurz>, Fehler> {
        self.get::<StaedteListe>("/api/v1/staedte")
            .map(|l| l.staedte)
    }

    pub fn anzeige(&self, id: u32) -> Result<Anzeige, Fehler> {
        self.get(&format!("/api/v1/staedte/{id}/anzeige"))
    }

    /// Einstellungen der Anzeige (ab API 1.2; ältere Server antworten mit 404).
    pub fn einstellungen(&self) -> Result<Ruhe, Fehler> {
        self.get::<AnzeigeEinstellungen>("/api/v1/anzeige")
            .map(|e| e.ruhe)
    }
}

/// Antwort im Format von `/api/v1/staedte/{id}/anzeige` (für Tests).
#[cfg(test)]
pub(crate) const BEISPIEL: &str = r#"{
    "id": 2, "stadt": "Neustadt", "ausgestorben": false,
    "uhr": {"serverzeit": 1, "uhr": "14:30", "tag": 12, "jahr": 1, "jahreszeit": "Sommer", "nacht": false, "tempo": 1},
    "wetter": {"typ": "regen", "text": "Regen", "temp": 17.4},
    "einwohner": 1234, "arbeit": 400, "unterwegs": 37, "zuhause": 797,
    "luft": {"index": 72, "text": "gut"},
    "forschung": {"aktiv": "Solarzellen", "prozent": 45, "erforscht": 3, "gesamt": 83},
    "lage": {"stufe": "ruhig", "text": "Ruhig", "kranke_prozent": 0.5},
    "kasse": -1520, "wirtschaft": "Kapitalismus", "zufriedenheit": 68.6,
    "karte": {"groesse": 3, "raster": ["SSS", "SWS", "SPS"], "legende": {}}
}"#;

#[cfg(test)]
pub(crate) fn beispiel() -> Anzeige {
    serde_json::from_str(BEISPIEL).expect("Beispiel lesbar")
}

#[cfg(test)]
mod tests {
    use super::*;

    mod anzeige {
        use super::*;

        #[test]
        fn reads_the_display_summary() {
            let a: Anzeige = serde_json::from_str(BEISPIEL).unwrap();
            assert_eq!(a.id, 2);
            assert_eq!(a.stadt, "Neustadt");
            assert_eq!(a.uhr.uhr, "14:30");
            assert_eq!(a.forschung.aktiv.as_deref(), Some("Solarzellen"));
            assert_eq!(a.kasse, -1520.0);
            assert_eq!(a.karte.raster[1], "SWS");
        }

        #[test]
        fn missing_research_and_optional_fields_are_allowed() {
            let text = BEISPIEL
                .replace("\"aktiv\": \"Solarzellen\"", "\"aktiv\": null")
                .replace("\"ausgestorben\": false,", "")
                .replace("\"wirtschaft\": \"Kapitalismus\",", "");
            let a: Anzeige = serde_json::from_str(&text).unwrap();
            assert_eq!(a.forschung.aktiv, None);
            assert!(!a.ausgestorben);
            assert_eq!(a.wirtschaft, "");
        }
    }

    mod einstellungen {
        use super::*;

        #[test]
        fn reads_the_rest_mode() {
            let e: AnzeigeEinstellungen = serde_json::from_str(
                r#"{"ruhe":{"aktiv":true,"art":"bildschirmschoner","minuten":5}}"#,
            )
            .unwrap();
            assert_eq!(
                e.ruhe,
                Ruhe {
                    aktiv: true,
                    art: RuheArt::Bildschirmschoner,
                    minuten: 5
                }
            );
        }

        #[test]
        fn missing_fields_mean_standby_after_two_hours() {
            let e: AnzeigeEinstellungen = serde_json::from_str("{}").unwrap();
            assert_eq!(e.ruhe, Ruhe::default());
            let e: AnzeigeEinstellungen =
                serde_json::from_str(r#"{"ruhe":{"aktiv":false}}"#).unwrap();
            assert!(!e.ruhe.aktiv);
            assert_eq!(e.ruhe.minuten, 120);
        }
    }

    mod staedte {
        use super::*;

        #[test]
        fn reads_ids_and_names() {
            let l: StaedteListe = serde_json::from_str(
                r#"{"staedte":[{"id":1,"name":"A","status":"läuft","einwohner":5},{"id":3,"name":"B"}]}"#,
            )
            .unwrap();
            assert_eq!(l.staedte.iter().map(|s| s.id).collect::<Vec<_>>(), [1, 3]);
        }

        #[test]
        fn empty_world_has_no_cities() {
            let l: StaedteListe = serde_json::from_str(r#"{"staedte":[]}"#).unwrap();
            assert!(l.staedte.is_empty());
        }
    }

    mod quelle {
        use super::*;

        #[test]
        fn accepts_http_addresses_only() {
            assert!(Quelle::new("http://stadt:8080", None).is_ok());
            assert!(Quelle::new("stadt:8080", None).is_err());
        }

        #[test]
        fn unreachable_server_is_a_connection_error() {
            // Port 9 auf localhost: niemand hört zu
            let q = Quelle::new("http://127.0.0.1:9", None).unwrap();
            assert!(matches!(q.staedte(), Err(Fehler::Verbindung(_))));
        }
    }
}
