//! Schnelldurchlauf (Baustein B12): 500–10.000 Jahre mit bis zu 8 Städten ohne
//! jede Eingabe, so schnell wie die CPU-Grenze erlaubt, am Ende ein Endbericht.
//!
//! - Jede Stadt rechnet im Tagesschritt (`Simulation::step_day`, Baustein B13).
//! - Gleichschritt: alle lebenden Städte rechnen einen Tag (je Stadt ein Thread, bei
//!   weniger erlaubten Kernen teilen sich Städte einen Thread), danach folgt der
//!   Weltschritt (Folgestädte, Aussterben, Jahreswerte, Zwischenstand), dann der
//!   nächste Tag. Handel und Krieg kommen mit M8 in den Weltschritt.
//! - CPU-Regler: Budget = CPU-Grenze × Kerne. Die Prozess-CPU bleibt über ein
//!   Fenster von 1 s unter dem Budget; dazu schläft der Lauf in Scheiben von 50 ms.
//!   Die Rechen-Threads laufen mit niedrigster Priorität (nice 19).
//! - Die Städte stehen wie gewohnt in der Welt (3D-Ansicht, API, Umschalter); der
//!   normale Takt lässt sie in Ruhe. An Browser gehen nur alle 2 s die Kennzahlen und
//!   die Gebäude-Änderungen, keine Figuren; das Licht steht auf 9 Uhr.
//! - Alle 100 Jahre ein Zwischenstand unter `data/ergebnisse/lauf-<Datum>/`. Der Lauf
//!   rechnet danach mit genau dem geladenen Stand weiter; so geht es nach einem
//!   Neustart mit gleichem Seed identisch weiter.
//! - Ende beim Zieljahr, wenn keine Stadt mehr lebt und keine Reisenden warten, oder
//!   mit „Abbrechen“: Endbericht als `bericht.json`, `staedte.csv`, `jahre.csv`.

use crate::config::{Config, DAY};
use crate::server::http::lock;
use crate::server::storage::SavedCity;
use crate::server::ticker::{process_cpu_us, schnell_frames};
use crate::server::welt::{folge_name, thread_cpu_us, FolgeWahl, Welt};
use crate::sim::economy::{System, SYSTEME};
use crate::sim::model::Event;
use crate::sim::steering::Forschungswahl;
use crate::sim::Simulation;
use crate::util::rng::Rng;
use crate::util::{r1, r2};
use flate2::read::{GzDecoder, MultiGzDecoder};
use flate2::write::GzEncoder;
use flate2::Compression;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

pub const JAHRE_MIN: u32 = 500;
pub const JAHRE_MAX: u32 = 10_000;
pub const JAHRE_SCHRITT: u32 = 100;
/// Höchstens so viele lebende Städte gleichzeitig (Rückfrage R12).
pub const STAEDTE_MAX: u32 = 8;
/// Zwischenstand alle so viele Jahre.
pub const ZWISCHENSTAND_JAHRE: u64 = 100;
/// Schlafscheibe des CPU-Reglers.
pub const SCHEIBE_MS: u64 = 50;
/// Messfenster des CPU-Reglers.
pub const FENSTER_US: u64 = 1_000_000;
/// Ausgabe an offene Ansichten (echte Zeit).
pub const AUSGABE_MS: i64 = 2_000;
/// Wirtschaftsart, die der Seed würfelt.
pub const ZUFAELLIG: &str = "zufaellig";
/// Gemessene Rechenzeit im Tagesschritt je Einwohner und Tag auf einem Kern mit
/// 2,1 GHz (23.12.2026: 29 ms je Tag bei rund 1.150 Einwohnern); für die Schätzung
/// der Laufzeit auf der Einrichtungsseite.
pub const MS_JE_EINWOHNER_TAG: f64 = 0.025;
/// Startstädte: Abstand zueinander und Folgestädte zur Herkunft in km (Rückfrage R25).
pub const START_ABSTAND_KM: (f64, f64) = (40.0, 120.0);
pub const FOLGE_ABSTAND_KM: (f64, f64) = (20.0, 60.0);
pub const ZWISCHENSTAND_DATEI: &str = "zwischenstand.json.gz";
pub const BERICHT_DATEI: &str = "bericht.json";
pub const ERGEBNIS_ORDNER: &str = "ergebnisse";
pub const LAUF_VERSION: u32 = 1;
/// Kartenaufnahme je Stadt alle so viele Jahre (Rückfrage R17), dazu eine bei der
/// Gründung und eine am Ende des Laufs.
pub const AUFNAHME_JAHRE: u32 = 10;
pub const AUFNAHMEN_ORDNER: &str = "aufnahmen";

const NAMEN: [&str; 8] = [
    "Lindenhain",
    "Sonnwiese",
    "Ahornbrück",
    "Eschenrode",
    "Kieferstedt",
    "Weidenau",
    "Buchenfels",
    "Ulmendorf",
];

// =================================================================== Einstellungen

/// Eine Startstadt des Schnelldurchlaufs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SchnellVorlage {
    pub name: String,
    /// eines der fünf Systeme oder `zufaellig`
    pub wirtschaft: String,
    pub einwohner: u32,
    pub bloecke: u32,
    pub steuer: u32,
    /// einwohner oder buergermeister (keine Wahl von Hand: niemand wartet auf Eingaben)
    pub forschungswahl: String,
}

impl Default for SchnellVorlage {
    fn default() -> Self {
        Self::vorgabe(0)
    }
}

impl SchnellVorlage {
    /// Vorbelegung (Rückfrage R13): Name aus der Liste, Wirtschaftsart im Wechsel über
    /// alle fünf Systeme, 500 Einwohner, 10 Blöcke, Steuer 10 %, Bürgermeister.
    pub fn vorgabe(i: usize) -> Self {
        Self {
            name: NAMEN[i % NAMEN.len()].to_string(),
            wirtschaft: SYSTEME[i % SYSTEME.len()].key().to_string(),
            einwohner: 500,
            bloecke: 10,
            steuer: 10,
            forschungswahl: Forschungswahl::Buergermeister.key().to_string(),
        }
    }

    fn begrenzen(&mut self, i: usize, max_ew: u32) {
        let name: String = self.name.trim().chars().take(40).collect();
        self.name = if name.is_empty() {
            NAMEN[i % NAMEN.len()].to_string()
        } else {
            name
        };
        if self.wirtschaft != ZUFAELLIG {
            self.wirtschaft = System::parse(&self.wirtschaft)
                .unwrap_or(SYSTEME[i % SYSTEME.len()])
                .key()
                .to_string();
        }
        self.einwohner = self.einwohner.clamp(50, max_ew.clamp(50, 2000));
        self.bloecke = self.bloecke.clamp(6, 16);
        self.steuer = ((self.steuer.min(60) as f64 / 5.0).round() * 5.0) as u32;
        self.forschungswahl = match Forschungswahl::parse(&self.forschungswahl) {
            Some(Forschungswahl::Einwohner) => Forschungswahl::Einwohner,
            _ => Forschungswahl::Buergermeister,
        }
        .key()
        .to_string();
    }
}

/// Reiter „Schnelldurchlauf“ der Einrichtungsseite.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SchnellEinstellungen {
    pub jahre: u32,
    pub start_staedte: u32,
    /// % aller Kerne zusammen
    pub cpu_prozent: f64,
    /// immer 8 Vorlagen; es starten die ersten `start_staedte`
    pub staedte: Vec<SchnellVorlage>,
    /// Handel und Krieg (wirken ab M8)
    pub handel_krieg: bool,
    /// leer = zufällig
    pub seed: Option<u32>,
    /// zusätzliche Obergrenze je Stadt (Rückfrage R30); leer = nur der Speicher
    pub max_einwohner: Option<u32>,
}

impl Default for SchnellEinstellungen {
    fn default() -> Self {
        Self {
            jahre: 1_000,
            start_staedte: 4,
            cpu_prozent: 50.0,
            staedte: (0..STAEDTE_MAX as usize)
                .map(SchnellVorlage::vorgabe)
                .collect(),
            handel_krieg: true,
            seed: None,
            max_einwohner: None,
        }
    }
}

impl SchnellEinstellungen {
    /// Bringt alle Werte in ihre Bereiche; `max_ew` = Höchstzahl je Stadt aus dem Speicher.
    pub fn begrenzen(&mut self, max_ew: u32) {
        let j = self.jahre.clamp(JAHRE_MIN, JAHRE_MAX);
        self.jahre = (j + JAHRE_SCHRITT / 2) / JAHRE_SCHRITT * JAHRE_SCHRITT;
        self.start_staedte = self.start_staedte.clamp(1, STAEDTE_MAX);
        self.cpu_prozent = if self.cpu_prozent.is_finite() {
            self.cpu_prozent.clamp(10.0, 90.0).round()
        } else {
            50.0
        };
        self.staedte.truncate(STAEDTE_MAX as usize);
        for i in self.staedte.len()..STAEDTE_MAX as usize {
            self.staedte.push(SchnellVorlage::vorgabe(i));
        }
        for (i, v) in self.staedte.iter_mut().enumerate() {
            v.begrenzen(i, max_ew);
        }
        self.max_einwohner = self.max_einwohner.map(|m| m.max(50));
    }

    /// Geschätzte Laufzeit in Sekunden auf `kerne` Kernen mit 2,1 GHz, wenn jede Stadt
    /// `einwohner` Einwohner hat (Rückfrage R30).
    pub fn schaetzung_s(&self, kerne: usize, einwohner: f64, staedte: u32) -> f64 {
        let budget = self.cpu_prozent / 100.0 * kerne.max(1) as f64;
        let parallel = budget.min(f64::from(staedte.max(1)));
        let tage = f64::from(self.jahre) * 80.0;
        tage * f64::from(staedte) * einwohner * MS_JE_EINWOHNER_TAG / 1000.0 / parallel
    }
}

// =================================================================== Stand des Laufs

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Laeuft,
    Pausiert,
    Fertig,
    Abgebrochen,
}

impl Status {
    pub fn key(self) -> &'static str {
        match self {
            Status::Laeuft => "laeuft",
            Status::Pausiert => "pausiert",
            Status::Fertig => "fertig",
            Status::Abgebrochen => "abgebrochen",
        }
    }
}

