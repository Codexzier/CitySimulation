//! Alle Einstellungen kommen aus Umgebungsvariablen (siehe docker-compose.yml).

use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;

pub const HOUR: f64 = 3_600_000.0;
pub const DAY: f64 = 24.0 * HOUR;

/// Wie neue Einwohner von außen kommen (Spezifikation Einwohner, Frage 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZuzugModus {
    /// nur Geburten
    Aus,
    /// höchstens eine Person am Tag, nur wenn Wohnung und Stelle frei sind
    Selten,
    /// wie früher: `EINWOHNER_PRO_STUNDE`
    Stuendlich,
}

#[derive(Debug, Clone)]
pub struct Config {
    pub port: u16,
    /// Adresse, an der der Webserver lauscht (`ADRESSE`). Standard `127.0.0.1`: nur auf
    /// diesem Rechner erreichbar. Das Docker-Image setzt `0.0.0.0`; wer von außen
    /// zugreifen darf, regelt dort die Port-Freigabe in `docker-compose.yml`.
    pub adresse: IpAddr,
    pub stadt_name: String,
    pub daten_verzeichnis: PathBuf,
    /// Ordner mit `client/` (Webseite) und `build/` (Modelle, three.js).
    pub web_verzeichnis: PathBuf,
    pub laufzeit_benutzer: Option<String>,

    // Leistung: Anteil der gesamten CPU des Rechners.
    pub cpu_limit_prozent: f64,
    pub client_limit_prozent: f64,
    pub client_max_fps: f64,
    pub cpu_kerne: usize,
    pub max_einwohner: f64,

    // Stadt
    pub stadt_bloecke: usize,
    pub start_einwohner: usize,
    pub seed: Option<u32>,

    // Zeit (alle Angaben in echter Zeit, ZEITRAFFER beschleunigt alles gleichmäßig)
    pub zeitraffer: f64,
    /// Schalter x1/x10/x50/x100 in der Ansicht, nur zum Testen (`TEST_TEMPO=an|aus`);
    /// wird abgestellt, sobald mehrere Städte über die Einrichtungsseite laufen (B8).
    pub test_tempo: bool,
    /// Wirtschaftssystem einer neuen Stadt (`WIRTSCHAFT`); ein Spielstand behält seins.
    pub wirtschaft: crate::sim::economy::System,
    /// Einkommensteuer zum Start in Kapitalismus und Grundeinkommen (`STEUERSATZ` in %,
    /// 0–60, Schritte von 5); danach entscheidet der Stadtrat.
    pub start_steuer: f64,
    pub tag_nacht_wechsel_ms: f64,
    pub einwohner_pro_stunde: f64,
    /// Zuzug: aus (Standard, nur Geburten), selten (höchstens 1 je Tag) oder stuendlich
    pub zuzug_modus: ZuzugModus,
    pub lebensdauer_min_ms: f64,
    pub lebensdauer_max_ms: f64,
    pub jahr_ms: f64,
    pub historie_tage: usize,

    // Verkehr
    pub zu_fuss_bloecke: f64,
    pub tram_schwelle: f64,
    pub max_tram_linien: usize,

    // Export für die GitHub-Seite
    pub export_zeit: String,

    /// `true` = Kenney-Modelle zeigen, wo es eins gibt; `false` = nur Quader aus dem Katalog
    /// (`GEBAEUDE_MODELLE=quader`, Übergang laut Gebäude-Doc).
    pub kenney_modelle: bool,

    // Forschung (Umsetzungsplan Technologiebaum)
    pub forschung_punkte: f64,
    pub forschung_grundkosten: f64,
    pub forschung_aufschlag_prozent: f64,
    /// Tage ohne Wahl, bis die Stadt selbst wählt (0 = nie)
    pub forschung_auto_wahl_tage: u32,
    /// Ist er gesetzt, braucht die Wahl über die API diesen Schlüssel.
    pub forschung_schluessel: Option<String>,
    /// Wer die Forschung wählt (`FORSCHUNGSWAHL`: einwohner, buergermeister, hand);
    /// die Einrichtungsseite legt es je Stadt fest (B10).
    pub forschungswahl: crate::sim::steering::Forschungswahl,

