//! Einstellungen der Einrichtungsseite (`<daten>/einstellungen.json`).
//!
//! Die Umgebungsvariablen aus docker-compose.yml sind nur die Vorbelegung. CPU- und
//! Speichergrenze, Speicherintervall und die Angaben für den API-Prompt sind jederzeit
//! änderbar, die Obergrenze der Städte nur nach oben. Wirtschaftsart, Starteinwohner,
//! Kartengröße und Startsteuer (Vorlagen) gelten nur beim Gründen einer Stadt.

use crate::config::Config;
use crate::server::schnell::SchnellEinstellungen;
use crate::sim::economy::System;
use crate::sim::steering::Forschungswahl;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const SETTINGS_FILE: &str = "einstellungen.json";
pub const CPU_MIN: f64 = 10.0;
pub const CPU_MAX: f64 = 90.0;
/// Server und eine kleine Stadt
pub const RAM_MIN_MB: f64 = 100.0;
/// bleibt für das Betriebssystem frei
pub const RAM_RESERVE_MB: f64 = 100.0;
/// Grundbedarf von Server, Karten und Puffern
pub const GRUND_MB: f64 = 30.0;
/// Speicher je Einwohner mit Reserve: gemessen rund 2,2 KB samt Gebäuden (22.12.2026),
/// dazu Verlauf, Datenströme und der Spielstand als Text beim Speichern (Baustein B17)
pub const KB_JE_EINWOHNER: f64 = 5.0;
/// Der Speicher wird immer auf mindestens so viele Städte aufgeteilt, damit auch
/// Folgestädte noch hineinpassen (Baustein B17, Rückfrage R28)
pub const TEILER_STAEDTE: u32 = 8;
pub const SPEICHER_MIN: i64 = 1;
pub const SPEICHER_MAX: i64 = 240;
pub const START_STAEDTE_MAX: u32 = 3;
pub const STAEDTE_OBERGRENZE: u32 = 9;
pub const EINWOHNER_MIN: u32 = 50;
const NAMEN: [&str; 3] = ["Neustadt", "Weststadt", "Oststadt"];
/// Wartezeit ohne Berührung bis Standby oder Bildschirmschoner der TFT-Anzeige
pub const RUHE_MINUTEN_MIN: u32 = 1;
pub const RUHE_MINUTEN_MAX: u32 = 1440;

/// Bereich der Speichergrenze, beim Start gemessen.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RamBereich {
    pub min_mb: f64,
    pub max_mb: f64,
}

impl Default for RamBereich {
    fn default() -> Self {
        Self {
            min_mb: RAM_MIN_MB,
            max_mb: 256.0,
        }
    }
}

impl RamBereich {
    /// Freier Speicher abzüglich Reserve, höchstens die Grenze des Containers.
    pub fn aus(frei_mb: Option<f64>, container_mb: Option<f64>) -> Self {
        let mut max = frei_mb.map(|f| f - RAM_RESERVE_MB).unwrap_or(256.0);
        if let Some(c) = container_mb {
            max = max.min(c);
        }
        Self {
            min_mb: RAM_MIN_MB,
            max_mb: max.max(RAM_MIN_MB).floor(),
        }
    }

    /// Misst `MemAvailable` und die Speichergrenze des Containers (cgroup v2 oder v1).
    pub fn messen() -> Self {
        let frei = std::fs::read_to_string("/proc/meminfo")
            .ok()
            .and_then(|t| mem_available_mb(&t));
        let container = [
            "/sys/fs/cgroup/memory.max",
            "/sys/fs/cgroup/memory/memory.limit_in_bytes",
        ]
        .iter()
        .find_map(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| cgroup_limit_mb(&t));
        Self::aus(frei, container)
    }

    pub fn mitte(&self) -> f64 {
        ((self.min_mb + self.max_mb) / 2.0).floor()
    }
}