/// Kennzahlen einer Stadt am Ende eines Jahres.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JahrWerte {
    pub jahr: u32,
    pub einwohner: u32,
    pub zufriedenheit: f64,
    pub bip_kopf: f64,
    pub gini: f64,
    pub arbeitslosenquote: f64,
    pub luft: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Wechsel {
    pub jahr: u32,
    pub von: String,
    pub nach: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StadtEnde {
    pub jahr: u32,
    /// ausgestorben, erobert (M8) oder laufend (Ende des Laufs)
    pub grund: String,
}

/// Eine Stadt des Laufs, auch nach ihrem Ende.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaufStadt {
    pub nr: u32,
    pub name: String,
    /// Angaben der Gründung (Wirtschaftsart aufgelöst); daraus entsteht die Stadt beim
    /// Laden des Zwischenstands wieder
    pub vorlage: SchnellVorlage,
    pub seed: u32,
    /// Folgestadt von (Nummer); `None` = Startstadt
    pub herkunft: Option<u32>,
    pub gruendung_jahr: u32,
    pub ende: Option<StadtEnde>,
    /// Ort auf der Weltkarte in km
    pub x_km: f64,
    pub y_km: f64,
    pub system: String,
    pub wechsel: Vec<Wechsel>,
    pub hoechst_einwohner: u32,
    pub hoechst_jahr: u32,
    pub einwohner: u32,
    pub generationen: u16,
    pub forschung_stufen: u32,
    pub forschung_jahr: Option<u32>,
    pub jahre: Vec<JahrWerte>,
    pub katastrophen: BTreeMap<String, u32>,
    pub taten: u32,
    pub aufgeklaert: u32,
    pub folgestaedte: Vec<u32>,
    /// Endauswertung der Stadt (beim Ende)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endauswertung: Option<Value>,
}

impl LaufStadt {
    fn neu(nr: u32, sim: &Simulation, herkunft: Option<u32>, jahr: u32, pos: (f64, f64)) -> Self {
        let (vorlage, seed) = vorlage_aus(&sim.cfg);
        Self {
            nr,
            name: sim.cfg.stadt_name.clone(),
            vorlage,
            seed,
            herkunft,
            gruendung_jahr: jahr,
            ende: None,
            x_km: r1(pos.0),
            y_km: r1(pos.1),
            system: sim.economy.system.key().to_string(),
            wechsel: Vec::new(),
            hoechst_einwohner: sim.residents.len() as u32,
            hoechst_jahr: jahr,
            einwohner: sim.residents.len() as u32,
            generationen: sim.life.generationen,
            forschung_stufen: sim.research.erforscht.len() as u32,
            forschung_jahr: None,
            jahre: Vec::new(),
            katastrophen: BTreeMap::new(),
            taten: 0,
            aufgeklaert: 0,
            folgestaedte: Vec::new(),
            endauswertung: None,
        }
    }

    /// Mittelwert einer Jahreskennzahl über die Lebenszeit der Stadt.
    pub fn mittel(&self, f: impl Fn(&JahrWerte) -> f64) -> f64 {
        if self.jahre.is_empty() {
            return 0.0;
        }
        r2(self.jahre.iter().map(f).sum::<f64>() / self.jahre.len() as f64)
    }

    pub fn lebensdauer(&self, jahr_jetzt: u32) -> u32 {
        let ende = self.ende.as_ref().map_or(jahr_jetzt, |e| e.jahr);
        ende.saturating_sub(self.gruendung_jahr)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ereignis {
    pub jahr: u32,
    /// gruendung, folgestadt, systemwechsel, ausgestorben, ende
    pub art: String,
    pub stadt: Option<u32>,
    pub text: String,
}

/// Alles, was den Lauf ausmacht (im Zwischenstand gespeichert).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaufStand {
    pub version: u32,
    /// Ordnername `lauf-<datum>`
    pub datum: String,
    pub einstellungen: SchnellEinstellungen,
    pub seed: u32,
    /// Zufall der Welt (Wirtschaftsart „zufällig“, Orte auf der Weltkarte)
    pub rng: u32,
    /// gerechnete Tage
    pub tag: u64,
    pub tage_je_jahr: u64,
    pub status: Status,
    pub grund: Option<String>,
    pub staedte: Vec<LaufStadt>,
    pub zeitleiste: Vec<Ereignis>,
    /// reine Rechenzeit (ohne Pausen) in s
    pub rechenzeit_s: f64,
    pub naechste_stadt: u32,
}

impl LaufStand {
    /// Laufendes Jahr, bei 1 beginnend.
    pub fn jahr(&self) -> u32 {
        (self.tag / self.tage_je_jahr.max(1)) as u32 + 1
    }

    /// Abgeschlossene Jahre.
    pub fn jahre_fertig(&self) -> u32 {
        (self.tag / self.tage_je_jahr.max(1)) as u32
    }

    pub fn ziel_tage(&self) -> u64 {
        u64::from(self.einstellungen.jahre) * self.tage_je_jahr
    }

    pub fn stadt_mut(&mut self, nr: u32) -> Option<&mut LaufStadt> {
        self.staedte.iter_mut().find(|s| s.nr == nr)
    }

    fn ereignis(&mut self, art: &str, stadt: Option<u32>, text: String) {
        let jahr = self.jahr();
        self.zeitleiste.push(Ereignis {
            jahr,
            art: art.into(),
            stadt,
            text,
        });
    }
}

/// Zwischenstand: der Lauf und alle Städte, die noch in der Welt stehen.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Zwischenstand {
    pub lauf: LaufStand,
    pub naechste_stadt: u32,
    pub staedte: Vec<SavedCity>,
}

// =================================================================== Kartenaufnahmen

/// Momentaufnahme der Karte einer Stadt; das Raster ist das von
/// `/api/v1/staedte/{id}/anzeige` (W, I, V, O auf bebauten Grundstücken).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Aufnahme {
    /// abgeschlossene Jahre des Laufs (0 = Gründung der Startstädte)
    pub jahr: u32,
    pub einwohner: u32,
    pub groesse: usize,
    pub raster: Vec<String>,
}

impl Aufnahme {
    pub fn von(sim: &Simulation, jahr: u32) -> Self {
        Self {
            jahr,
            einwohner: sim.residents.len() as u32,
            groesse: sim.world.size,
            raster: crate::server::api_v1::raster(sim, true),
        }
    }
}

#[derive(Deserialize)]
struct NurJahr {
    jahr: u32,
}

/// `aufnahmen/stadt-<nr>.jsonl.gz` im Ordner des Laufs.
pub fn aufnahme_datei(dir: &Path, nr: u32) -> PathBuf {
    dir.join(AUFNAHMEN_ORDNER)
        .join(format!("stadt-{nr}.jsonl.gz"))
}

/// Hängt Aufnahmen an die Dateien ihrer Städte an. Jede Aufnahme ist ein eigener
/// gzip-Abschnitt; so bleibt die Datei lesbar, auch wenn der Server mitten im
/// Schreiben endet.
pub fn aufnahmen_anhaengen(dir: &Path, neu: &[(u32, Aufnahme)]) -> std::io::Result<()> {
    for (nr, a) in neu {
        let path = aufnahme_datei(dir, *nr);
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        let mut line = serde_json::to_vec(a).map_err(std::io::Error::other)?;
        line.push(b'\n');
        let mut enc = GzEncoder::new(Vec::with_capacity(line.len() / 8), Compression::new(6));
        enc.write_all(&line)?;
        let gz = enc.finish()?;
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?;
        f.write_all(&gz)?;
    }
    Ok(())
}

/// Zeilen der Aufnahme-Datei mit ihrem Jahr, bis zur ersten unlesbaren Stelle.
fn aufnahme_zeilen(dir: &Path, nr: u32, mut f: impl FnMut(u32, String)) {
    let Ok(file) = std::fs::File::open(aufnahme_datei(dir, nr)) else {
        return;
    };
    let reader = std::io::BufReader::new(MultiGzDecoder::new(std::io::BufReader::new(file)));
    for line in reader.lines() {
        let Ok(line) = line else { break };
        if let Ok(j) = serde_json::from_str::<NurJahr>(&line) {
            f(j.jahr, line);
        }
    }
}

/// Jahre aller Aufnahmen einer Stadt, aufsteigend. Nach dem Laden eines
/// Zwischenstands rechnet der Lauf Jahre neu; ein Jahr zählt dann einmal.
pub fn aufnahme_jahre(dir: &Path, nr: u32) -> Vec<u32> {
    let mut jahre = std::collections::BTreeSet::new();
    aufnahme_zeilen(dir, nr, |j, _| {
        jahre.insert(j);
    });
    jahre.into_iter().collect()
}

/// Bis zu `anzahl` Aufnahmen ab Jahr `ab` und das Jahr der nächsten danach. Bei
/// doppelten Jahren gilt die zuletzt geschriebene.
pub fn aufnahmen_lesen(
    dir: &Path,
    nr: u32,
    ab: u32,
    anzahl: usize,
) -> (Vec<Aufnahme>, Option<u32>) {
    let mut zeilen: BTreeMap<u32, String> = BTreeMap::new();
    aufnahme_zeilen(dir, nr, |j, line| {
        if j < ab {
            return;
        }
        zeilen.insert(j, line);
        if zeilen.len() > anzahl + 1 {
            zeilen.pop_last();
        }
    });
    let weiter = (zeilen.len() > anzahl)
        .then(|| zeilen.keys().last().copied())
        .flatten();
    let liste = zeilen
        .into_values()
        .take(anzahl)
        .filter_map(|l| serde_json::from_str(&l).ok())
        .collect();
    (liste, weiter)
}

/// Vorlage und Seed aus den Einstellungen einer laufenden Stadt.
pub fn vorlage_aus(c: &Config) -> (SchnellVorlage, u32) {
    (
        SchnellVorlage {
            name: c.stadt_name.clone(),
            wirtschaft: c.wirtschaft.key().to_string(),
            einwohner: c.start_einwohner as u32,
            bloecke: c.stadt_bloecke as u32,
            steuer: (c.start_steuer * 100.0).round() as u32,
            forschungswahl: c.forschungswahl.key().to_string(),
        },
        c.seed.unwrap_or(0),
    )
}

/// Einstellungen einer Stadt des Laufs aus Grundeinstellungen, Vorlage und Seed.
pub fn stadt_config(base: &Config, v: &SchnellVorlage, seed: u32) -> Config {
    let mut c = base.clone();
    c.stadt_name = v.name.clone();
    c.wirtschaft = System::parse(&v.wirtschaft).unwrap_or(System::Kapitalismus);
    c.start_einwohner = v.einwohner as usize;
    c.stadt_bloecke = v.bloecke as usize;
    c.start_steuer = f64::from(v.steuer) / 100.0;
    c.forschungswahl = Forschungswahl::parse(&v.forschungswahl).unwrap_or_default();
    c.seed = Some(seed);
    c
}

/// Seed der Stadt `nr` im Lauf: wie bei mehreren Städten im Normalbetrieb.
pub fn stadt_seed(seed: u32, nr: u32) -> u32 {
    seed.wrapping_add(nr.saturating_sub(1).wrapping_mul(7919))
}