    // Einrichtungsseite und Speichern (B8); die Werte sind nur die Vorbelegung,
    // die Seite speichert ihre eigenen in `<daten>/einstellungen.json`.
    /// Speichergrenze in MB (`ARBEITSSPEICHER_MB`); `None` = Mitte des Bereichs
    pub ram_mb: Option<f64>,
    /// Startstädte 1–3 (`START_STAEDTE`)
    pub start_staedte: u32,
    /// Obergrenze aller Städte (`MAX_STAEDTE`)
    pub max_staedte: u32,
    /// Speicherintervall 1–240 Minuten (`SPEICHER_MINUTEN`)
    pub speicher_minuten: u32,
    /// Kennwort für Änderungen nach dem ersten Start (`ADMIN_KENNWORT`)
    pub admin_kennwort: Option<String>,
    /// Optionaler Schlüssel für `/api/v1` (`API_SCHLUESSEL`)
    pub api_schluessel: Option<String>,
    /// Engine von VR-Openworld für den API-Prompt (`API_ENGINE`)
    pub api_engine: String,
    /// Auswandern erlaubt; aus, sobald die Obergrenze an Städten erreicht ist
    /// (setzt die Welt, keine Umgebungsvariable)
    pub auswandern: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self::from_lookup(|_| None)
    }
}