/// `MemAvailable` aus `/proc/meminfo` in MB.
pub fn mem_available_mb(meminfo: &str) -> Option<f64> {
    meminfo
        .lines()
        .find(|l| l.starts_with("MemAvailable:"))
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|kb| kb.parse::<f64>().ok())
        .map(|kb| kb / 1024.0)
}

/// Grenze aus cgroup in MB; „max“ oder riesige Werte bedeuten keine Grenze.
pub fn cgroup_limit_mb(text: &str) -> Option<f64> {
    let bytes = text.trim().parse::<f64>().ok()?;
    let mb = bytes / 1024.0 / 1024.0;
    (mb < 1_000_000.0).then_some(mb)
}

/// So viele Einwohner passen in die Speichergrenze.
pub fn einwohner_fuer(ram_mb: f64) -> u32 {
    ((ram_mb - GRUND_MB).max(0.0) * 1024.0 / KB_JE_EINWOHNER).floor() as u32
}

/// Was die TFT-Anzeige zeigt, wenn eine Weile niemand auf den Bildschirm getippt hat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RuheArt {
    /// schwarzes Bild (die Beleuchtung des MPI3508 bleibt an)
    #[default]
    Standby,
    /// Stadtkarte bildschirmfüllend mit langsamer Kamerafahrt, Städte im Wechsel
    Bildschirmschoner,
}

/// Einstellungen der TFT-Anzeige am Pi (eigenes Programm `tft/`, liest sie über
/// `/api/v1/anzeige`). Ein Tipp auf den Bildschirm beendet Standby und Bildschirmschoner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TftEinstellungen {
    /// aus: die Anzeige bleibt immer an
    pub ruhe_aktiv: bool,
    pub ruhe_art: RuheArt,
    /// so viele Minuten nach der letzten Berührung (1–1440)
    pub ruhe_minuten: u32,
}

impl Default for TftEinstellungen {
    fn default() -> Self {
        Self {
            ruhe_aktiv: true,
            ruhe_art: RuheArt::Standby,
            ruhe_minuten: 120,
        }
    }
}

/// Einstellungen je Startstadt.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Vorlage {
    pub name: String,
    /// kapitalismus, planwirtschaft, kommunismus oder grundeinkommen
    pub wirtschaft: String,
    pub einwohner: u32,
    /// Kartengröße in Blöcken (6–16)
    pub bloecke: u32,
    /// Einkommensteuer zum Start in % (0–60, Schritte von 5)
    pub steuer: u32,
    /// Wer die Forschung wählt: einwohner, buergermeister oder hand (B10)
    #[serde(default = "forschungswahl_vorgabe")]
    pub forschungswahl: String,
}

fn forschungswahl_vorgabe() -> String {
    Forschungswahl::default().key().to_string()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Einstellungen {
    pub cpu_prozent: f64,
    pub ram_mb: f64,
    pub start_staedte: u32,
    pub max_staedte: u32,
    pub speicher_minuten: i64,
    /// Engine von VR-Openworld ({{ENGINE}} im API-Prompt)
    #[serde(default)]
    pub engine: String,
    /// Meter je Kachel ({{MASSSTAB_M}} im API-Prompt)
    #[serde(default = "massstab_vorgabe")]
    pub massstab_m: f64,
    #[serde(default)]
    pub vorlagen: Vec<Vorlage>,
    /// TFT-Anzeige am Pi: Standby oder Bildschirmschoner
    #[serde(default)]
    pub tft: TftEinstellungen,
    /// Folgestädte ohne Bestätigung gründen (B10, Rückfrage R7; Standard bestätigen)
    #[serde(default)]
    pub folgestaedte_automatisch: bool,
    /// Reiter „Schnelldurchlauf“ (B12): gilt beim nächsten Start eines Laufs
    #[serde(default)]
    pub schnelldurchlauf: SchnellEinstellungen,
}

fn massstab_vorgabe() -> f64 {
    8.0
}

/// Änderung von der Einrichtungsseite; fehlende Felder bleiben, wie sie sind.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Aenderung {
    pub cpu_prozent: Option<f64>,
    pub ram_mb: Option<f64>,
    pub start_staedte: Option<u32>,
    pub max_staedte: Option<u32>,
    pub speicher_minuten: Option<i64>,
    pub engine: Option<String>,
    pub massstab_m: Option<f64>,
    pub vorlagen: Option<Vec<Vorlage>>,
    pub tft: Option<TftEinstellungen>,
    pub folgestaedte_automatisch: Option<bool>,
    pub schnelldurchlauf: Option<SchnellEinstellungen>,
}