/// Ordner der Ergebnisse.
pub fn ergebnis_dir(data_dir: &Path) -> PathBuf {
    data_dir.join(ERGEBNIS_ORDNER)
}

/// Offener Lauf (Zwischenstand ohne Endbericht), der neueste zuerst.
pub fn offener_lauf(data_dir: &Path) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(ergebnis_dir(data_dir))
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("lauf-"))
                && p.join(ZWISCHENSTAND_DATEI).exists()
                && !p.join(BERICHT_DATEI).exists()
        })
        .collect();
    dirs.sort();
    dirs.pop()
}

pub fn zwischenstand_lesen(dir: &Path) -> Result<Zwischenstand, String> {
    let raw = std::fs::read(dir.join(ZWISCHENSTAND_DATEI)).map_err(|e| e.to_string())?;
    let mut json = Vec::new();
    GzDecoder::new(&raw[..])
        .read_to_end(&mut json)
        .map_err(|e| e.to_string())?;
    serde_json::from_slice(&json).map_err(|e| e.to_string())
}

fn schreiben(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, data)?;
    std::fs::rename(tmp, path)
}

// =================================================================== CPU-Regler

/// Hält die verbrauchte CPU-Zeit über ein Fenster von 1 s unter dem Budget.
#[derive(Debug, Clone)]
pub struct Regler {
    /// erlaubte Kerne (CPU-Grenze × Kerne)
    pub budget: f64,
    cpu0: u64,
    wall0: u64,
    /// zuletzt gemessener Anteil an allen Kernen in %
    pub anteil: f64,
    kerne: f64,
}

impl Regler {
    pub fn new(cpu_prozent: f64, kerne: usize, cpu_us: u64, wall_us: u64) -> Self {
        let kerne = kerne.max(1) as f64;
        Self {
            budget: (cpu_prozent / 100.0 * kerne).max(0.01),
            cpu0: cpu_us,
            wall0: wall_us,
            anteil: 0.0,
            kerne,
        }
    }

    /// Neues Fenster (nach einer Pause).
    pub fn reset(&mut self, cpu_us: u64, wall_us: u64) {
        self.cpu0 = cpu_us;
        self.wall0 = wall_us;
    }

    /// So lange (µs) muss der Lauf jetzt schlafen, damit die CPU-Zeit seit Beginn des
    /// Fensters nicht mehr als `budget` Kerne braucht.
    pub fn pause_us(&mut self, cpu_us: u64, wall_us: u64) -> u64 {
        let cpu = cpu_us.saturating_sub(self.cpu0) as f64;
        let wall = wall_us.saturating_sub(self.wall0) as f64;
        let soll = cpu / self.budget;
        let pause = (soll - wall).max(0.0) as u64;
        if pause == 0 && wall >= FENSTER_US as f64 {
            self.anteil = cpu / wall / self.kerne * 100.0;
            self.reset(cpu_us, wall_us);
        }
        pause
    }

    /// So viele Threads rechnen gleichzeitig: aufgerundetes Budget, höchstens eine je Stadt.
    pub fn threads(&self, staedte: usize) -> usize {
        (self.budget.ceil() as usize).clamp(1, staedte.max(1))
    }
}

/// Niedrigste Priorität für den aufrufenden Thread (nice 19).
pub fn niedrige_prioritaet() {
    // SAFETY: setpriority und gettid ändern nur die Priorität des eigenen Threads.
    unsafe {
        let tid = libc::syscall(libc::SYS_gettid) as libc::id_t;
        libc::setpriority(libc::PRIO_PROCESS, tid, 19);
    }
}

/// Woher der Regler die verbrauchte CPU-Zeit nimmt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CpuQuelle {
    /// ganzer Prozess (Webserver eingeschlossen)
    Prozess,
    /// nur die Rechen-Threads des Laufs (für Tests im selben Prozess)
    Rechnen,
}

// =================================================================== Lauf

/// Ein Schnelldurchlauf: Stand, Steuerung und Rechen-Thread.
pub struct Lauf {
    pub einstellungen: SchnellEinstellungen,
    /// Seed des Laufs; Stadt `nr` bekommt `stadt_seed(seed, nr)`
    pub seed: u32,
    pub dir: PathBuf,
    stand: Mutex<LaufStand>,
    pause: AtomicBool,
    abbrechen: AtomicBool,
    beenden: AtomicBool,
    beendet: AtomicBool,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
    /// Änderungen für offene Ansichten bis zur nächsten Ausgabe
    puffer: Mutex<BTreeMap<u32, Vec<Event>>>,
    rechen_us: AtomicU64,
    /// geglättete Sekunden je Tag (für die Restzeit)
    s_je_tag: Mutex<f64>,
    anteil: Mutex<f64>,
    pub cpu_quelle: CpuQuelle,
    /// Zwischenstand alle so viele Tage
    pub zwischenstand_tage: u64,
}

fn guard<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Ausgang eines Tages im Gleichschritt.
#[derive(Debug, Clone, PartialEq)]
pub enum Tagesende {
    Weiter,
    Ende(String),
}

impl Lauf {
    /// Neuer Lauf ohne Städte (`gruenden` legt sie an).
    pub fn neu(welt: &Welt, mut e: SchnellEinstellungen, now_ms: i64) -> Arc<Self> {
        e.begrenzen(welt.einstellungen().max_einwohner_je_stadt() as u32);
        let seed = e.seed.unwrap_or_else(|| {
            let t = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default();
            (t.as_nanos() as u32) ^ 0x5bd1_e995
        });
        let datum = chrono::DateTime::from_timestamp_millis(now_ms)
            .unwrap_or_default()
            .with_timezone(&chrono::Local)
            .format("%Y-%m-%d-%H%M%S")
            .to_string();
        let mut dir = ergebnis_dir(&welt.data_dir).join(format!("lauf-{datum}"));
        let mut n = 1;
        while dir.exists() {
            dir = ergebnis_dir(&welt.data_dir).join(format!("lauf-{datum}-{n}"));
            n += 1;
        }
        let tage_je_jahr = (welt.cfg.jahr_ms / DAY).round().max(1.0) as u64;
        let stand = LaufStand {
            version: LAUF_VERSION,
            datum: dir
                .file_name()
                .map(|n| n.to_string_lossy().trim_start_matches("lauf-").to_string())
                .unwrap_or(datum),
            einstellungen: e.clone(),
            seed,
            rng: seed ^ 0x9e37_79b9,
            tag: 0,
            tage_je_jahr,
            status: Status::Laeuft,
            grund: None,
            staedte: Vec::new(),
            zeitleiste: Vec::new(),
            rechenzeit_s: 0.0,
            naechste_stadt: 1,
        };
        Arc::new(Self::aus_stand(stand, dir))
    }

    fn aus_stand(stand: LaufStand, dir: PathBuf) -> Self {
        Self {
            einstellungen: stand.einstellungen.clone(),
            seed: stand.seed,
            dir,
            pause: AtomicBool::new(stand.status == Status::Pausiert),
            stand: Mutex::new(stand),
            abbrechen: AtomicBool::new(false),
            beenden: AtomicBool::new(false),
            beendet: AtomicBool::new(false),
            thread: Mutex::new(None),
            puffer: Mutex::new(BTreeMap::new()),
            rechen_us: AtomicU64::new(0),
            s_je_tag: Mutex::new(0.0),
            anteil: Mutex::new(0.0),
            cpu_quelle: CpuQuelle::Prozess,
            zwischenstand_tage: ZWISCHENSTAND_JAHRE * 80,
        }
    }

    /// Lauf aus einem Zwischenstand (die Städte setzt `Welt::schnell_laden` ein).
    pub fn aus_zwischenstand(z: &Zwischenstand, dir: PathBuf) -> Arc<Self> {
        let mut lauf = Self::aus_stand(z.lauf.clone(), dir);
        lauf.zwischenstand_tage = ZWISCHENSTAND_JAHRE * z.lauf.tage_je_jahr;
        Arc::new(lauf)
    }

    pub fn stand(&self) -> LaufStand {
        guard(&self.stand).clone()
    }