impl Config {
    pub fn from_env() -> Self {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    /// Liest die Einstellungen über eine Nachschlagefunktion (für Tests ersetzbar).
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Self {
        let num = |name: &str, def: f64, min: f64, max: f64| -> f64 {
            match get(name) {
                None => def,
                Some(raw) if raw.trim().is_empty() => def,
                Some(raw) => match raw.trim().replace(',', ".").parse::<f64>() {
                    Ok(v) if v.is_finite() => v.clamp(min, max),
                    _ => {
                        eprintln!("[config] {name}=\"{raw}\" ist keine Zahl, verwende {def}");
                        def
                    }
                },
            }
        };
        let text = |name: &str, def: &str| -> String {
            match get(name) {
                Some(raw) if !raw.trim().is_empty() => raw.trim().to_string(),
                _ => def.to_string(),
            }
        };
        let cpu_limit = num("CPU_LIMIT_PROZENT", 30.0, 5.0, 100.0);
        let cpu_kerne = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1);
        // Lebensdauer 60–100 Tage (Spezifikation Einwohner, R1); Forschung verlängert sie
        let min_ms = num("LEBENSDAUER_MIN_TAGE", 60.0, 0.1, 10_000.0) * DAY;
        let max_ms = num("LEBENSDAUER_MAX_TAGE", 100.0, 0.1, 10_000.0) * DAY;
        let benutzer = text("LAUFZEIT_BENUTZER", "");
        let schluessel = text("FORSCHUNG_SCHLUESSEL", "");
        let optional = |name: &str| -> Option<String> {
            let t = text(name, "");
            (!t.is_empty()).then_some(t)
        };
        Self {
            port: num("PORT", 8080.0, 1.0, 65535.0) as u16,
            adresse: adresse(&text("ADRESSE", "127.0.0.1")),
            stadt_name: text("STADT_NAME", "Neustadt"),
            daten_verzeichnis: absolute(text("DATEN_VERZEICHNIS", "./data")),
            web_verzeichnis: absolute(text("WEB_VERZEICHNIS", ".")),
            laufzeit_benutzer: if benutzer.is_empty() {
                None
            } else {
                Some(benutzer)
            },

            cpu_limit_prozent: cpu_limit,
            client_limit_prozent: num("CLIENT_LIMIT_PROZENT", cpu_limit, 5.0, 100.0),
            client_max_fps: num("CLIENT_MAX_FPS", 30.0, 5.0, 60.0),
            cpu_kerne,
            max_einwohner: num("MAX_EINWOHNER", 5000.0, 20.0, 100_000.0),

            stadt_bloecke: num("STADT_BLOECKE", 10.0, 6.0, 16.0).round() as usize,
            start_einwohner: num("START_EINWOHNER", 500.0, 0.0, 2000.0).round() as usize,
            seed: get("SEED")
                .filter(|s| !s.trim().is_empty())
                .map(|_| num("SEED", 1.0, 1.0, 2_147_483_648.0).round() as u32),

            zeitraffer: num("ZEITRAFFER", 1.0, 0.1, 100_000.0),
            wirtschaft: {
                let t = text("WIRTSCHAFT", "kapitalismus");
                crate::sim::economy::System::parse(&t).unwrap_or_else(|| {
                    eprintln!("[config] WIRTSCHAFT=\"{t}\" unbekannt (kapitalismus|planwirtschaft|kommunismus|grundeinkommen|anarchie), verwende kapitalismus");
                    crate::sim::economy::System::Kapitalismus
                })
            },
            start_steuer: (num("STEUERSATZ", 10.0, 0.0, 60.0) / 5.0).round() * 0.05,
            test_tempo: match text("TEST_TEMPO", "an").to_lowercase().as_str() {
                "an" | "ja" | "1" | "true" => true,
                "aus" | "nein" | "0" | "false" => false,
                other => {
                    eprintln!("[config] TEST_TEMPO=\"{other}\" unbekannt (an|aus), verwende an");
                    true
                }
            },
            tag_nacht_wechsel_ms: num("TAG_NACHT_WECHSEL_STUNDEN", 3.0, 0.05, 24.0) * HOUR,
            einwohner_pro_stunde: num("EINWOHNER_PRO_STUNDE", 1.0, 0.0, 1000.0),
            zuzug_modus: match text("ZUZUG_MODUS", "aus").to_lowercase().as_str() {
                "aus" => ZuzugModus::Aus,
                "selten" => ZuzugModus::Selten,
                "stuendlich" | "stündlich" => ZuzugModus::Stuendlich,
                other => {
                    eprintln!("[config] ZUZUG_MODUS=\"{other}\" unbekannt (aus|selten|stuendlich), verwende aus");
                    ZuzugModus::Aus
                }
            },
            lebensdauer_min_ms: min_ms,
            lebensdauer_max_ms: max_ms.max(min_ms),
            // Ein Jahr hat 80 Tage, jede Jahreszeit 20 Tage (Spezifikation Versorgung, Rückfrage Jahreslänge).
            jahr_ms: num("JAHR_TAGE", 80.0, 0.1, 3650.0) * DAY,
            historie_tage: num("HISTORIE_TAGE", 300.0, 7.0, 3650.0).round() as usize,

            zu_fuss_bloecke: num("ZU_FUSS_BLOECKE", 4.0, 0.0, 50.0),
            tram_schwelle: num("TRAM_SCHWELLE", 30.0, 1.0, 10_000.0).round(),
            max_tram_linien: num("MAX_TRAM_LINIEN", 6.0, 0.0, 12.0).round() as usize,

            export_zeit: text("EXPORT_ZEIT", "00:05"),

            kenney_modelle: match text("GEBAEUDE_MODELLE", "kenney").to_lowercase().as_str() {
                "quader" => false,
                "kenney" => true,
                other => {
                    eprintln!("[config] GEBAEUDE_MODELLE=\"{other}\" unbekannt (kenney|quader), verwende kenney");
                    true
                }
            },

            forschung_punkte: num("FORSCHUNG_PUNKTE_PRO_ANGESTELLTEM", 1.0, 0.1, 10.0),
            forschung_grundkosten: num("FORSCHUNG_GRUNDKOSTEN", 100.0, 10.0, 10_000.0),
            forschung_aufschlag_prozent: num("FORSCHUNG_QUER_AUFSCHLAG_PROZENT", 20.0, 0.0, 100.0),
            forschung_auto_wahl_tage: num("FORSCHUNG_AUTO_WAHL_TAGE", 3.0, 0.0, 30.0).round()
                as u32,
            forschung_schluessel: (!schluessel.is_empty()).then_some(schluessel),
            forschungswahl: {
                let t = text("FORSCHUNGSWAHL", "buergermeister");
                crate::sim::steering::Forschungswahl::parse(&t).unwrap_or_else(|| {
                    eprintln!("[config] FORSCHUNGSWAHL=\"{t}\" unbekannt (einwohner|buergermeister|hand), verwende buergermeister");
                    crate::sim::steering::Forschungswahl::Buergermeister
                })
            },

            ram_mb: get("ARBEITSSPEICHER_MB")
                .filter(|s| !s.trim().is_empty())
                .map(|_| num("ARBEITSSPEICHER_MB", 100.0, 1.0, 1_000_000.0)),
            start_staedte: num("START_STAEDTE", 1.0, 1.0, 3.0).round() as u32,
            max_staedte: num("MAX_STAEDTE", 3.0, 1.0, 9.0).round() as u32,
            // 0 wird 1, 241 wird 240 (Umsetzungsplan B8)
            speicher_minuten: num("SPEICHER_MINUTEN", 60.0, 1.0, 240.0).round() as u32,
            admin_kennwort: optional("ADMIN_KENNWORT"),
            api_schluessel: optional("API_SCHLUESSEL"),
            api_engine: text("API_ENGINE", ""),
            auswandern: true,
        }
    }
}

