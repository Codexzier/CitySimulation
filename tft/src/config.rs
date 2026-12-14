//! Einstellungen aus Umgebungsvariablen (alle mit `TFT_` am Anfang).

use std::path::PathBuf;
use std::time::Duration;

/// Wie der Bildschirm abgeschaltet wird.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Aus {
    /// nur schwarz zeichnen (Beleuchtung bleibt an); Standard, weil der MPI3508 ohne
    /// HDMI-Signal „No Signal“ bei voller Beleuchtung zeigt
    Schwarz,
    /// zusätzlich den Framebuffer abschalten (FBIOBLANK): das HDMI-Signal geht aus
    Blank,
    /// eigene Befehle, z. B. `vcgencmd display_power 0` und `… 1`
    Befehl { aus: String, an: String },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// Adresse der Simulation, z. B. `http://stadt:8080`
    pub server: String,
    pub api_schluessel: Option<String>,
    /// nach dieser Zeit kommt die nächste Stadt
    pub wechsel: Duration,
    /// so oft werden die Werte der angezeigten Stadt neu geholt
    pub aktualisieren: Duration,
    /// Bildschirmschoner: Bildpunkte je Kachel (Vergrößerung der Karte)
    pub schoner_zoom: u32,
    /// Bildschirmschoner: Bilder je Sekunde
    pub schoner_bilder: u32,
    pub framebuffer: PathBuf,
    /// Touch-Gerät; `None` = automatisch suchen
    pub touch: Option<PathBuf>,
    /// Konsole, die während der Anzeige in den Grafikmodus geht; `None` = nicht umschalten
    pub konsole: Option<PathBuf>,
    pub aus: Aus,
    /// Größe der Zeichenfläche; das Bild wird auf die Größe des Framebuffers gestreckt
    pub breite: u32,
    pub hoehe: u32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            server: "http://127.0.0.1:8080".into(),
            api_schluessel: None,
            wechsel: Duration::from_secs(60),
            aktualisieren: Duration::from_secs(15),
            schoner_zoom: 16,
            schoner_bilder: 10,
            framebuffer: PathBuf::from("/dev/fb0"),
            touch: None,
            konsole: Some(PathBuf::from("/dev/tty0")),
            aus: Aus::Schwarz,
            breite: 480,
            hoehe: 320,
        }
    }
}

impl Config {
    pub fn from_env() -> Self {
        Self::from_lookup(|k| std::env::var(k).ok())
    }

    /// Liest die Einstellungen über `get` (in Tests ohne echte Umgebung).
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Self {
        let d = Config::default();
        let text = |k: &str| {
            get(k)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        let zahl = |k: &str, standard: u64, min: u64, max: u64| {
            text(k)
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(standard)
                .clamp(min, max)
        };
        let aus = match (text("TFT_AUS_BEFEHL"), text("TFT_AN_BEFEHL")) {
            (Some(aus), Some(an)) => Aus::Befehl { aus, an },
            _ => match text("TFT_AUS").as_deref() {
                Some("blank") => Aus::Blank,
                _ => Aus::Schwarz,
            },
        };
        Self {
            server: text("TFT_SERVER")
                .unwrap_or(d.server)
                .trim_end_matches('/')
                .to_string(),
            api_schluessel: text("TFT_API_SCHLUESSEL"),
            wechsel: Duration::from_secs(zahl("TFT_WECHSEL_SEKUNDEN", 60, 10, 3600)),
            aktualisieren: Duration::from_secs(zahl("TFT_AKTUALISIEREN_SEKUNDEN", 15, 2, 600)),
            schoner_zoom: zahl("TFT_SCHONER_ZOOM", 16, 4, 48) as u32,
            schoner_bilder: zahl("TFT_SCHONER_BILDER", 10, 1, 30) as u32,
            framebuffer: text("TFT_FRAMEBUFFER")
                .map(PathBuf::from)
                .unwrap_or(d.framebuffer),
            touch: text("TFT_TOUCH").map(PathBuf::from),
            konsole: match text("TFT_KONSOLE").as_deref() {
                Some("aus") => None,
                Some(p) => Some(PathBuf::from(p)),
                None => d.konsole,
            },
            aus,
            breite: zahl("TFT_BREITE", 480, 320, 1920) as u32,
            hoehe: zahl("TFT_HOEHE", 320, 240, 1080) as u32,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn from(pairs: &[(&str, &str)]) -> Config {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        Config::from_lookup(|k| map.get(k).cloned())
    }

    mod from_lookup {
        use super::*;

        #[test]
        fn empty_environment_gives_defaults() {
            let c = from(&[]);
            assert_eq!(c, Config::default());
            assert_eq!(c.wechsel, Duration::from_secs(60));
            assert_eq!(c.aus, Aus::Schwarz);
            assert_eq!((c.schoner_zoom, c.schoner_bilder), (16, 10));
            assert_eq!((c.breite, c.hoehe), (480, 320));
        }

        #[test]
        fn reads_values_and_trims_the_server_address() {
            let c = from(&[
                ("TFT_SERVER", "http://stadt:8080/"),
                ("TFT_API_SCHLUESSEL", "abc"),
                ("TFT_WECHSEL_SEKUNDEN", "30"),
                ("TFT_SCHONER_ZOOM", "24"),
                ("TFT_SCHONER_BILDER", "5"),
                ("TFT_TOUCH", "/dev/input/event3"),
                ("TFT_KONSOLE", "aus"),
            ]);
            assert_eq!(c.server, "http://stadt:8080");
            assert_eq!(c.api_schluessel.as_deref(), Some("abc"));
            assert_eq!(c.wechsel, Duration::from_secs(30));
            assert_eq!((c.schoner_zoom, c.schoner_bilder), (24, 5));
            assert_eq!(c.touch, Some(PathBuf::from("/dev/input/event3")));
            assert_eq!(c.konsole, None);
        }

        #[test]
        fn out_of_range_or_broken_numbers_are_clamped_or_ignored() {
            let c = from(&[
                ("TFT_WECHSEL_SEKUNDEN", "1"),
                ("TFT_AKTUALISIEREN_SEKUNDEN", "abc"),
                ("TFT_BREITE", "99999"),
                ("TFT_SCHONER_ZOOM", "1"),
                ("TFT_SCHONER_BILDER", "500"),
            ]);
            assert_eq!(c.wechsel, Duration::from_secs(10));
            assert_eq!(c.aktualisieren, Duration::from_secs(15));
            assert_eq!(c.breite, 1920);
            assert_eq!((c.schoner_zoom, c.schoner_bilder), (4, 30));
        }

        #[test]
        fn switch_off_mode_follows_the_variables() {
            assert_eq!(from(&[("TFT_AUS", "blank")]).aus, Aus::Blank);
            assert_eq!(from(&[("TFT_AUS", "schwarz")]).aus, Aus::Schwarz);
            assert_eq!(from(&[("TFT_AUS_BEFEHL", "x")]).aus, Aus::Schwarz);
            assert_eq!(
                from(&[
                    ("TFT_AUS_BEFEHL", "vcgencmd display_power 0"),
                    ("TFT_AN_BEFEHL", "vcgencmd display_power 1")
                ])
                .aus,
                Aus::Befehl {
                    aus: "vcgencmd display_power 0".into(),
                    an: "vcgencmd display_power 1".into()
                }
            );
        }
    }
}