    #[cfg(test)]
    pub(crate) fn stand_mut(&self) -> MutexGuard<'_, LaufStand> {
        guard(&self.stand)
    }

    /// Liest im Stand, ohne ihn zu kopieren (die Jahreswerte werden lang). `f` darf
    /// keine Stadt sperren: der Weltschritt sperrt Stand und dann Städte.
    pub fn mit_stand<R>(&self, f: impl FnOnce(&LaufStand) -> R) -> R {
        f(&guard(&self.stand))
    }

    /// Höchstzahl je Stadt: Speicher wie im Normalbetrieb, dazu die eigene Grenze (R30).
    pub fn max_einwohner(&self, speicher: f64) -> f64 {
        match self.einstellungen.max_einwohner {
            Some(m) => speicher.min(f64::from(m)),
            None => speicher,
        }
    }

    pub fn ist_beendet(&self) -> bool {
        self.beendet.load(Ordering::SeqCst)
    }

    pub fn status(&self) -> Status {
        guard(&self.stand).status
    }

    // ------------------------------------------------------------ Steuerung
    pub fn set_pause(&self, an: bool) {
        self.pause.store(an, Ordering::SeqCst);
        let mut st = guard(&self.stand);
        if matches!(st.status, Status::Laeuft | Status::Pausiert) {
            st.status = if an { Status::Pausiert } else { Status::Laeuft };
        }
    }

    pub fn pausiert(&self) -> bool {
        self.pause.load(Ordering::SeqCst)
    }

    /// „Abbrechen“: Endbericht bis zum erreichten Jahr.
    pub fn abbrechen(&self) {
        self.abbrechen.store(true, Ordering::SeqCst);
        self.wecken();
    }

    /// Server beendet: Zwischenstand schreiben und ohne Bericht aufhören.
    pub fn beenden(&self) {
        self.beenden.store(true, Ordering::SeqCst);
        self.wecken();
        let handle = guard(&self.thread).take();
        if let Some(h) = handle {
            let _ = h.join();
        }
    }

    fn wecken(&self) {
        if let Some(h) = guard(&self.thread).as_ref() {
            h.thread().unpark();
        }
    }

    /// Wartet, bis der Rechen-Thread fertig ist (Tests).
    pub fn warten(&self) {
        let handle = guard(&self.thread).take();
        if let Some(h) = handle {
            let _ = h.join();
        }
    }

    // ------------------------------------------------------------ Gründen
    /// Legt die Startstädte an (Orte 40–120 km auseinander).
    pub fn gruenden(&self, welt: &Welt) {
        let mut aufnahmen = Vec::new();
        let mut st = guard(&self.stand);
        let mut rng = Rng::new(st.rng);
        let e = st.einstellungen.clone();
        for i in 0..e.start_staedte as usize {
            let mut v = e.staedte[i].clone();
            if v.wirtschaft == ZUFAELLIG {
                v.wirtschaft = rng.pick(&SYSTEME).key().to_string();
            }
            let nr = st.naechste_stadt;
            let seed = stadt_seed(st.seed, nr);
            let mut sim = welt.make_sim(stadt_config(&welt.cfg, &v, seed));
            sim.init(None);
            let pos = start_ort(&mut rng, &st.staedte);
            let id = welt.add(sim).id;
            st.naechste_stadt = id + 1;
            let city = welt.stadt(Some(id)).expect("eben gegründet");
            let sim = lock(&city.sim);
            let rec = LaufStadt::neu(id, &sim, None, 1, pos);
            aufnahmen.push((id, Aufnahme::von(&sim, 0)));
            drop(sim);
            let text = format!(
                "{} gegründet ({}, {} Einwohner)",
                rec.name,
                System::parse(&rec.system).map_or("–", System::name),
                rec.einwohner
            );
            st.staedte.push(rec);
            st.ereignis("gruendung", Some(id), text);
        }
        st.rng = rng.state;
        drop(st);
        if let Err(e) = aufnahmen_anhaengen(&self.dir, &aufnahmen) {
            welt.log(&format!("[schnell] Kartenaufnahme nicht gespeichert: {e}"));
        }
    }

    // ------------------------------------------------------------ Rechnen
    /// Startet den Rechen-Thread.
    pub fn starten(self: &Arc<Self>, welt: Arc<Welt>) {
        let lauf = self.clone();
        let handle = std::thread::Builder::new()
            .name("schnelldurchlauf".into())
            .spawn(move || lauf.schleife(welt))
            .expect("Thread für den Schnelldurchlauf");
        *guard(&self.thread) = Some(handle);
    }

    fn cpu_us(&self) -> u64 {
        match self.cpu_quelle {
            CpuQuelle::Prozess => process_cpu_us(),
            CpuQuelle::Rechnen => self.rechen_us.load(Ordering::SeqCst),
        }
    }

    fn schleife(self: Arc<Self>, welt: Arc<Welt>) {
        niedrige_prioritaet();
        let start = Instant::now();
        let wall = || start.elapsed().as_micros() as u64;
        let kerne = welt.cfg.cpu_kerne;
        let mut regler = Regler::new(self.einstellungen.cpu_prozent, kerne, self.cpu_us(), wall());
        let mut letzte_ausgabe = 0_i64;
        loop {
            if self.beenden.load(Ordering::SeqCst) {
                if let Err(e) = self.zwischenstand(&welt, false) {
                    welt.log(&format!("[schnell] Zwischenstand nicht gespeichert: {e}"));
                }
                break;
            }
            if self.abbrechen.load(Ordering::SeqCst) {
                self.abschliessen(&welt, Status::Abgebrochen, "abgebrochen".into());
                break;
            }
            if self.pausiert() {
                std::thread::park_timeout(Duration::from_millis(SCHEIBE_MS));
                regler.reset(self.cpu_us(), wall());
                continue;
            }
            let t0 = Instant::now();
            let ende = self.tag_rechnen(&welt, regler.threads(welt.anzahl()));
            let dt = t0.elapsed().as_secs_f64();
            {
                let mut s = guard(&self.s_je_tag);
                *s = if *s == 0.0 { dt } else { *s + (dt - *s) * 0.02 };
            }
            guard(&self.stand).rechenzeit_s += dt;
            let now = chrono::Utc::now().timestamp_millis();
            if now - letzte_ausgabe >= AUSGABE_MS {
                letzte_ausgabe = now;
                self.ausgabe(&welt, now);
            }
            if let Tagesende::Ende(grund) = ende {
                self.abschliessen(&welt, Status::Fertig, grund);
                break;
            }
            // CPU-Grenze: in Scheiben schlafen
            let mut pause = regler.pause_us(self.cpu_us(), wall());
            *guard(&self.anteil) = regler.anteil;
            while pause > 0
                && !self.abbrechen.load(Ordering::SeqCst)
                && !self.beenden.load(Ordering::SeqCst)
            {
                let s = pause.min(SCHEIBE_MS * 1000);
                std::thread::park_timeout(Duration::from_micros(s));
                pause = regler.pause_us(self.cpu_us(), wall());
            }
        }
        self.ausgabe(&welt, chrono::Utc::now().timestamp_millis());
        self.beendet.store(true, Ordering::SeqCst);
    }

    /// Ein Tag im Gleichschritt: jede Stadt in der Welt rechnet einen Tag (`threads`
    /// gleichzeitig), danach der Weltschritt.
    pub fn tag_rechnen(&self, welt: &Welt, threads: usize) -> Tagesende {
        let staedte = welt.staedte();
        let next = AtomicUsize::new(0);
        let max_ew = |sim: &Simulation| sim.cfg.max_einwohner;
        std::thread::scope(|scope| {
            for _ in 0..threads.clamp(1, staedte.len().max(1)) {
                scope.spawn(|| {
                    niedrige_prioritaet();
                    loop {
                        let i = next.fetch_add(1, Ordering::SeqCst);
                        let Some(stadt) = staedte.get(i) else {
                            break;
                        };
                        let t0 = thread_cpu_us();
                        let mut sim = lock(&stadt.sim);
                        sim.perf.limit_einwohner = max_ew(&sim);
                        sim.perf.gedrosselt = false;
                        let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            sim.step_day();
                        }));
                        if ok.is_err() {
                            (sim.log)("[schnell] Fehler im Tagesschritt");
                        }
                        let events = std::mem::take(&mut sim.outbox);
                        drop(sim);
                        if stadt.hub.clients() > 0 || stadt.hub_v1.clients() > 0 {
                            guard(&self.puffer)
                                .entry(stadt.id)
                                .or_default()
                                .extend(events);
                        }
                        self.rechen_us
                            .fetch_add(thread_cpu_us().saturating_sub(t0), Ordering::SeqCst);
                    }
                });
            }
        });
        self.weltschritt(welt)
    }

    /// Nach jedem Tag: Aussterben, Folgestädte, Jahreswerte, Zwischenstand, Ende.
    fn weltschritt(&self, welt: &Welt) -> Tagesende {
        let mut st = guard(&self.stand);
        st.tag += 1;
        let jahr = st.jahr();
        let jahresende = st.tag.is_multiple_of(st.tage_je_jahr.max(1));
        let mut aufnahmen = Vec::new();
        // ausgestorbene Städte geben ihren Platz frei; sie bleiben in der Welt, bis
        // ihre Reisenden in einer Folgestadt angekommen oder gestorben sind
        for stadt in welt.staedte() {
            let sim = lock(&stadt.sim);
            if !sim.residents.is_empty() {
                continue;
            }
            let reisende = sim.life.reisende.len();
            let report = sim.final_report();
            let werte = jahreswerte(&sim, jahr);
            drop(sim);
            let mut text = None;
            if let Some(rec) = st.stadt_mut(stadt.id) {
                if rec.ende.is_none() {
                    rec.ende = Some(StadtEnde {
                        jahr,
                        grund: "ausgestorben".into(),
                    });
                    rec.einwohner = 0;
                    rec.endauswertung = Some(report);
                    rec.jahre.push(werte);
                    text = Some(format!("{} ist ausgestorben", rec.name));
                }
            }
            if let Some(t) = text {
                st.ereignis("ausgestorben", Some(stadt.id), t);
            }
            if reisende == 0 {
                welt.entfernen(stadt.id);
            }
        }
        // Folgestadt, sobald genug Reisende warten und ein Platz frei ist
        if let Some(f) = welt.folgestadt().filter(|f| f.bereit) {
            let top = f.herkunft.iter().max_by_key(|h| h.reisende);
            let herkunft = top.map(|h| h.id);
            // eindeutig über alle Städte des Laufs, auch die ausgestorbenen
            let vergeben: Vec<&str> = st.staedte.iter().map(|s| s.name.as_str()).collect();
            let name = top.map(|h| folge_name(&h.name, &vergeben));
            let wahl = FolgeWahl {
                name,
                ..FolgeWahl::default()
            };
            match welt.folgestadt_gruenden(wahl) {
                Ok(id) => {
                    let mut rng = Rng::new(st.rng);
                    let origin = herkunft
                        .and_then(|h| st.staedte.iter().find(|s| s.nr == h))
                        .map(|s| (s.x_km, s.y_km))
                        .unwrap_or((0.0, 0.0));
                    let pos = folge_ort(&mut rng, origin);
                    st.rng = rng.state;
                    st.naechste_stadt = st.naechste_stadt.max(id + 1);
                    if let Some(city) = welt.stadt(Some(id)) {
                        let sim = lock(&city.sim);
                        let rec = LaufStadt::neu(id, &sim, herkunft, jahr, pos);
                        aufnahmen.push((id, Aufnahme::von(&sim, st.jahre_fertig())));
                        drop(sim);
                        let von = herkunft
                            .and_then(|h| st.staedte.iter().find(|s| s.nr == h))
                            .map(|s| s.name.clone())
                            .unwrap_or_else(|| "–".into());
                        let text = format!(
                            "Folgestadt {} gegründet von {} Reisenden aus {von}",
                            rec.name, rec.einwohner
                        );
                        if let Some(h) = herkunft.and_then(|h| st.stadt_mut(h)) {
                            h.folgestaedte.push(id);
                        }
                        st.staedte.push(rec);
                        st.ereignis("folgestadt", Some(id), text);
                    }
                }
                Err(e) => welt.log(&format!("[schnell] Folgestadt nicht gegründet: {e}")),
            }
        }
        // Jahreswerte und Systemwechsel
        if jahresende {
            let werte_jahr = st.jahre_fertig();
            for stadt in welt.staedte() {
                let sim = lock(&stadt.sim);
                if sim.residents.is_empty() {
                    continue;
                }
                let w = jahreswerte(&sim, werte_jahr);
                if werte_jahr.is_multiple_of(AUFNAHME_JAHRE) {
                    aufnahmen.push((stadt.id, Aufnahme::von(&sim, werte_jahr)));
                }
                let system = sim.economy.system.key().to_string();
                let stufen = sim.research.erforscht.len() as u32;
                let generationen = sim.life.generationen;
                let katastrophen: BTreeMap<String, u32> = sim
                    .disasters
                    .ausbrueche
                    .iter()
                    .map(|(art, n)| (art_key(art), *n))
                    .collect();
                let (taten, aufgeklaert) = (sim.crime.gesamt.bekannt, sim.crime.gesamt.aufgeklaert);
                drop(sim);
                let mut wechsel = None;
                if let Some(rec) = st.stadt_mut(stadt.id) {
                    if w.einwohner > rec.hoechst_einwohner {
                        rec.hoechst_einwohner = w.einwohner;
                        rec.hoechst_jahr = werte_jahr;
                    }
                    rec.einwohner = w.einwohner;
                    if stufen > rec.forschung_stufen {
                        rec.forschung_jahr = Some(werte_jahr);
                    }
                    rec.forschung_stufen = stufen;
                    rec.generationen = generationen;
                    rec.katastrophen = katastrophen;
                    rec.taten = taten;
                    rec.aufgeklaert = aufgeklaert;
                    if system != rec.system {
                        let name = |k: &str| System::parse(k).map_or("–", System::name);
                        wechsel = Some(format!(
                            "{}: {} statt {}",
                            rec.name,
                            name(&system),
                            name(&rec.system)
                        ));
                        rec.wechsel.push(Wechsel {
                            jahr: werte_jahr,
                            von: rec.system.clone(),
                            nach: system.clone(),
                        });
                        rec.system = system;
                    }
                    rec.jahre.push(w);
                }
                if let Some(t) = wechsel {
                    st.ereignis("systemwechsel", Some(stadt.id), t);
                }
            }
        }
        let tag = st.tag;
        let ziel = st.ziel_tage();
        drop(st);
        if let Err(e) = aufnahmen_anhaengen(&self.dir, &aufnahmen) {
            welt.log(&format!("[schnell] Kartenaufnahme nicht gespeichert: {e}"));
        }
        if tag >= ziel {
            return Tagesende::Ende(format!("Zieljahr {} erreicht", ziel / self.tage_je_jahr()));
        }
        if welt.anzahl() == 0 {
            return Tagesende::Ende("Keine Stadt lebt mehr und niemand reist".into());
        }
        if self.zwischenstand_tage > 0 && tag.is_multiple_of(self.zwischenstand_tage) {
            if let Err(e) = self.zwischenstand(welt, true) {
                welt.log(&format!("[schnell] Zwischenstand nicht gespeichert: {e}"));
            }
        }
        Tagesende::Weiter
    }

    fn tage_je_jahr(&self) -> u64 {
        guard(&self.stand).tage_je_jahr.max(1)
    }

    /// Schreibt den Zwischenstand. Mit `weiter` rechnen die Städte danach mit genau
    /// dem geschriebenen Stand weiter (wie nach einem Neustart).
    pub fn zwischenstand(&self, welt: &Welt, weiter: bool) -> Result<(), String> {
        let z = Zwischenstand {
            lauf: self.stand(),
            naechste_stadt: welt.naechste_id(),
            staedte: welt
                .staedte()
                .iter()
                .map(|s| {
                    let sim = lock(&s.sim);
                    SavedCity {
                        id: s.id,
                        name: sim.cfg.stadt_name.clone(),
                        stand: sim.serialize(),
                    }
                })
                .collect(),
        };
        let json = serde_json::to_vec(&z).map_err(|e| e.to_string())?;
        let mut enc = GzEncoder::new(Vec::with_capacity(json.len() / 6), Compression::new(6));
        enc.write_all(&json).map_err(|e| e.to_string())?;
        let data = enc.finish().map_err(|e| e.to_string())?;
        schreiben(&self.dir.join(ZWISCHENSTAND_DATEI), &data).map_err(|e| e.to_string())?;
        welt.log(&format!(
            "[schnell] Zwischenstand Jahr {} ({} KB)",
            z.lauf.jahre_fertig(),
            data.len() / 1024
        ));
        if weiter {
            let z: Zwischenstand = serde_json::from_slice(&json).map_err(|e| e.to_string())?;
            self.einsetzen(welt, z);
        }
        Ok(())
    }

    /// Ersetzt Stand und Städte durch einen Zwischenstand (ohne die Ansichten zu trennen).
    pub fn einsetzen(&self, welt: &Welt, z: Zwischenstand) {
        for city in z.staedte {
            let Some(rec) = z.lauf.staedte.iter().find(|s| s.nr == city.id) else {
                continue;
            };
            let mut sim = welt.make_sim(stadt_config(&welt.cfg, &rec.vorlage, rec.seed));
            sim.init(Some(city.stand));
            if let Some(stadt) = welt.stadt(Some(city.id)) {
                *lock(&stadt.sim) = sim;
            }
        }
        *guard(&self.stand) = z.lauf;
        welt.apply_limits();
    }

    /// Kennzahlen und Gebäude an offene Ansichten (alle 2 s).
    fn ausgabe(&self, welt: &Welt, now: i64) {
        let anteil = *guard(&self.anteil);
        let s_je_tag = *guard(&self.s_je_tag);
        for stadt in welt.staedte() {
            let v1 = stadt.hub_v1.clients() > 0;
            if stadt.hub.clients() == 0 && !v1 {
                guard(&self.puffer).remove(&stadt.id);
                continue;
            }
            let events = guard(&self.puffer).remove(&stadt.id).unwrap_or_default();
            let mut sim = lock(&stadt.sim);
            sim.perf.cpu = anteil;
            sim.perf.rate_ist = if s_je_tag > 0.0 {
                DAY / (s_je_tag * 1000.0)
            } else {
                0.0
            };
            let out = schnell_frames(&mut sim, events, now, v1);
            for f in out.frames {
                stadt.hub.send(f);
            }
            for f in out.v1 {
                stadt.hub_v1.send(f);
            }
        }
    }

    // ------------------------------------------------------------ Ende
    fn abschliessen(&self, welt: &Welt, status: Status, grund: String) {
        let mut aufnahmen = Vec::new();
        {
            let mut st = guard(&self.stand);
            let jahr = st.jahr();
            let fertig = st.jahre_fertig();
            for stadt in welt.staedte() {
                let sim = lock(&stadt.sim);
                let report = sim.final_report();
                let ew = sim.residents.len() as u32;
                // letzte Aufnahme, falls das Ende nicht auf ein Zehnerjahr fällt
                if ew > 0 && !fertig.is_multiple_of(AUFNAHME_JAHRE) {
                    aufnahmen.push((stadt.id, Aufnahme::von(&sim, fertig)));
                }
                drop(sim);
                if let Some(rec) = st.stadt_mut(stadt.id) {
                    if rec.ende.is_none() {
                        rec.einwohner = ew;
                        rec.endauswertung = Some(report);
                        rec.ende = Some(StadtEnde {
                            jahr,
                            grund: "lebt".into(),
                        });
                    }
                }
            }
            st.status = status;
            st.grund = Some(grund.clone());
            let text = format!("Ende des Laufs: {grund}");
            st.ereignis("ende", None, text);
        }
        if let Err(e) = aufnahmen_anhaengen(&self.dir, &aufnahmen) {
            welt.log(&format!("[schnell] Kartenaufnahme nicht gespeichert: {e}"));
        }
        if let Err(e) = self.bericht_schreiben() {
            welt.log(&format!("[schnell] Endbericht nicht geschrieben: {e}"));
        }
        welt.log(&format!(
            "[schnell] {} nach {} Jahren – Bericht in {}",
            grund,
            self.stand().jahre_fertig(),
            self.dir.display()
        ));
    }

    /// Endbericht (oder Zwischenbericht) als JSON.
    pub fn bericht(&self) -> Value {
        bericht(&self.stand())
    }

    fn bericht_schreiben(&self) -> std::io::Result<()> {
        let st = self.stand();
        let json = serde_json::to_vec_pretty(&bericht(&st)).map_err(std::io::Error::other)?;
        schreiben(&self.dir.join("staedte.csv"), staedte_csv(&st).as_bytes())?;
        schreiben(&self.dir.join("jahre.csv"), jahre_csv(&st).as_bytes())?;
        schreiben(&self.dir.join(BERICHT_DATEI), &json)
    }

    /// Kurzfassung für Einrichtungsseite und Übersicht.
    pub fn uebersicht(&self, welt: &Welt) -> Value {
        // erst die Städte, dann der Stand (nie beide zugleich gesperrt)
        let reisende: usize = welt
            .staedte()
            .iter()
            .map(|s| lock(&s.sim).life.reisende.len())
            .sum();
        let s_je_tag = *guard(&self.s_je_tag);
        let anteil = *guard(&self.anteil);
        let st = guard(&self.stand);
        let zaehlen = |grund: &str| {
            st.staedte
                .iter()
                .filter(|s| s.ende.as_ref().is_some_and(|e| e.grund == grund))
                .count()
        };
        let laufend = st.staedte.iter().filter(|s| s.ende.is_none()).count();
        let (ausgestorben, erobert) = (zaehlen("ausgestorben"), zaehlen("erobert"));
        let rest = st.ziel_tage().saturating_sub(st.tag) as f64 * s_je_tag;
        json!({
            "status": st.status.key(),
            "grund": st.grund,
            "jahr": st.jahr().min(st.einstellungen.jahre),
            "jahreFertig": st.jahre_fertig(),
            "zielJahre": st.einstellungen.jahre,
            "tag": st.tag,
            "tageJeJahr": st.tage_je_jahr,
            "restSekunden": matches!(st.status, Status::Laeuft | Status::Pausiert).then_some(rest.round()),
            "rechenzeitSekunden": st.rechenzeit_s.round(),
            "cpuProzent": r1(anteil),
            "cpuGrenze": st.einstellungen.cpu_prozent,
            "seed": st.seed,
            "staedte": {
                "laufend": laufend,
                "ausgestorben": ausgestorben,
                "erobert": erobert,
                "gesamt": st.staedte.len(),
            },
            "reisende": reisende,
            "handelKrieg": st.einstellungen.handel_krieg,
            "ordner": format!("{}/lauf-{}", ERGEBNIS_ORDNER, st.datum),
        })
    }
}