impl Einstellungen {
    /// Vorbelegung aus den Umgebungsvariablen.
    pub fn vorgabe(cfg: &Config, ram: RamBereich) -> Self {
        let vorlage = |i: usize| Vorlage {
            name: if i == 0 {
                cfg.stadt_name.clone()
            } else {
                NAMEN[i].to_string()
            },
            wirtschaft: cfg.wirtschaft.key().to_string(),
            einwohner: cfg.start_einwohner as u32,
            bloecke: cfg.stadt_bloecke as u32,
            steuer: (cfg.start_steuer * 100.0).round() as u32,
            forschungswahl: cfg.forschungswahl.key().to_string(),
        };
        let mut e = Self {
            cpu_prozent: cfg.cpu_limit_prozent,
            ram_mb: cfg.ram_mb.unwrap_or_else(|| ram.mitte()),
            start_staedte: cfg.start_staedte,
            max_staedte: cfg.max_staedte,
            speicher_minuten: i64::from(cfg.speicher_minuten),
            engine: cfg.api_engine.clone(),
            massstab_m: massstab_vorgabe(),
            vorlagen: (0..START_STAEDTE_MAX as usize).map(vorlage).collect(),
            tft: TftEinstellungen::default(),
            folgestaedte_automatisch: false,
            schnelldurchlauf: SchnellEinstellungen::default(),
        };
        e.begrenzen(ram);
        e
    }

    /// Bringt alle Werte in ihre Bereiche.
    pub fn begrenzen(&mut self, ram: RamBereich) {
        let num = |v: f64, min: f64, max: f64, def: f64| {
            if v.is_finite() {
                v.clamp(min, max)
            } else {
                def
            }
        };
        self.cpu_prozent = num(self.cpu_prozent, CPU_MIN, CPU_MAX, 30.0).round();
        self.ram_mb = num(self.ram_mb, ram.min_mb, ram.max_mb, ram.mitte()).round();
        self.start_staedte = self.start_staedte.clamp(1, START_STAEDTE_MAX);
        self.max_staedte = self
            .max_staedte
            .clamp(self.start_staedte, STAEDTE_OBERGRENZE);
        self.speicher_minuten = self.speicher_minuten.clamp(SPEICHER_MIN, SPEICHER_MAX);
        self.engine = self.engine.trim().chars().take(40).collect();
        self.massstab_m = num(self.massstab_m, 0.5, 100.0, 8.0);
        self.tft.ruhe_minuten = self
            .tft
            .ruhe_minuten
            .clamp(RUHE_MINUTEN_MIN, RUHE_MINUTEN_MAX);
        let max_ew = self.max_einwohner_je_stadt().max(EINWOHNER_MIN as f64) as u32;
        self.schnelldurchlauf.begrenzen(max_ew);
        for name in NAMEN.iter().skip(self.vorlagen.len()) {
            self.vorlagen.push(Vorlage {
                name: name.to_string(),
                wirtschaft: System::Kapitalismus.key().to_string(),
                einwohner: 500,
                bloecke: 10,
                steuer: 10,
                forschungswahl: forschungswahl_vorgabe(),
            });
        }
        self.vorlagen.truncate(START_STAEDTE_MAX as usize);
        for (i, v) in self.vorlagen.iter_mut().enumerate() {
            let name: String = v.name.trim().chars().take(40).collect();
            v.name = if name.is_empty() {
                NAMEN[i].to_string()
            } else {
                name
            };
            v.wirtschaft = System::parse(&v.wirtschaft)
                .unwrap_or(System::Kapitalismus)
                .key()
                .to_string();
            v.einwohner = v.einwohner.clamp(EINWOHNER_MIN, max_ew.min(2000));
            v.bloecke = v.bloecke.clamp(6, 16);
            v.steuer = ((v.steuer.min(60) as f64 / 5.0).round() * 5.0) as u32;
            v.forschungswahl = Forschungswahl::parse(&v.forschungswahl)
                .unwrap_or_default()
                .key()
                .to_string();
        }
    }