/// Liest die Lauschadresse; `localhost` steht für `127.0.0.1`, Unlesbares ergibt
/// mit Hinweis ebenfalls `127.0.0.1` (lieber nur lokal als ungewollt im Netz).
pub fn adresse(raw: &str) -> IpAddr {
    let lokal = IpAddr::V4(Ipv4Addr::LOCALHOST);
    let t = raw.trim().trim_start_matches('[').trim_end_matches(']');
    if t.eq_ignore_ascii_case("localhost") {
        return lokal;
    }
    t.parse().unwrap_or_else(|_| {
        eprintln!("[config] ADRESSE=\"{raw}\" ist keine IP-Adresse, verwende 127.0.0.1");
        lokal
    })
}

fn absolute(p: String) -> PathBuf {
    let path = PathBuf::from(p);
    if path.is_absolute() {
        path
    } else {
        std::env::current_dir()
            .map(|d| d.join(&path))
            .unwrap_or(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn cfg(pairs: &[(&str, &str)]) -> Config {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        Config::from_lookup(move |k| map.get(k).cloned())
    }

    mod from_lookup {
        use super::*;

        #[test]
        fn defaults_follow_the_specifications() {
            let c = cfg(&[]);
            assert_eq!(c.port, 8080);
            assert_eq!(c.adresse, IpAddr::V4(Ipv4Addr::LOCALHOST));
            assert_eq!(c.stadt_name, "Neustadt");
            assert_eq!(c.start_einwohner, 500);
            assert_eq!(c.zuzug_modus, ZuzugModus::Aus);
            assert_eq!(c.stadt_bloecke, 10);
            assert_eq!(c.max_einwohner, 5000.0);
            assert_eq!(c.jahr_ms, 80.0 * DAY);
            assert_eq!(c.lebensdauer_min_ms, 60.0 * DAY);
            assert_eq!(c.lebensdauer_max_ms, 100.0 * DAY);
            assert_eq!(c.seed, None);
        }

        #[test]
        fn values_are_clamped_and_accept_decimal_comma() {
            let c = cfg(&[
                ("STADT_BLOECKE", "40"),
                ("ZEITRAFFER", "2,5"),
                ("CPU_LIMIT_PROZENT", "1"),
            ]);
            assert_eq!(c.stadt_bloecke, 16);
            assert_eq!(c.zeitraffer, 2.5);
            assert_eq!(c.cpu_limit_prozent, 5.0);
        }

        #[test]
        fn invalid_number_falls_back_to_default() {
            let c = cfg(&[("PORT", "abc"), ("SEED", "42")]);
            assert_eq!(c.port, 8080);
            assert_eq!(c.seed, Some(42));
        }

        #[test]
        fn immigration_mode_is_off_unless_chosen() {
            assert_eq!(
                cfg(&[("ZUZUG_MODUS", "Selten")]).zuzug_modus,
                ZuzugModus::Selten
            );
            assert_eq!(
                cfg(&[("ZUZUG_MODUS", "stündlich")]).zuzug_modus,
                ZuzugModus::Stuendlich
            );
            assert_eq!(cfg(&[("ZUZUG_MODUS", "viel")]).zuzug_modus, ZuzugModus::Aus);
            assert_eq!(cfg(&[("START_EINWOHNER", "5000")]).start_einwohner, 2000);
        }

        #[test]
        fn lifespan_max_is_never_below_min() {
            let c = cfg(&[
                ("LEBENSDAUER_MIN_TAGE", "40"),
                ("LEBENSDAUER_MAX_TAGE", "10"),
            ]);
            assert_eq!(c.lebensdauer_max_ms, c.lebensdauer_min_ms);
        }

        #[test]
        fn research_settings_have_plan_defaults_and_limits() {
            let c = cfg(&[]);
            assert_eq!(c.forschung_punkte, 1.0);
            assert_eq!(c.forschung_grundkosten, 100.0);
            assert_eq!(c.forschung_aufschlag_prozent, 20.0);
            assert_eq!(c.forschung_auto_wahl_tage, 3);
            assert_eq!(c.forschung_schluessel, None);
            assert_eq!(
                c.forschungswahl,
                crate::sim::steering::Forschungswahl::Buergermeister
            );
            assert_eq!(
                cfg(&[("FORSCHUNGSWAHL", "Einwohner")]).forschungswahl,
                crate::sim::steering::Forschungswahl::Einwohner
            );
            let c = cfg(&[
                ("FORSCHUNG_AUTO_WAHL_TAGE", "99"),
                ("FORSCHUNG_PUNKTE_PRO_ANGESTELLTEM", "0"),
                ("FORSCHUNG_SCHLUESSEL", " geheim "),
            ]);
            assert_eq!(c.forschung_auto_wahl_tage, 30);
            assert_eq!(c.forschung_punkte, 0.1);
            assert_eq!(c.forschung_schluessel.as_deref(), Some("geheim"));
        }

        #[test]
        fn economy_defaults_to_capitalism_and_accepts_all_four() {
            use crate::sim::economy::System;
            assert_eq!(cfg(&[]).wirtschaft, System::Kapitalismus);
            assert_eq!(
                cfg(&[("WIRTSCHAFT", "Grundeinkommen")]).wirtschaft,
                System::Grundeinkommen
            );
            assert_eq!(
                cfg(&[("WIRTSCHAFT", "planwirtschaft")]).wirtschaft,
                System::Planwirtschaft
            );
            assert_eq!(
                cfg(&[("WIRTSCHAFT", "Tausch")]).wirtschaft,
                System::Kapitalismus
            );
        }

        #[test]
        fn test_tempo_switch_is_on_unless_turned_off() {
            assert!(cfg(&[]).test_tempo);
            assert!(!cfg(&[("TEST_TEMPO", "Aus")]).test_tempo);
            assert!(cfg(&[("TEST_TEMPO", "an")]).test_tempo);
            assert!(cfg(&[("TEST_TEMPO", "vielleicht")]).test_tempo);
        }

        #[test]
        fn setup_defaults_and_save_interval_limits() {
            let c = cfg(&[]);
            assert_eq!(c.speicher_minuten, 60);
            assert_eq!((c.start_staedte, c.max_staedte), (1, 3));
            assert_eq!(c.ram_mb, None);
            assert_eq!(c.admin_kennwort, None);
            assert_eq!(cfg(&[("SPEICHER_MINUTEN", "0")]).speicher_minuten, 1);
            assert_eq!(cfg(&[("SPEICHER_MINUTEN", "241")]).speicher_minuten, 240);
        }

        #[test]
        fn passwords_and_keys_are_trimmed_and_optional() {
            let c = cfg(&[
                ("ADMIN_KENNWORT", " geheim "),
                ("API_SCHLUESSEL", "   "),
                ("ARBEITSSPEICHER_MB", "300"),
            ]);
            assert_eq!(c.admin_kennwort.as_deref(), Some("geheim"));
            assert_eq!(c.api_schluessel, None);
            assert_eq!(c.ram_mb, Some(300.0));
        }

        #[test]
        fn building_models_switch_between_kenney_and_boxes() {
            assert!(cfg(&[]).kenney_modelle);
            assert!(!cfg(&[("GEBAEUDE_MODELLE", "Quader")]).kenney_modelle);
            assert!(cfg(&[("GEBAEUDE_MODELLE", "kenney")]).kenney_modelle);
            assert!(cfg(&[("GEBAEUDE_MODELLE", "lego")]).kenney_modelle);
        }
    }

    mod adresse {
        use super::*;
        use std::net::Ipv6Addr;

        #[test]
        fn accepts_ipv4_ipv6_and_localhost() {
            assert_eq!(adresse("0.0.0.0"), IpAddr::V4(Ipv4Addr::UNSPECIFIED));
            assert_eq!(
                adresse(" 192.168.1.20 "),
                "192.168.1.20".parse::<IpAddr>().unwrap()
            );
            assert_eq!(adresse("::1"), IpAddr::V6(Ipv6Addr::LOCALHOST));
            assert_eq!(adresse("[::]"), IpAddr::V6(Ipv6Addr::UNSPECIFIED));
            assert_eq!(adresse("LocalHost"), IpAddr::V4(Ipv4Addr::LOCALHOST));
        }

        #[test]
        fn invalid_text_stays_local() {
            assert_eq!(adresse("mein-pc"), IpAddr::V4(Ipv4Addr::LOCALHOST));
            assert_eq!(adresse("300.1.1.1"), IpAddr::V4(Ipv4Addr::LOCALHOST));
            assert_eq!(
                cfg(&[("ADRESSE", "  ")]).adresse,
                IpAddr::V4(Ipv4Addr::LOCALHOST)
            );
        }
    }
}