/// Kennzahlen einer Stadt jetzt.
fn jahreswerte(sim: &Simulation, jahr: u32) -> JahrWerte {
    let n = sim.residents.len();
    let k = &sim.economy.kennzahlen;
    let glueck = if n == 0 {
        0.0
    } else {
        sim.residents.values().map(|r| r.glueck).sum::<f64>() / n as f64
    };
    JahrWerte {
        jahr,
        einwohner: n as u32,
        zufriedenheit: r1(glueck),
        bip_kopf: if n == 0 { 0.0 } else { r2(k.bip / n as f64) },
        gini: r2(k.gini),
        arbeitslosenquote: r1(k.arbeitslosenquote),
        luft: r1(sim.air_quality().index),
    }
}

fn art_key<T: Serialize>(art: &T) -> String {
    serde_json::to_value(art)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| "?".into())
}

/// Ort einer Startstadt: 40–120 km von einer anderen, nie näher als 40 km an einer.
fn start_ort(rng: &mut Rng, staedte: &[LaufStadt]) -> (f64, f64) {
    if staedte.is_empty() {
        return (0.0, 0.0);
    }
    let mut best = (0.0, 0.0);
    for _ in 0..50 {
        let base = rng.pick(staedte);
        let a = rng.range(0.0, std::f64::consts::TAU);
        let d = rng.range(START_ABSTAND_KM.0, START_ABSTAND_KM.1);
        let p = (base.x_km + a.cos() * d, base.y_km + a.sin() * d);
        best = p;
        if staedte
            .iter()
            .all(|s| (s.x_km - p.0).hypot(s.y_km - p.1) >= START_ABSTAND_KM.0)
        {
            break;
        }
    }
    best
}