    /// Durch so viele Städte wird der Speicher geteilt: mindestens 8, bei einer
    /// Obergrenze von 9 Städten durch 9.
    pub fn teiler(&self) -> u32 {
        self.max_staedte.max(TEILER_STAEDTE)
    }

    /// Höchstzahl je Stadt: Speichergrenze geteilt durch `teiler()`, unabhängig davon,
    /// wie viele Städte gerade laufen. Eine neue Folgestadt senkt so die Grenze der
    /// anderen nicht.
    pub fn max_einwohner_je_stadt(&self) -> f64 {
        (einwohner_fuer(self.ram_mb) as f64 / f64::from(self.teiler())).clamp(20.0, 100_000.0)
    }

    /// Übernimmt eine Änderung. Nach dem ersten Start sinkt die Obergrenze der Städte
    /// nicht mehr und nie unter die Zahl der laufenden Städte.
    pub fn aendern(
        &mut self,
        a: Aenderung,
        gegruendet: bool,
        laufend: u32,
        ram: RamBereich,
    ) -> Result<(), String> {
        if let Some(m) = a.max_staedte {
            if gegruendet && m < self.max_staedte {
                return Err(format!(
                    "Die Obergrenze der Städte kann nur steigen (jetzt {})",
                    self.max_staedte
                ));
            }
            if m < laufend {
                return Err(format!("Es laufen schon {laufend} Städte"));
            }
        }
        let mut neu = self.clone();
        if let Some(v) = a.cpu_prozent {
            neu.cpu_prozent = v;
        }
        if let Some(v) = a.ram_mb {
            neu.ram_mb = v;
        }
        if let Some(v) = a.start_staedte {
            neu.start_staedte = v;
        }
        if let Some(v) = a.max_staedte {
            neu.max_staedte = v;
        }
        if let Some(v) = a.speicher_minuten {
            neu.speicher_minuten = v;
        }
        if let Some(v) = a.engine {
            neu.engine = v;
        }
        if let Some(v) = a.massstab_m {
            neu.massstab_m = v;
        }
        if let Some(v) = a.vorlagen {
            neu.vorlagen = v;
        }
        if let Some(v) = a.tft {
            neu.tft = v;
        }
        if let Some(v) = a.folgestaedte_automatisch {
            neu.folgestaedte_automatisch = v;
        }
        if let Some(v) = a.schnelldurchlauf {
            neu.schnelldurchlauf = v;
        }
        neu.begrenzen(ram);
        // die Obergrenze bleibt mindestens bei den laufenden Städten
        neu.max_staedte = neu.max_staedte.max(laufend);
        *self = neu;
        Ok(())
    }

    pub fn intervall_ms(&self) -> i64 {
        self.speicher_minuten * 60_000
    }

    pub fn path(data_dir: &Path) -> PathBuf {
        data_dir.join(SETTINGS_FILE)
    }

    /// Liest die gespeicherten Einstellungen; ohne Datei gilt die Vorbelegung.
    pub fn laden(data_dir: &Path, cfg: &Config, ram: RamBereich) -> Self {
        let vorgabe = Self::vorgabe(cfg, ram);
        match std::fs::read(Self::path(data_dir)) {
            Ok(raw) => {
                match serde_json::from_slice::<Self>(&raw) {
                    Ok(mut e) => {
                        e.begrenzen(ram);
                        e
                    }
                    Err(e) => {
                        eprintln!("[einrichtung] {SETTINGS_FILE} nicht lesbar ({e}), nehme die Vorbelegung");
                        vorgabe
                    }
                }
            }
            Err(_) => vorgabe,
        }
    }

    pub fn speichern(&self, data_dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(data_dir)?;
        let json = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        let path = Self::path(data_dir);
        let tmp = data_dir.join(format!("{SETTINGS_FILE}.tmp"));
        std::fs::write(&tmp, json)?;
        std::fs::rename(tmp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ram() -> RamBereich {
        RamBereich {
            min_mb: 100.0,
            max_mb: 500.0,
        }
    }

    fn base() -> Einstellungen {
        Einstellungen::vorgabe(&Config::default(), ram())
    }

    mod ram_bereich_aus {
        use super::*;

        #[test]
        fn free_memory_minus_reserve_capped_by_container() {
            let r = RamBereich::aus(Some(700.0), None);
            assert_eq!((r.min_mb, r.max_mb), (100.0, 600.0));
            let r = RamBereich::aus(Some(700.0), Some(256.0));
            assert_eq!(r.max_mb, 256.0);
        }

        #[test]
        fn never_below_the_minimum() {
            let r = RamBereich::aus(Some(150.0), None);
            assert_eq!(r.max_mb, 100.0);
            assert_eq!(r.mitte(), 100.0);
        }
    }

    mod parsers {
        use super::*;

        #[test]
        fn reads_mem_available() {
            let t = "MemTotal:  948304 kB\nMemFree: 1000 kB\nMemAvailable:  716800 kB\n";
            assert_eq!(mem_available_mb(t), Some(700.0));
            assert_eq!(mem_available_mb("MemTotal: 1 kB"), None);
        }

        #[test]
        fn cgroup_max_means_no_limit() {
            assert_eq!(cgroup_limit_mb("268435456\n"), Some(256.0));
            assert_eq!(cgroup_limit_mb("max\n"), None);
            assert_eq!(cgroup_limit_mb("9223372036854771712"), None);
        }
    }

    mod einwohner_fuer {
        use super::*;

        #[test]
        fn about_five_kb_per_resident_after_the_base() {
            assert_eq!(einwohner_fuer(130.0), 20_480);
            assert_eq!(einwohner_fuer(256.0), 46_284);
            assert_eq!(einwohner_fuer(20.0), 0);
        }
    }

    mod max_einwohner_je_stadt {
        use super::*;

        #[test]
        fn always_split_by_eight_cities() {
            let mut e = base();
            e.ram_mb = 256.0;
            e.max_staedte = 3;
            assert_eq!(e.max_einwohner_je_stadt(), 46_284.0 / 8.0);
            e.max_staedte = 8;
            assert_eq!(e.max_einwohner_je_stadt(), 46_284.0 / 8.0);
        }

        #[test]
        fn split_by_nine_when_nine_cities_are_allowed() {
            let mut e = base();
            e.ram_mb = 256.0;
            e.max_staedte = 9;
            assert_eq!(e.teiler(), 9);
            assert_eq!(e.max_einwohner_je_stadt(), 46_284.0 / 9.0);
        }

        #[test]
        fn capped_at_one_hundred_thousand() {
            let mut e = base();
            e.ram_mb = 16_000.0;
            assert_eq!(e.max_einwohner_je_stadt(), 100_000.0);
        }
    }

    mod vorgabe {
        use super::*;

        #[test]
        fn follows_the_specification_defaults() {
            let e = base();
            assert_eq!(e.cpu_prozent, 30.0);
            assert_eq!(e.ram_mb, 300.0, "Mitte des Bereichs");
            assert_eq!((e.start_staedte, e.max_staedte), (1, 3));
            assert_eq!(e.speicher_minuten, 60);
            assert_eq!(e.massstab_m, 8.0);
            assert_eq!(e.vorlagen.len(), 3);
            assert_eq!(e.vorlagen[0].name, "Neustadt");
            assert_eq!(e.vorlagen[0].wirtschaft, "kapitalismus");
            assert_eq!(e.vorlagen[0].einwohner, 500);
            assert_eq!(e.vorlagen[0].steuer, 10);
        }

        #[test]
        fn environment_values_are_clamped() {
            let cfg = Config {
                cpu_limit_prozent: 100.0,
                ram_mb: Some(5000.0),
                speicher_minuten: 1,
                ..Config::default()
            };
            let e = Einstellungen::vorgabe(&cfg, ram());
            assert_eq!(e.cpu_prozent, 90.0);
            assert_eq!(e.ram_mb, 500.0);
            assert_eq!(e.speicher_minuten, 1);
        }
    }

    mod forschungswahl {
        use super::*;

        #[test]
        fn default_is_the_mayor_and_unknown_values_fall_back() {
            let mut e = base();
            assert_eq!(e.vorlagen[0].forschungswahl, "buergermeister");
            e.vorlagen[1].forschungswahl = "Einwohner".into();
            e.vorlagen[2].forschungswahl = "Los".into();
            e.begrenzen(ram());
            assert_eq!(e.vorlagen[1].forschungswahl, "einwohner");
            assert_eq!(e.vorlagen[2].forschungswahl, "buergermeister");
        }

        #[test]
        fn old_settings_file_gets_mayor_and_confirmation() {
            let mut v = serde_json::to_value(base()).unwrap();
            v.as_object_mut().unwrap().remove("folgestaedteAutomatisch");
            for t in v["vorlagen"].as_array_mut().unwrap() {
                t.as_object_mut().unwrap().remove("forschungswahl");
            }
            let e: Einstellungen = serde_json::from_value(v).unwrap();
            assert!(!e.folgestaedte_automatisch);
            assert_eq!(e.vorlagen[0].forschungswahl, "buergermeister");
        }
    }

    mod tft_einstellungen {
        use super::*;

        #[test]
        fn default_is_standby_after_two_hours() {
            let t = base().tft;
            assert!(t.ruhe_aktiv);
            assert_eq!(t.ruhe_art, RuheArt::Standby);
            assert_eq!(t.ruhe_minuten, 120);
        }

        #[test]
        fn reads_camel_case_and_fills_missing_fields() {
            let t: TftEinstellungen =
                serde_json::from_str(r#"{"ruheArt":"bildschirmschoner","ruheMinuten":5}"#).unwrap();
            assert_eq!(t.ruhe_art, RuheArt::Bildschirmschoner);
            assert_eq!(t.ruhe_minuten, 5);
            assert!(t.ruhe_aktiv, "fehlendes Feld = Vorgabe");
            assert!(serde_json::from_str::<TftEinstellungen>(r#"{"ruheArt":"blinken"}"#).is_err());
        }

        #[test]
        fn old_settings_file_without_tft_gets_the_default() {
            let mut v = serde_json::to_value(base()).unwrap();
            v.as_object_mut().unwrap().remove("tft");
            let e: Einstellungen = serde_json::from_value(v).unwrap();
            assert_eq!(e.tft, TftEinstellungen::default());
        }
    }

    mod aendern {
        use super::*;

        #[test]
        fn tft_rest_mode_is_changed_and_minutes_are_clamped() {
            let mut e = base();
            let a = Aenderung {
                tft: Some(TftEinstellungen {
                    ruhe_aktiv: false,
                    ruhe_art: RuheArt::Bildschirmschoner,
                    ruhe_minuten: 0,
                }),
                ..Default::default()
            };
            e.aendern(a, true, 1, ram()).unwrap();
            assert!(!e.tft.ruhe_aktiv);
            assert_eq!(e.tft.ruhe_art, RuheArt::Bildschirmschoner);
            assert_eq!(e.tft.ruhe_minuten, 1);
            let a = Aenderung {
                tft: Some(TftEinstellungen {
                    ruhe_minuten: 5000,
                    ..TftEinstellungen::default()
                }),
                ..Default::default()
            };
            e.aendern(a, true, 1, ram()).unwrap();
            assert_eq!(e.tft.ruhe_minuten, 1440);
        }

        #[test]
        fn other_changes_keep_the_tft_settings() {
            let mut e = base();
            e.tft.ruhe_art = RuheArt::Bildschirmschoner;
            let a = Aenderung {
                cpu_prozent: Some(50.0),
                ..Default::default()
            };
            e.aendern(a, true, 1, ram()).unwrap();
            assert_eq!(e.tft.ruhe_art, RuheArt::Bildschirmschoner);
        }

        #[test]
        fn save_interval_zero_becomes_one_and_241_becomes_240() {
            let mut e = base();
            let a = Aenderung {
                speicher_minuten: Some(0),
                ..Default::default()
            };
            e.aendern(a, true, 1, ram()).unwrap();
            assert_eq!(e.speicher_minuten, 1);
            let a = Aenderung {
                speicher_minuten: Some(241),
                ..Default::default()
            };
            e.aendern(a, true, 1, ram()).unwrap();
            assert_eq!(e.speicher_minuten, 240);
            assert_eq!(e.intervall_ms(), 240 * 60_000);
        }

        #[test]
        fn city_cap_only_rises_after_founding() {
            let mut e = base();
            let lower = Aenderung {
                max_staedte: Some(2),
                ..Default::default()
            };
            assert!(
                e.aendern(lower.clone(), false, 0, ram()).is_ok(),
                "vor dem Start frei"
            );
            assert_eq!(e.max_staedte, 2);
            let err = e
                .aendern(
                    Aenderung {
                        max_staedte: Some(1),
                        ..Default::default()
                    },
                    true,
                    1,
                    ram(),
                )
                .unwrap_err();
            assert!(err.contains("nur steigen"));
            e.aendern(
                Aenderung {
                    max_staedte: Some(5),
                    cpu_prozent: Some(95.0),
                    ..Default::default()
                },
                true,
                1,
                ram(),
            )
            .unwrap();
            assert_eq!((e.max_staedte, e.cpu_prozent), (5, 90.0));
        }

        #[test]
        fn templates_are_cleaned_up() {
            let mut e = base();
            let mut v = e.vorlagen.clone();
            v[0].name = "   ".into();
            v[0].wirtschaft = "Tausch".into();
            v[0].einwohner = 3;
            v[0].steuer = 13;
            v[0].bloecke = 40;
            v.truncate(1);
            e.aendern(
                Aenderung {
                    vorlagen: Some(v),
                    start_staedte: Some(7),
                    ..Default::default()
                },
                false,
                0,
                ram(),
            )
            .unwrap();
            let v = &e.vorlagen[0];
            assert_eq!(v.name, "Neustadt");
            assert_eq!(v.wirtschaft, "kapitalismus");
            assert_eq!(v.einwohner, 50);
            assert_eq!(v.steuer, 15);
            assert_eq!(v.bloecke, 16);
            assert_eq!(e.vorlagen.len(), 3, "immer drei Vorlagen");
            assert_eq!(e.start_staedte, 3);
        }
    }

    mod laden {
        use super::*;

        #[test]
        fn saved_values_win_over_the_environment() {
            let dir = std::env::temp_dir().join(format!("citysim-settings-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let mut e = base();
            e.cpu_prozent = 55.0;
            e.speichern(&dir).unwrap();
            let back = Einstellungen::laden(&dir, &Config::default(), ram());
            assert_eq!(back.cpu_prozent, 55.0);
        }

        #[test]
        fn missing_or_broken_file_gives_defaults() {
            let dir =
                std::env::temp_dir().join(format!("citysim-settings-bad-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            assert_eq!(
                Einstellungen::laden(&dir, &Config::default(), ram()),
                base()
            );
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(Einstellungen::path(&dir), b"{kaputt").unwrap();
            assert_eq!(
                Einstellungen::laden(&dir, &Config::default(), ram()),
                base()
            );
        }
    }
}