/// Ort einer Folgestadt: 20–60 km von der Herkunft.
fn folge_ort(rng: &mut Rng, origin: (f64, f64)) -> (f64, f64) {
    let a = rng.range(0.0, std::f64::consts::TAU);
    let d = rng.range(FOLGE_ABSTAND_KM.0, FOLGE_ABSTAND_KM.1);
    (origin.0 + a.cos() * d, origin.1 + a.sin() * d)
}

/// Endbericht: je Stadt, Zeitleiste und Rangliste (Rückfrage R15).
pub fn bericht(st: &LaufStand) -> Value {
    let jahr = st.jahre_fertig();
    let staedte: Vec<Value> = st
        .staedte
        .iter()
        .map(|s| {
            let herkunft = s
                .herkunft
                .and_then(|h| st.staedte.iter().find(|x| x.nr == h))
                .map(|h| h.name.clone());
            let mut v = serde_json::to_value(s).unwrap_or(Value::Null);
            if let Some(o) = v.as_object_mut() {
                o.insert(
                    "herkunftName".into(),
                    json!(herkunft
                        .map_or("Startstadt".to_string(), |h| format!("Folgestadt von {h}"))),
                );
                o.insert("lebensdauer".into(), json!(s.lebensdauer(jahr)));
                o.insert(
                    "mittel".into(),
                    json!({
                        "bipKopf": s.mittel(|w| w.bip_kopf),
                        "gini": s.mittel(|w| w.gini),
                        "arbeitslosenquote": s.mittel(|w| w.arbeitslosenquote),
                        "zufriedenheit": s.mittel(|w| w.zufriedenheit),
                        "luft": s.mittel(|w| w.luft),
                    }),
                );
            }
            v
        })
        .collect();
    let rang = |f: &dyn Fn(&LaufStadt) -> f64| {
        let mut v: Vec<&LaufStadt> = st.staedte.iter().collect();
        v.sort_by(|a, b| f(b).total_cmp(&f(a)).then(a.nr.cmp(&b.nr)));
        v.iter()
            .map(|s| json!({ "nr": s.nr, "name": s.name, "wert": r1(f(s)) }))
            .collect::<Vec<_>>()
    };
    json!({
        "lauf": {
            "datum": st.datum,
            "seed": st.seed,
            "status": st.status.key(),
            "grund": st.grund,
            "zielJahre": st.einstellungen.jahre,
            "jahre": jahr,
            "rechenzeitSekunden": st.rechenzeit_s.round(),
            "einstellungen": st.einstellungen,
        },
        "staedte": staedte,
        "zeitleiste": st.zeitleiste,
        "rangliste": {
            "einwohner": rang(&|s| f64::from(s.hoechst_einwohner)),
            "zufriedenheit": rang(&|s| s.mittel(|w| w.zufriedenheit)),
            "lebensdauer": rang(&|s| f64::from(s.lebensdauer(jahr))),
        },
    })
}

fn csv_text(s: &str) -> String {
    if s.contains([';', '"', '\n']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// Eine Zeile je Stadt (Trennzeichen Semikolon).
pub fn staedte_csv(st: &LaufStand) -> String {
    let jahr = st.jahre_fertig();
    let mut out = String::from(
        "nr;name;herkunft;gruendung;ende;grund;wirtschaft_start;wirtschaft_ende;wechsel;hoechst_einwohner;hoechst_jahr;einwohner_ende;generationen;forschung_stufen;forschung_jahr;bip_kopf;gini;arbeitslosenquote;zufriedenheit;luft;katastrophen;taten;aufgeklaert;folgestaedte\n",
    );
    for s in &st.staedte {
        let start = s
            .wechsel
            .first()
            .map_or(s.system.as_str(), |w| w.von.as_str());
        let katastrophen: u32 = s.katastrophen.values().sum();
        let folge: Vec<String> = s.folgestaedte.iter().map(u32::to_string).collect();
        out.push_str(&format!(
            "{};{};{};{};{};{};{};{};{};{};{};{};{};{};{};{};{};{};{};{};{};{};{};{}\n",
            s.nr,
            csv_text(&s.name),
            s.herkunft.map_or(String::new(), |h| h.to_string()),
            s.gruendung_jahr,
            s.ende.as_ref().map_or(jahr, |e| e.jahr),
            s.ende.as_ref().map_or("lebt", |e| e.grund.as_str()),
            start,
            s.system,
            s.wechsel.len(),
            s.hoechst_einwohner,
            s.hoechst_jahr,
            s.einwohner,
            s.generationen,
            s.forschung_stufen,
            s.forschung_jahr.map_or(String::new(), |j| j.to_string()),
            s.mittel(|w| w.bip_kopf),
            s.mittel(|w| w.gini),
            s.mittel(|w| w.arbeitslosenquote),
            s.mittel(|w| w.zufriedenheit),
            s.mittel(|w| w.luft),
            katastrophen,
            s.taten,
            s.aufgeklaert,
            folge.join(" "),
        ));
    }
    out
}

/// Eine Zeile je Stadt und Jahr.
pub fn jahre_csv(st: &LaufStand) -> String {
    let mut out =
        String::from("nr;name;jahr;einwohner;zufriedenheit;bip_kopf;gini;arbeitslosenquote;luft\n");
    for s in &st.staedte {
        for w in &s.jahre {
            out.push_str(&format!(
                "{};{};{};{};{};{};{};{};{}\n",
                s.nr,
                csv_text(&s.name),
                w.jahr,
                w.einwohner,
                w.zufriedenheit,
                w.bip_kopf,
                w.gini,
                w.arbeitslosenquote,
                w.luft
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    mod begrenzen {
        use super::*;

        #[test]
        fn defaults_follow_the_specification() {
            let mut e = SchnellEinstellungen::default();
            e.begrenzen(1_000);
            assert_eq!(e.jahre, 1_000);
            assert_eq!(e.start_staedte, 4);
            assert_eq!(e.cpu_prozent, 50.0);
            assert!(e.handel_krieg);
            assert_eq!(e.seed, None);
            assert_eq!(e.staedte.len(), 8);
            let systeme: Vec<&str> = e.staedte.iter().map(|v| v.wirtschaft.as_str()).collect();
            assert_eq!(
                &systeme[..5],
                &[
                    "kapitalismus",
                    "planwirtschaft",
                    "kommunismus",
                    "grundeinkommen",
                    "anarchie"
                ]
            );
            let v = &e.staedte[0];
            assert_eq!((v.einwohner, v.bloecke, v.steuer), (500, 10, 10));
            assert_eq!(v.forschungswahl, "buergermeister");
        }

        #[test]
        fn values_are_brought_into_their_ranges() {
            let mut e = SchnellEinstellungen {
                jahre: 12_345,
                start_staedte: 12,
                cpu_prozent: 99.0,
                staedte: vec![SchnellVorlage {
                    name: "  ".into(),
                    wirtschaft: "zufaellig".into(),
                    einwohner: 5,
                    bloecke: 30,
                    steuer: 33,
                    forschungswahl: "hand".into(),
                }],
                ..SchnellEinstellungen::default()
            };
            e.begrenzen(300);
            assert_eq!(e.jahre, 10_000);
            assert_eq!(e.start_staedte, 8);
            assert_eq!(e.cpu_prozent, 90.0);
            assert_eq!(e.staedte.len(), 8);
            let v = &e.staedte[0];
            assert_eq!(v.name, "Lindenhain");
            assert_eq!(
                v.wirtschaft, "zufaellig",
                "zufällig bleibt bis zur Gründung"
            );
            assert_eq!((v.einwohner, v.bloecke, v.steuer), (50, 16, 35));
            assert_eq!(v.forschungswahl, "buergermeister", "keine Wahl von Hand");
        }

        #[test]
        fn years_snap_to_steps_of_one_hundred() {
            let mut e = SchnellEinstellungen {
                jahre: 1_249,
                ..SchnellEinstellungen::default()
            };
            e.begrenzen(1_000);
            assert_eq!(e.jahre, 1_200);
            e.jahre = 100;
            e.begrenzen(1_000);
            assert_eq!(e.jahre, 500);
        }
    }

    mod schaetzung_s {
        use super::*;

        #[test]
        fn more_cores_shorten_the_run_up_to_one_per_city() {
            let e = SchnellEinstellungen::default();
            let a = e.schaetzung_s(2, 1_000.0, 4);
            let b = e.schaetzung_s(8, 1_000.0, 4);
            let c = e.schaetzung_s(32, 1_000.0, 4);
            assert!((a / b - 4.0).abs() < 1e-9, "1 statt 4 Kerne");
            assert!(
                (b - c).abs() < 1e-9,
                "mehr als ein Kern je Stadt hilft nicht"
            );
        }

        #[test]
        fn grows_with_years_and_residents() {
            let mut e = SchnellEinstellungen::default();
            let a = e.schaetzung_s(8, 1_000.0, 4);
            e.jahre = 2_000;
            assert!((e.schaetzung_s(8, 1_000.0, 4) / a - 2.0).abs() < 1e-9);
            assert!((e.schaetzung_s(8, 2_000.0, 4) / a - 4.0).abs() < 1e-9);
        }
    }

    mod regler {
        use super::*;

        #[test]
        fn sleeps_until_the_budget_is_kept() {
            // 25 % von 4 Kernen = 1 Kern
            let mut r = Regler::new(25.0, 4, 0, 0);
            assert!((r.budget - 1.0).abs() < 1e-9);
            // 0,3 s Wandzeit, aber 0,6 s CPU (zwei Threads): 0,3 s schlafen
            assert_eq!(r.pause_us(600_000, 300_000), 300_000);
            assert_eq!(r.pause_us(600_000, 600_000), 0);
        }

        #[test]
        fn a_new_window_starts_after_one_second() {
            let mut r = Regler::new(50.0, 2, 0, 0);
            assert_eq!(r.pause_us(500_000, 1_000_000), 0);
            assert!((r.anteil - 25.0).abs() < 1e-9, "0,5 s von 2 Kernen in 1 s");
            // das neue Fenster vergisst die alte Zeit
            assert_eq!(r.pause_us(1_000_000, 1_100_000), 400_000);
        }

        #[test]
        fn threads_follow_the_budget_and_the_cities() {
            let r = Regler::new(50.0, 8, 0, 0);
            assert_eq!(r.threads(8), 4);
            assert_eq!(r.threads(2), 2);
            assert_eq!(Regler::new(10.0, 4, 0, 0).threads(8), 1);
        }
    }

    pub(super) fn stadt() -> LaufStadt {
        LaufStadt {
            nr: 1,
            name: "A;B".into(),
            vorlage: SchnellVorlage::vorgabe(0),
            seed: 1,
            herkunft: None,
            gruendung_jahr: 1,
            ende: None,
            x_km: 0.0,
            y_km: 0.0,
            system: "anarchie".into(),
            wechsel: vec![Wechsel {
                jahr: 3,
                von: "kapitalismus".into(),
                nach: "anarchie".into(),
            }],
            hoechst_einwohner: 600,
            hoechst_jahr: 2,
            einwohner: 550,
            generationen: 2,
            forschung_stufen: 4,
            forschung_jahr: Some(2),
            jahre: vec![
                JahrWerte {
                    jahr: 1,
                    einwohner: 500,
                    zufriedenheit: 60.0,
                    ..JahrWerte::default()
                },
                JahrWerte {
                    jahr: 2,
                    einwohner: 600,
                    zufriedenheit: 70.0,
                    ..JahrWerte::default()
                },
            ],
            katastrophen: BTreeMap::from([("pandemie".to_string(), 2)]),
            taten: 5,
            aufgeklaert: 3,
            folgestaedte: vec![2, 3],
            endauswertung: None,
        }
    }

    mod csv {
        use super::*;

        fn stand() -> LaufStand {
            let rec = stadt();
            LaufStand {
                version: LAUF_VERSION,
                datum: "x".into(),
                einstellungen: SchnellEinstellungen::default(),
                seed: 1,
                rng: 1,
                tag: 240,
                tage_je_jahr: 80,
                status: Status::Fertig,
                grund: None,
                staedte: vec![rec],
                zeitleiste: Vec::new(),
                rechenzeit_s: 0.0,
                naechste_stadt: 2,
            }
        }

        #[test]
        fn one_line_per_city_with_quoted_names_and_means() {
            let text = staedte_csv(&stand());
            let lines: Vec<&str> = text.lines().collect();
            assert_eq!(lines.len(), 2);
            let cols: Vec<&str> = lines[1].split(';').collect();
            assert_eq!(cols[0], "1");
            assert!(lines[1].contains("\"A;B\""));
            assert!(lines[1].contains(";kapitalismus;anarchie;1;600;2;550;"));
            assert!(lines[1].contains(";65;"), "mittlere Zufriedenheit");
            assert!(lines[1].ends_with(";2;5;3;2 3"));
        }

        #[test]
        fn one_line_per_city_and_year() {
            let text = jahre_csv(&stand());
            assert_eq!(text.lines().count(), 3);
            assert!(text
                .lines()
                .nth(2)
                .unwrap()
                .starts_with("1;\"A;B\";2;600;70;"));
        }

        #[test]
        fn report_ranks_cities_and_names_the_origin() {
            let mut st = stand();
            let mut b = st.staedte[0].clone();
            b.nr = 2;
            b.name = "Neu".into();
            b.herkunft = Some(1);
            b.hoechst_einwohner = 900;
            st.staedte.push(b);
            let r = bericht(&st);
            assert_eq!(r["rangliste"]["einwohner"][0]["nr"], 2);
            assert_eq!(r["staedte"][0]["herkunftName"], "Startstadt");
            assert_eq!(r["staedte"][1]["herkunftName"], "Folgestadt von A;B");
            assert_eq!(r["staedte"][0]["mittel"]["zufriedenheit"], 65.0);
            assert_eq!(r["lauf"]["jahre"], 3);
        }
    }

    mod orte {
        use super::*;

        #[test]
        fn start_cities_keep_their_distance() {
            let mut rng = Rng::new(5);
            let mut staedte: Vec<LaufStadt> = Vec::new();
            for i in 0..6 {
                let p = start_ort(&mut rng, &staedte);
                let mut s = stadt();
                s.nr = i;
                s.x_km = p.0;
                s.y_km = p.1;
                staedte.push(s);
            }
            for a in &staedte {
                for b in staedte.iter().filter(|b| b.nr != a.nr) {
                    assert!((a.x_km - b.x_km).hypot(a.y_km - b.y_km) >= 39.9);
                }
            }
        }

        #[test]
        fn follow_up_cities_are_close_to_their_origin() {
            let mut rng = Rng::new(9);
            for _ in 0..20 {
                let p = folge_ort(&mut rng, (100.0, 50.0));
                let d = (p.0 - 100.0).hypot(p.1 - 50.0);
                assert!((20.0..=60.0).contains(&d));
            }
        }
    }

    // ---------------------------------------------------------- mit einer Welt
    mod lauf {
        use super::*;
        use crate::server::settings::{Einstellungen, RamBereich};
        use crate::sim::testutil::{cfg, quiet_sim};

        fn welt(name: &str, kerne: usize) -> Arc<Welt> {
            let mut c = cfg(7);
            c.start_einwohner = 8;
            c.cpu_kerne = kerne;
            let d =
                std::env::temp_dir().join(format!("citysim-schnell-{name}-{}", std::process::id()));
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

        fn klein(n: u32) -> SchnellEinstellungen {
            let mut e = SchnellEinstellungen {
                start_staedte: n,
                seed: Some(3),
                ..SchnellEinstellungen::default()
            };
            for v in &mut e.staedte {
                v.einwohner = 50;
                v.bloecke = 6;
            }
            e
        }

        /// Lauf wie `Welt::schnell_starten`, aber ohne Rechen-Thread.
        fn lauf(w: &Arc<Welt>, e: SchnellEinstellungen) -> Arc<Lauf> {
            let l = Lauf::neu(w, e, 0);
            *guard(w.schnell_slot()) = Some(l.clone());
            l.gruenden(w);
            w.apply_limits();
            l
        }

        fn staende(w: &Welt) -> Vec<String> {
            w.staedte()
                .iter()
                .map(|s| serde_json::to_string(&lock(&s.sim).serialize()).unwrap())
                .collect()
        }

        #[test]
        fn start_cities_get_names_systems_and_places() {
            let w = welt("gruenden", 4);
            let l = lauf(&w, klein(3));
            assert_eq!(w.anzahl(), 3);
            let st = l.stand();
            let namen: Vec<&str> = st.staedte.iter().map(|s| s.name.as_str()).collect();
            assert_eq!(namen, ["Lindenhain", "Sonnwiese", "Ahornbrück"]);
            let systeme: Vec<&str> = st.staedte.iter().map(|s| s.system.as_str()).collect();
            assert_eq!(systeme, ["kapitalismus", "planwirtschaft", "kommunismus"]);
            assert!(st
                .staedte
                .iter()
                .all(|s| s.herkunft.is_none() && s.gruendung_jahr == 1));
            assert_eq!(st.zeitleiste.len(), 3);
            let (a, b) = (&st.staedte[0], &st.staedte[1]);
            assert!((a.x_km - b.x_km).hypot(a.y_km - b.y_km) >= 39.9);
            // Seeds wie bei mehreren Städten im Normalbetrieb
            assert_eq!(st.staedte[1].seed, stadt_seed(3, 2));
            assert!(w.staedte().iter().all(|s| lock(&s.sim).cfg.auswandern));
        }

        #[test]
        fn a_day_moves_every_city_forward_with_fixed_light() {
            let w = welt("tag", 4);
            let l = lauf(&w, klein(2));
            assert_eq!(l.tag_rechnen(&w, 2), Tagesende::Weiter);
            assert_eq!(l.stand().tag, 1);
            for s in w.staedte() {
                let sim = lock(&s.sim);
                assert_eq!(sim.day_index(), 1, "genau ein Tag");
                let z = sim.compute_stats().zeit;
                assert_eq!(z.tageszeit, Some(9.0));
                assert!(z.schnelldurchlauf);
                let uhr = crate::server::api_v1::uhr(&sim, 0);
                assert_eq!(uhr["nacht"], false);
                assert_eq!(uhr["uhr"], "09:00");
            }
        }

        #[test]
        fn the_run_ends_at_the_target_year() {
            let w = welt("ziel", 4);
            let l = lauf(&w, klein(1));
            let ziel = l.stand().ziel_tage();
            assert_eq!(ziel, 1_000 * 80);
            guard(&l.stand).tag = ziel - 2;
            assert_eq!(l.tag_rechnen(&w, 1), Tagesende::Weiter);
            assert!(matches!(l.tag_rechnen(&w, 1), Tagesende::Ende(g) if g.contains("1000")));
            l.abschliessen(&w, Status::Fertig, "Zieljahr".into());
            assert!(l.dir.join(BERICHT_DATEI).exists());
            assert!(l.dir.join("staedte.csv").exists());
            assert!(l.dir.join("jahre.csv").exists());
            let st = l.stand();
            assert_eq!(st.status, Status::Fertig);
            assert_eq!(st.staedte[0].ende.as_ref().unwrap().grund, "lebt");
            assert!(st.staedte[0].endauswertung.is_some());
            assert_eq!(
                offener_lauf(&w.data_dir),
                None,
                "mit Bericht kein offener Lauf"
            );
        }

        #[test]
        fn snapshots_are_taken_at_founding_and_every_ten_years() {
            let w = welt("aufnahmen", 4);
            let l = lauf(&w, klein(1));
            assert_eq!(aufnahme_jahre(&l.dir, 1), [0]);
            for jahr in [5u64, 10, 20, 30] {
                guard(&l.stand).tag = jahr * 80 - 1;
                l.tag_rechnen(&w, 1);
            }
            assert_eq!(
                aufnahme_jahre(&l.dir, 1),
                [0, 10, 20, 30],
                "Jahr 5 ohne Aufnahme"
            );
            let (liste, weiter) = aufnahmen_lesen(&l.dir, 1, 0, 100);
            assert_eq!(weiter, None);
            let a = &liste[3];
            assert_eq!(a.jahr, 30);
            assert_eq!(a.raster.len(), a.groesse);
            assert!(a.raster.iter().all(|r| r.chars().count() == a.groesse));
            assert!(a.raster.concat().contains('W'), "Wohnhäuser auf der Karte");
            assert!(a.einwohner > 0);
        }

        #[test]
        fn the_end_of_a_run_adds_a_last_snapshot() {
            let w = welt("aufnahme-ende", 4);
            let l = lauf(&w, klein(2));
            guard(&l.stand).tag = 5 * 80 - 1;
            l.tag_rechnen(&w, 2);
            l.abschliessen(&w, Status::Abgebrochen, "Abgebrochen".into());
            assert_eq!(aufnahme_jahre(&l.dir, 1), [0, 5]);
            assert_eq!(aufnahme_jahre(&l.dir, 2), [0, 5]);
        }

        #[test]
        fn a_follow_up_city_starts_with_its_own_snapshot() {
            let w = welt("aufnahme-folge", 4);
            let l = lauf(&w, klein(1));
            guard(&l.stand).tag = 12 * 80;
            {
                let s = w.stadt(Some(1)).unwrap();
                let mut sim = lock(&s.sim);
                let first = *sim.residents.keys().next().unwrap();
                let hh = sim.household(first);
                sim.emigrate(&hh);
                let r = sim.life.reisende[0].clone();
                for i in 0..60 {
                    let mut c = r.clone();
                    c.id = 10_000 + i;
                    c.gruppe = 10_000 + i;
                    c.partner = None;
                    c.tod = f64::MAX;
                    sim.life.reisende.push(c);
                }
            }
            l.weltschritt(&w);
            let st = l.stand();
            assert_eq!(st.staedte.len(), 2, "Folgestadt gegründet");
            assert_eq!(st.staedte[1].name, "Neu-Lindenhain");
            assert_eq!(aufnahme_jahre(&l.dir, 2), [12]);
        }

        #[test]
        fn a_year_records_values_per_city() {
            let w = welt("jahr", 4);
            let l = lauf(&w, klein(1));
            guard(&l.stand).tag = 79;
            l.tag_rechnen(&w, 1);
            let st = l.stand();
            let rec = &st.staedte[0];
            assert_eq!(rec.jahre.len(), 1);
            assert_eq!(rec.jahre[0].jahr, 1);
            assert!(rec.jahre[0].einwohner > 0);
            assert!(rec.jahre[0].zufriedenheit > 0.0);
        }

        #[test]
        fn the_ninth_city_waits_for_a_free_place() {
            let w = welt("neunte", 4);
            let l = lauf(&w, klein(8));
            // 60 Reisende in der ersten Stadt
            {
                let s = w.stadt(Some(1)).unwrap();
                let mut sim = lock(&s.sim);
                let first = *sim.residents.keys().next().unwrap();
                let hh = sim.household(first);
                sim.emigrate(&hh);
                let r = sim.life.reisende[0].clone();
                for i in 0..60 {
                    let mut c = r.clone();
                    c.id = 10_000 + i;
                    c.gruppe = 10_000 + i;
                    c.partner = None;
                    c.tod = f64::MAX;
                    sim.life.reisende.push(c);
                }
            }
            l.weltschritt(&w);
            assert_eq!(w.anzahl(), 8, "acht Städte leben, die Reisenden warten");
            // die zweite Stadt stirbt aus und gibt ihren Platz frei
            {
                let s = w.stadt(Some(2)).unwrap();
                let mut sim = lock(&s.sim);
                let ids: Vec<u32> = sim.residents.keys().copied().collect();
                for id in ids {
                    sim.remove_resident(id, true);
                }
                sim.life.reisende.clear();
            }
            l.weltschritt(&w);
            assert_eq!(w.anzahl(), 8, "eine fort, die Folgestadt neu");
            assert!(w.stadt(Some(2)).is_none());
            let st = l.stand();
            assert_eq!(st.staedte.len(), 9);
            assert_eq!(st.staedte[1].ende.as_ref().unwrap().grund, "ausgestorben");
            let neu = &st.staedte[8];
            assert_eq!(neu.herkunft, Some(1));
            assert_eq!(st.staedte[0].folgestaedte, [neu.nr]);
            let d = (neu.x_km - st.staedte[0].x_km).hypot(neu.y_km - st.staedte[0].y_km);
            assert!((19.9..=60.1).contains(&d));
        }

        #[test]
        fn a_checkpoint_continues_exactly_like_a_reloaded_run() {
            let w = welt("zwischenstand", 4);
            let l = lauf(&w, klein(2));
            let mut l2 = Lauf::aus_stand(l.stand(), l.dir.clone());
            l2.zwischenstand_tage = 3;
            let l = Arc::new(l2);
            *guard(w.schnell_slot()) = Some(l.clone());
            for _ in 0..3 {
                l.tag_rechnen(&w, 2);
            }
            // Zwischenstand von Tag 3 beiseitelegen, dann weiter bis Tag 6
            let kopie = w.data_dir.join("kopie");
            std::fs::create_dir_all(&kopie).unwrap();
            std::fs::copy(
                l.dir.join(ZWISCHENSTAND_DATEI),
                kopie.join(ZWISCHENSTAND_DATEI),
            )
            .unwrap();
            for _ in 0..3 {
                l.tag_rechnen(&w, 2);
            }
            // Stand von Tag 6, wie ihn der Lauf geschrieben hat (danach rechnet er mit
            // genau diesem Stand weiter)
            let z6 = zwischenstand_lesen(&l.dir).unwrap();
            assert_eq!(z6.lauf.tag, 6);
            let a: Vec<String> = z6
                .staedte
                .iter()
                .map(|c| serde_json::to_string(&c.stand).unwrap())
                .collect();
            let a_lauf = z6.lauf;
            // neu laden: Zwischenstand von Tag 3, dann drei Tage
            let w2 = welt("zwischenstand-2", 4);
            let l2 = w2.schnell_einlesen(&kopie).unwrap();
            assert_eq!(l2.stand().tag, 3);
            for _ in 0..3 {
                l2.tag_rechnen(&w2, 2);
            }
            assert_eq!(staende(&w2), a, "gleicher Stand wie ohne Neustart");
            assert_eq!(l2.stand().staedte, a_lauf.staedte);
            assert_eq!(l2.stand().tag, 6);
        }

        /// Lässt den Lauf `ms` Millisekunden rechnen und misst den CPU-Anteil der
        /// Rechen-Threads an allen (angenommenen) Kernen.
        fn cpu_anteil(name: &str, prozent: f64, kerne: usize, staedte: u32, ms: u64) -> f64 {
            let w = welt(name, kerne);
            let mut e = klein(staedte);
            e.cpu_prozent = prozent;
            let l = Lauf::neu(&w, e, 0);
            let mut inner = Lauf::aus_stand(l.stand(), l.dir.clone());
            inner.cpu_quelle = CpuQuelle::Rechnen;
            let l = Arc::new(inner);
            *guard(w.schnell_slot()) = Some(l.clone());
            l.gruenden(&w);
            w.apply_limits();
            let t0 = Instant::now();
            l.starten(w.clone());
            std::thread::sleep(Duration::from_millis(ms));
            let cpu = l.rechen_us.load(Ordering::SeqCst) as f64;
            let wall = t0.elapsed().as_micros() as f64;
            l.abbrechen();
            l.warten();
            assert!(l.stand().tag > 0, "der Lauf hat gerechnet");
            cpu / wall / kerne as f64 * 100.0
        }

        #[test]
        fn the_cpu_limit_holds_with_one_and_with_two_threads() {
            let a = cpu_anteil("cpu-10", 10.0, 4, 2, 2_500);
            assert!(a <= 11.0, "10 % von 4 Kernen, gemessen {a:.1} %");
            let b = cpu_anteil("cpu-25", 25.0, 4, 3, 2_500);
            assert!(b <= 26.0, "25 % von 4 Kernen, gemessen {b:.1} %");
            // 40 % von 4 Kernen = 1,6 Kerne: zwei Threads, der Regler bremst
            let c = cpu_anteil("cpu-40", 40.0, 4, 3, 2_500);
            assert!(c <= 41.0, "40 % von 4 Kernen, gemessen {c:.1} %");
        }
    }

    mod aufnahmen_lesen {
        use super::*;

        fn ordner(name: &str) -> PathBuf {
            let d = std::env::temp_dir()
                .join(format!("citysim-aufnahmen-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            d
        }

        fn a(jahr: u32, einwohner: u32) -> Aufnahme {
            Aufnahme {
                jahr,
                einwohner,
                groesse: 2,
                raster: vec!["WS".into(), "SP".into()],
            }
        }

        #[test]
        fn the_last_copy_of_a_year_counts_and_pages_follow_the_years() {
            let d = ordner("seiten");
            aufnahmen_anhaengen(&d, &[(1, a(0, 5)), (1, a(10, 6)), (1, a(20, 7))]).unwrap();
            // nach dem Laden eines Zwischenstands erneut gerechnet
            aufnahmen_anhaengen(&d, &[(1, a(10, 8)), (2, a(30, 1))]).unwrap();
            assert_eq!(aufnahme_jahre(&d, 1), [0, 10, 20]);
            let (liste, weiter) = aufnahmen_lesen(&d, 1, 0, 2);
            let jahre: Vec<u32> = liste.iter().map(|x| x.jahr).collect();
            assert_eq!(jahre, [0, 10]);
            assert_eq!(liste[1].einwohner, 8, "die zuletzt geschriebene gilt");
            assert_eq!(weiter, Some(20));
            let (liste, weiter) = aufnahmen_lesen(&d, 1, 15, 2);
            assert_eq!(liste.len(), 1);
            assert_eq!(liste[0].jahr, 20);
            assert_eq!(weiter, None);
            assert_eq!(aufnahme_jahre(&d, 2), [30]);
        }

        #[test]
        fn a_file_cut_off_while_writing_keeps_the_complete_snapshots() {
            let d = ordner("abgeschnitten");
            aufnahmen_anhaengen(&d, &[(1, a(0, 5)), (1, a(10, 6))]).unwrap();
            let path = aufnahme_datei(&d, 1);
            let mut data = std::fs::read(&path).unwrap();
            let mut enc = GzEncoder::new(Vec::new(), Compression::new(6));
            enc.write_all(&serde_json::to_vec(&a(20, 7)).unwrap())
                .unwrap();
            let gz = enc.finish().unwrap();
            data.extend_from_slice(&gz[..gz.len() / 2]);
            std::fs::write(&path, data).unwrap();
            assert_eq!(aufnahme_jahre(&d, 1), [0, 10]);
            assert_eq!(aufnahmen_lesen(&d, 1, 0, 100).0.len(), 2);
        }

        #[test]
        fn a_city_without_snapshots_has_none() {
            let d = ordner("leer");
            assert!(aufnahme_jahre(&d, 3).is_empty());
            assert_eq!(aufnahmen_lesen(&d, 3, 0, 10), (Vec::new(), None));
        }
    }
}
