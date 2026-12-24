//! Die Welt: alle laufenden Städte im selben Prozess, ihre Einstellungen und das
//! gemeinsame Speichern.
//!
//! Jede Stadt hat eine eigene Simulation (eigene Karte) und einen eigenen
//! Live-Datenstrom. Ein Takt-Thread rechnet alle Städte nacheinander (`Takt`).
//! Die CPU-Grenze der Einrichtungsseite gilt für alle Städte zusammen; jede Stadt
//! bekommt den gleichen Anteil. Die Höchstzahl an Einwohnern folgt aus dem Speicher,
//! immer auf mindestens 8 Städte geteilt (Baustein B17).
//!
//! Speichern: ein Stand enthält alle Städte. Schlägt das Speichern fehl, pausieren
//! alle Städte sofort und es gibt keine weiteren Speicherversuche, bis auf der
//! Einrichtungsseite „Fortsetzen“ gedrückt wird.

use crate::config::Config;
use crate::server::http::{lock, SharedSim};
use crate::server::hub::{Hub, PING};
use crate::server::schnell::{self, Lauf, SchnellEinstellungen};
use crate::server::settings::{Einstellungen, RamBereich, Vorlage};
use crate::server::storage::{self, SaveMeta, SavedCity, SavedWorld};
use crate::server::ticker::{json_frame, Ticker, HEARTBEAT_MS};
use crate::sim::economy::System;
use crate::sim::migration::{merge_research, FOLGESTADT_AB};
use crate::sim::steering::Forschungswahl;
use crate::sim::Simulation;
use axum::body::Bytes;
use serde::Serialize;
use serde_json::json;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, RwLock};

/// Baut eine Simulation für eine Stadt (Uhr und Protokoll kommen vom Aufrufer).
pub type SimFactory = Box<dyn Fn(Config) -> Simulation + Send + Sync>;
pub type WeltLog = Arc<dyn Fn(&str) + Send + Sync>;

/// Eine laufende Stadt.
pub struct Stadt {
    pub id: u32,
    pub sim: SharedSim,
    /// Datenstrom der Browser-Ansicht
    pub hub: Hub,
    /// Datenstrom der lesenden API (`/api/v1/staedte/<nr>/strom`)
    pub hub_v1: Hub,
}

impl Stadt {
    fn new(id: u32, sim: Simulation, hub_size: usize) -> Self {
        Self {
            id,
            sim: Arc::new(Mutex::new(sim)),
            hub: Hub::new(hub_size),
            hub_v1: Hub::new(hub_size),
        }
    }
}

/// Zustand des Speicherns für die Einrichtungsseite.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Speicherstand {
    /// Fehlermeldung, solange die Städte wegen eines Speicherfehlers pausieren
    pub pausiert: Option<String>,
    /// letzter erfolgreicher Stand
    pub letzte: Option<SaveMeta>,
}

/// Kurzinfo je Stadt für Umschalter und Einrichtungsseite.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StadtInfo {
    pub id: u32,
    pub name: String,
    pub status: &'static str,
    pub einwohner: usize,
    pub tag: i64,
    pub wirtschaft: &'static str,
    pub wirtschaft_name: &'static str,
    pub reisende: usize,
}

/// Herkunft der Reisenden für die Folgestadt.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Herkunft {
    pub id: u32,
    pub name: String,
    pub reisende: usize,
}

/// Vorschlag für die Folgestadt aus den Herkunftsstädten (R5, P10).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolgeVorschlag {
    pub name: String,
    pub wirtschaft: &'static str,
    pub bloecke: u32,
    pub steuer: u32,
    pub forschung_voll: usize,
    pub forschung_halb: usize,
    /// häufigste politische Richtung der Reisenden
    pub richtung: &'static str,
    /// Forschungswahl der meisten Herkunftsstädte (B10)
    pub forschungswahl: &'static str,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Folgestadt {
    pub reisende: usize,
    pub noetig: usize,
    pub bereit: bool,
    pub grund: Option<String>,
    pub herkunft: Vec<Herkunft>,
    pub vorschlag: FolgeVorschlag,
}

/// Angaben der Einrichtungsseite für die Folgestadt.
#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(default)]
pub struct FolgeWahl {
    pub name: Option<String>,
    pub wirtschaft: Option<String>,
    pub bloecke: Option<u32>,
    pub steuer: Option<u32>,
    pub forschungswahl: Option<String>,
}

/// Römische Zahl für die Zählung gleichnamiger Folgestädte (II, III, …).
fn roemisch(mut n: u32) -> String {
    const ZIFFERN: [(u32, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut out = String::new();
    for (wert, z) in ZIFFERN {
        while n >= wert {
            out.push_str(z);
            n -= wert;
        }
    }
    out
}

/// Name einer Folgestadt: „Neu-“ und der Name der Herkunft (ohne ein „Neu-“ davor und
/// ohne Zählung dahinter). Ist der Name schon vergeben, kommt eine römische Zahl dazu:
/// Neu-Rotfeld, Neu-Rotfeld II, Neu-Rotfeld III …
pub fn folge_name(herkunft: &str, vergeben: &[&str]) -> String {
    let mut stamm = herkunft.trim();
    if let Some((vorn, zahl)) = stamm.rsplit_once(' ') {
        if !zahl.is_empty() && zahl.chars().all(|c| "IVXLCDM".contains(c)) {
            stamm = vorn;
        }
    }
    while let Some(rest) = stamm.strip_prefix("Neu-") {
        stamm = rest;
    }
    let stamm: String = stamm.chars().take(30).collect();
    let name = format!("Neu-{stamm}");
    if !vergeben.contains(&name.as_str()) {
        return name;
    }
    (2..)
        .map(|n| format!("{name} {}", roemisch(n)))
        .find(|k| !vergeben.contains(&k.as_str()))
        .unwrap_or(name)
}

struct Inner {
    staedte: Vec<Arc<Stadt>>,
    naechste_id: u32,
}

fn guard<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct Welt {
    /// Grundeinstellungen aus der Umgebung
    pub cfg: Config,
    pub data_dir: PathBuf,
    pub ram: RamBereich,
    make: SimFactory,
    inner: RwLock<Inner>,
    einstellungen: Mutex<Einstellungen>,
    speicher: Mutex<Speicherstand>,
    /// nur ein Speichervorgang zur Zeit (Takt, Fortsetzen, Laden, Beenden)
    save_lock: Mutex<()>,
    log: WeltLog,
    hub_size: usize,
    /// Schnelldurchlauf (B12): solange gesetzt, rechnet der Lauf die Städte und der
    /// Takt lässt sie in Ruhe (auch nach dem Ende, bis „Neu beginnen“)
    schnell: Mutex<Option<Arc<Lauf>>>,
}

impl Welt {
    pub fn new(
        cfg: Config,
        data_dir: PathBuf,
        ram: RamBereich,
        einstellungen: Einstellungen,
        make: SimFactory,
        log: WeltLog,
    ) -> Self {
        Self {
            cfg,
            data_dir,
            ram,
            make,
            inner: RwLock::new(Inner {
                staedte: Vec::new(),
                naechste_id: 1,
            }),
            einstellungen: Mutex::new(einstellungen),
            speicher: Mutex::new(Speicherstand::default()),
            save_lock: Mutex::new(()),
            log,
            hub_size: 128,
            schnell: Mutex::new(None),
        }
    }

    pub fn log(&self, msg: &str) {
        (self.log)(msg);
    }

    // ------------------------------------------------------------------ Städte
    pub fn staedte(&self) -> Vec<Arc<Stadt>> {
        self.inner
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .staedte
            .clone()
    }

    pub fn anzahl(&self) -> usize {
        self.inner
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .staedte
            .len()
    }

    /// Stadt nach Nummer; ohne Nummer die erste.
    pub fn stadt(&self, id: Option<u32>) -> Option<Arc<Stadt>> {
        let inner = self.inner.read().unwrap_or_else(|e| e.into_inner());
        match id {
            Some(id) => inner.staedte.iter().find(|s| s.id == id).cloned(),
            None => inner.staedte.first().cloned(),
        }
    }

    /// Nummer der nächsten neuen Stadt.
    pub fn naechste_id(&self) -> u32 {
        self.inner
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .naechste_id
    }

    /// Baut eine Simulation wie für jede Stadt der Welt.
    pub fn make_sim(&self, c: Config) -> Simulation {
        (self.make)(c)
    }

    /// Nimmt eine Stadt aus der Welt (Browser verlieren ihren Datenstrom).
    pub fn entfernen(&self, id: u32) {
        let old = {
            let mut inner = self.inner.write().unwrap_or_else(|e| e.into_inner());
            let i = inner.staedte.iter().position(|s| s.id == id);
            i.map(|i| inner.staedte.remove(i))
        };
        if let Some(s) = old {
            s.hub.close();
            s.hub_v1.close();
        }
        self.apply_limits();
    }

    /// Wurde schon einmal gegründet? Dann braucht jede Änderung das Kennwort.
    pub fn gegruendet(&self) -> bool {
        self.anzahl() > 0
            || !storage::list_saves(&self.data_dir).is_empty()
            || self.data_dir.join(storage::LEGACY_FILE).exists()
    }

    /// Nimmt eine fertige Simulation als neue Stadt auf.
    pub fn add(&self, sim: Simulation) -> Arc<Stadt> {
        let stadt = {
            let mut inner = self.inner.write().unwrap_or_else(|e| e.into_inner());
            let id = inner.naechste_id;
            inner.naechste_id += 1;
            let stadt = Arc::new(Stadt::new(id, sim, self.hub_size));
            inner.staedte.push(stadt.clone());
            stadt
        };
        self.apply_limits();
        stadt
    }

    /// Einstellungen einer neuen Stadt aus der Vorlage.
    pub fn city_config(&self, v: &Vorlage, nr: u32) -> Config {
        let mut c = self.cfg.clone();
        c.stadt_name = v.name.clone();
        c.wirtschaft = System::parse(&v.wirtschaft).unwrap_or(System::Kapitalismus);
        c.start_einwohner = v.einwohner as usize;
        c.stadt_bloecke = v.bloecke as usize;
        c.start_steuer = f64::from(v.steuer) / 100.0;
        c.forschungswahl = Forschungswahl::parse(&v.forschungswahl).unwrap_or_default();
        // mit festem SEED bekommen weitere Städte trotzdem eine eigene Karte
        let basis = match self.schnell() {
            Some(l) => Some(l.seed),
            None => self.cfg.seed,
        };
        c.seed = basis.map(|s| schnell::stadt_seed(s, nr));
        c
    }

    /// Gründet die Startstädte aus den Vorlagen (nur wenn keine Stadt läuft).
    pub fn gruenden(&self) -> Result<Vec<u32>, String> {
        if self.anzahl() > 0 {
            return Err("Es laufen schon Städte".into());
        }
        let e = self.einstellungen();
        let mut ids = Vec::new();
        for (i, v) in e.vorlagen.iter().take(e.start_staedte as usize).enumerate() {
            let mut sim = (self.make)(self.city_config(v, i as u32 + 1));
            sim.init(None);
            ids.push(self.add(sim).id);
        }
        self.log(&format!("[welt] {} Stadt/Städte gegründet", ids.len()));
        Ok(ids)
    }

    /// Ersetzt alle Städte durch einen Spielstand.
    pub fn restore(&self, world: SavedWorld) {
        self.restore_with(world, &|city| {
            let mut c = self.cfg.clone();
            c.stadt_name = city.name.clone();
            // ein Spielstand behält sein System; so meldet der Start keinen Unterschied
            if let Some(e) = &city.stand.wirtschaft {
                c.wirtschaft = e.system;
            }
            c
        });
    }

    /// Ersetzt alle Städte; `cfg_for` liefert die Einstellungen jeder Stadt.
    pub fn restore_with(&self, world: SavedWorld, cfg_for: &dyn Fn(&SavedCity) -> Config) {
        self.clear();
        let naechste = world.naechste_stadt;
        let mut staedte = Vec::new();
        for city in world.staedte {
            let mut sim = (self.make)(cfg_for(&city));
            sim.init(Some(city.stand));
            staedte.push(Arc::new(Stadt::new(city.id, sim, self.hub_size)));
        }
        {
            let mut inner = self.inner.write().unwrap_or_else(|e| e.into_inner());
            let max_id = staedte.iter().map(|s| s.id).max().unwrap_or(0);
            inner.naechste_id = naechste.max(max_id + 1);
            inner.staedte = staedte;
        }
        // die Obergrenze bleibt mindestens bei den geladenen Städten
        {
            let mut e = guard(&self.einstellungen);
            let n = self.anzahl() as u32;
            e.max_staedte = e.max_staedte.max(n);
        }
        self.apply_limits();
    }

    /// Beendet alle Städte (Browser verlieren ihren Datenstrom).
    pub fn clear(&self) {
        let old = {
            let mut inner = self.inner.write().unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut inner.staedte)
        };
        for s in old {
            s.hub.close();
            s.hub_v1.close();
        }
    }

    pub fn infos(&self) -> Vec<StadtInfo> {
        self.staedte()
            .iter()
            .map(|s| {
                let sim = lock(&s.sim);
                let sys = sim.economy.system;
                StadtInfo {
                    id: s.id,
                    name: sim.cfg.stadt_name.clone(),
                    status: if sim.residents.is_empty() {
                        "ausgestorben"
                    } else {
                        "läuft"
                    },
                    einwohner: sim.residents.len(),
                    tag: sim.day_index() + 1,
                    wirtschaft: sys.key(),
                    wirtschaft_name: sys.name(),
                    reisende: sim.life.reisende.len(),
                }
            })
            .collect()
    }

    // --------------------------------------------------------------- Folgestadt
    /// Stand der Folgestadt; `None`, solange niemand reist.
    pub fn folgestadt(&self) -> Option<Folgestadt> {
        let staedte = self.staedte();
        let mut herkunft = Vec::new();
        let mut forschung = Vec::new();
        let mut je_system: BTreeMap<&'static str, usize> = BTreeMap::new();
        let mut richtungen: BTreeMap<&'static str, usize> = BTreeMap::new();
        let mut wahlen: BTreeMap<&'static str, usize> = BTreeMap::new();
        let mut steuer = 0.0;
        let mut namen = Vec::new();
        for s in &staedte {
            let sim = lock(&s.sim);
            namen.push(sim.cfg.stadt_name.clone());
            let n = sim.life.reisende.len();
            if n == 0 {
                continue;
            }
            herkunft.push(Herkunft {
                id: s.id,
                name: sim.cfg.stadt_name.clone(),
                reisende: n,
            });
            forschung.push(sim.research.erforscht.clone());
            *je_system.entry(sim.economy.system.key()).or_insert(0) += n;
            *wahlen.entry(sim.forschungswahl().key()).or_insert(0) += 1;
            steuer += sim.income_tax() * n as f64;
            for r in &sim.life.reisende {
                if let Some(w) = r.eig.and_then(|e| e.werte) {
                    *richtungen.entry(w.richtung().name()).or_insert(0) += 1;
                }
            }
        }
        let reisende: usize = herkunft.iter().map(|h| h.reisende).sum();
        if reisende == 0 {
            return None;
        }
        let (laufend, max) = self.plaetze();
        let grund = if laufend >= max && self.schnellmodus() {
            Some(format!(
                "Es leben schon {max} Städte; die Reisenden warten, bis ein Platz frei wird."
            ))
        } else if laufend >= max {
            Some(format!(
                "Die Obergrenze von {max} Städten ist erreicht; erhöhe sie, damit die Folgestadt entstehen kann."
            ))
        } else if reisende < FOLGESTADT_AB {
            Some(format!(
                "Ab {FOLGESTADT_AB} Reisenden ist die Folgestadt bereit."
            ))
        } else {
            None
        };
        let top = herkunft
            .iter()
            .max_by_key(|h| h.reisende)
            .map(|h| h.name.clone())
            .unwrap_or_default();
        let (voll, halb) = merge_research(&forschung);
        let max_by = |m: &BTreeMap<&'static str, usize>, def: &'static str| {
            m.iter()
                .max_by_key(|(_, n)| **n)
                .map(|(k, _)| *k)
                .unwrap_or(def)
        };
        Some(Folgestadt {
            reisende,
            noetig: FOLGESTADT_AB,
            bereit: grund.is_none(),
            grund,
            herkunft,
            vorschlag: FolgeVorschlag {
                name: folge_name(&top, &namen.iter().map(String::as_str).collect::<Vec<_>>()),
                wirtschaft: max_by(&je_system, "kapitalismus"),
                bloecke: self.cfg.stadt_bloecke as u32,
                steuer: ((steuer / reisende as f64 * 100.0 / 5.0).round() * 5.0) as u32,
                forschung_voll: voll.len(),
                forschung_halb: halb.len(),
                richtung: max_by(&richtungen, "–"),
                forschungswahl: max_by(&wahlen, Forschungswahl::default().key()),
            },
        })
    }

    /// Gründet die Folgestadt ohne Bestätigung, wenn der Schalter „Folgestädte
    /// automatisch gründen“ an ist und genug Reisende warten (B10, R7).
    pub fn folgestadt_automatisch(&self) -> Option<u32> {
        if !self.einstellungen().folgestaedte_automatisch {
            return None;
        }
        if !self.folgestadt()?.bereit {
            return None;
        }
        match self.folgestadt_gruenden(FolgeWahl::default()) {
            Ok(id) => {
                self.log(&format!("[welt] Folgestadt {id} automatisch gegründet"));
                Some(id)
            }
            Err(e) => {
                self.log(&format!("[welt] Folgestadt nicht gegründet: {e}"));
                None
            }
        }
    }

    /// Gründet die Folgestadt mit allen Reisenden (nach Bestätigung auf der Seite).
    pub fn folgestadt_gruenden(&self, wahl: FolgeWahl) -> Result<u32, String> {
        let f = self.folgestadt().ok_or("Es warten keine Reisenden")?;
        if !f.bereit {
            return Err(f.grund.unwrap_or_default());
        }
        let v = &f.vorschlag;
        let mut vorlage = Vorlage {
            name: wahl.name.unwrap_or_else(|| v.name.clone()),
            wirtschaft: wahl.wirtschaft.unwrap_or_else(|| v.wirtschaft.to_string()),
            einwohner: f.reisende as u32,
            bloecke: wahl.bloecke.unwrap_or(v.bloecke).clamp(6, 16),
            steuer: wahl.steuer.unwrap_or(v.steuer).min(60),
            forschungswahl: Forschungswahl::parse(
                wahl.forschungswahl.as_deref().unwrap_or(v.forschungswahl),
            )
            .unwrap_or_default()
            .key()
            .to_string(),
        };
        vorlage.steuer = ((f64::from(vorlage.steuer) / 5.0).round() * 5.0) as u32;
        let name: String = vorlage.name.trim().chars().take(40).collect();
        vorlage.name = if name.is_empty() {
            v.name.clone()
        } else {
            name
        };
        let mut forschung = Vec::new();
        let mut ankunft = Vec::new();
        for s in self.staedte() {
            let mut sim = lock(&s.sim);
            if sim.life.reisende.is_empty() {
                continue;
            }
            forschung.push(sim.research.erforscht.clone());
            ankunft.extend(sim.take_travellers(s.id));
        }
        let (voll, halb) = merge_research(&forschung);
        let nr = self
            .inner
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .naechste_id;
        let mut sim = (self.make)(self.city_config(&vorlage, nr));
        sim.found_with_travellers(ankunft, &voll, &halb);
        let id = self.add(sim).id;
        self.log(&format!(
            "[welt] Folgestadt {} „{}“ gegründet",
            id, vorlage.name
        ));
        Ok(id)
    }

    // ------------------------------------------------------------ Einstellungen
    pub fn einstellungen(&self) -> Einstellungen {
        guard(&self.einstellungen).clone()
    }

    /// Ändert die Einstellungen, speichert sie und überträgt die Grenzen.
    pub fn set_einstellungen(&self, e: Einstellungen) -> std::io::Result<()> {
        *guard(&self.einstellungen) = e.clone();
        self.apply_limits();
        e.speichern(&self.data_dir)
    }

    /// Belegte und erlaubte Plätze für Städte: im Schnelldurchlauf zählen nur lebende
    /// Städte und es sind höchstens 8 (Rückfrage R12), sonst die Obergrenze der Seite.
    pub fn plaetze(&self) -> (u32, u32) {
        if self.schnellmodus() {
            let lebend = self
                .staedte()
                .iter()
                .filter(|s| !lock(&s.sim).residents.is_empty())
                .count() as u32;
            (lebend, schnell::STAEDTE_MAX)
        } else {
            (self.anzahl() as u32, self.einstellungen().max_staedte)
        }
    }

    /// CPU-Grenze je Stadt (geteilt durch die laufenden Städte) und Höchstzahl je Stadt
    /// (Speicher geteilt durch mindestens 8 Städte); mit mehreren Städten ist das Test-Tempo aus.
    /// Im Schnelldurchlauf gilt dazu dessen Grenze je Stadt, Auswandern bleibt immer an
    /// (Reisende warten auf einen freien Platz) und das Test-Tempo ist aus.
    pub fn apply_limits(&self) {
        let e = self.einstellungen();
        let staedte = self.staedte();
        let n = staedte.len().max(1) as u32;
        let lauf = self.schnell();
        for s in &staedte {
            let mut sim = lock(&s.sim);
            sim.cfg.cpu_limit_prozent = e.cpu_prozent / f64::from(n);
            sim.cfg.client_limit_prozent = e.cpu_prozent;
            sim.cfg.max_einwohner = e.max_einwohner_je_stadt();
            // an der Obergrenze der Städte wandert niemand mehr aus
            sim.cfg.auswandern = n < e.max_staedte;
            if let Some(l) = &lauf {
                sim.cfg.max_einwohner = l.max_einwohner(e.max_einwohner_je_stadt());
                sim.cfg.cpu_limit_prozent = l.einstellungen.cpu_prozent;
                sim.cfg.auswandern = true;
            }
            let test_tempo = self.cfg.test_tempo && n == 1 && lauf.is_none();
            if !test_tempo && sim.tempo != 1 {
                let _ = sim.set_tempo(1);
            }
            sim.cfg.test_tempo = test_tempo;
        }
    }

    // ---------------------------------------------------------------- Speichern
    pub fn speicherstand(&self) -> Speicherstand {
        guard(&self.speicher).clone()
    }

    pub fn pausiert(&self) -> bool {
        guard(&self.speicher).pausiert.is_some()
    }

    /// Alle Städte als ein Stand (jede Stadt kurz gesperrt).
    pub fn snapshot(&self, now_ms: i64) -> Option<SavedWorld> {
        let staedte = self.staedte();
        if staedte.is_empty() {
            return None;
        }
        let naechste = self
            .inner
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .naechste_id;
        Some(SavedWorld {
            version: storage::WORLD_VERSION,
            gespeichert: now_ms,
            naechste_stadt: naechste,
            staedte: staedte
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
        })
    }

    /// Speichert alle Städte. Ein Fehler pausiert die Welt. Ohne Stadt gibt es
    /// nichts zu speichern (`Ok(None)`); im Schnelldurchlauf speichert der Lauf selbst.
    pub fn save(&self, now_ms: i64) -> Result<Option<SaveMeta>, String> {
        if self.schnellmodus() {
            return Err("Im Schnelldurchlauf speichert der Lauf selbst alle 100 Jahre".into());
        }
        let _one = guard(&self.save_lock);
        let Some(world) = self.snapshot(now_ms) else {
            return Ok(None);
        };
        match storage::save_world(&self.data_dir, &world) {
            Ok((meta, info)) => {
                storage::retire_legacy(&self.data_dir);
                self.log(&format!(
                    "[speichern] {} ({} KB in {} ms)",
                    meta.datei,
                    info.bytes / 1024,
                    info.ms
                ));
                guard(&self.speicher).letzte = Some(meta.clone());
                Ok(Some(meta))
            }
            Err(e) => {
                let msg = format!("Speichern fehlgeschlagen: {e}");
                self.log(&format!("[speichern] {msg} – alle Städte pausieren"));
                guard(&self.speicher).pausiert = Some(msg.clone());
                Err(msg)
            }
        }
    }

    /// Regelmäßiges Speichern: während einer Pause kein weiterer Versuch.
    pub fn save_if_running(&self, now_ms: i64) {
        if !self.pausiert() {
            let _ = self.save(now_ms);
        }
    }

    /// „Fortsetzen“: versucht sofort zu speichern; erst bei Erfolg geht es weiter.
    pub fn fortsetzen(&self, now_ms: i64) -> Result<Option<SaveMeta>, String> {
        let meta = self.save(now_ms)?;
        guard(&self.speicher).pausiert = None;
        self.log("[speichern] Fortsetzen: Städte laufen weiter");
        Ok(meta)
    }

    /// Lädt einen Stand aus der Liste. Der aktuelle Stand wird vorher gespeichert,
    /// damit nichts verloren geht (der gewählte ist dann schon im Speicher).
    /// Ein beendeter Schnelldurchlauf hat seine Ergebnisse schon geschrieben.
    pub fn laden(&self, datei: &str, now_ms: i64) -> Result<(), String> {
        let world = storage::load_save(&self.data_dir, datei, &self.cfg.stadt_name, now_ms)?;
        if self.schnell_verlassen()? {
        } else if !self.pausiert() {
            self.save(now_ms)?;
        }
        self.restore(world);
        self.log(&format!("[speichern] {datei} geladen"));
        Ok(())
    }

    /// Alle Städte beenden und zur Gründung zurück; vorher speichern (ein beendeter
    /// Schnelldurchlauf hat seine Ergebnisse schon geschrieben).
    pub fn neu_beginnen(&self, now_ms: i64) -> Result<(), String> {
        if self.schnell_verlassen()? {
        } else if !self.pausiert() {
            self.save(now_ms)?;
        }
        self.clear();
        guard(&self.speicher).pausiert = None;
        self.log("[welt] alle Städte beendet, Einrichtung wartet auf die Gründung");
        Ok(())
    }
}

// ===================================================================== Schnelldurchlauf
impl Welt {
    /// Der Schnelldurchlauf, solange er die Städte führt.
    pub fn schnell(&self) -> Option<Arc<Lauf>> {
        guard(&self.schnell).clone()
    }

    #[cfg(test)]
    pub(crate) fn schnell_slot(&self) -> &Mutex<Option<Arc<Lauf>>> {
        &self.schnell
    }

    pub fn schnellmodus(&self) -> bool {
        guard(&self.schnell).is_some()
    }

    /// Verlässt einen beendeten Schnelldurchlauf. `Ok(true)`: es gab einen (dann wird
    /// nicht gespeichert); läuft er noch, muss er erst abgebrochen werden.
    fn schnell_verlassen(&self) -> Result<bool, String> {
        let Some(l) = self.schnell() else {
            return Ok(false);
        };
        if !l.ist_beendet() {
            return Err("Erst den Schnelldurchlauf abbrechen".into());
        }
        *guard(&self.schnell) = None;
        Ok(true)
    }

    /// Startet einen Schnelldurchlauf. Laufende Städte im Normalbetrieb werden vorher
    /// gespeichert und beendet; ein beendeter Lauf macht Platz.
    pub fn schnell_starten(
        self: &Arc<Self>,
        e: SchnellEinstellungen,
        now_ms: i64,
    ) -> Result<Arc<Lauf>, String> {
        if !self.schnell_verlassen()? && self.anzahl() > 0 && !self.pausiert() {
            self.save(now_ms)?;
        }
        self.clear();
        guard(&self.speicher).pausiert = None;
        let lauf = Lauf::neu(self, e, now_ms);
        *guard(&self.schnell) = Some(lauf.clone());
        lauf.gruenden(self);
        self.apply_limits();
        self.log(&format!(
            "[schnell] Schnelldurchlauf über {} Jahre mit {} Städten gestartet (Seed {}, CPU {} %)",
            lauf.einstellungen.jahre,
            lauf.einstellungen.start_staedte,
            lauf.seed,
            lauf.einstellungen.cpu_prozent
        ));
        lauf.starten(self.clone());
        Ok(lauf)
    }

    /// Setzt einen offenen Lauf aus seinem Zwischenstand fort (nach einem Neustart).
    pub fn schnell_laden(self: &Arc<Self>, dir: &std::path::Path) -> Result<Arc<Lauf>, String> {
        let lauf = self.schnell_einlesen(dir)?;
        lauf.starten(self.clone());
        Ok(lauf)
    }

    /// Liest einen Zwischenstand ein und setzt seine Städte in die Welt (ohne zu rechnen).
    pub fn schnell_einlesen(&self, dir: &std::path::Path) -> Result<Arc<Lauf>, String> {
        let z = schnell::zwischenstand_lesen(dir)?;
        let lauf = Lauf::aus_zwischenstand(&z, dir.to_path_buf());
        *guard(&self.schnell) = Some(lauf.clone());
        let staende = z.lauf.staedte.clone();
        let world = SavedWorld {
            version: storage::WORLD_VERSION,
            gespeichert: 0,
            naechste_stadt: z.naechste_stadt,
            staedte: z.staedte,
        };
        self.restore_with(
            world,
            &|city| match staende.iter().find(|s| s.nr == city.id) {
                Some(rec) => schnell::stadt_config(&self.cfg, &rec.vorlage, rec.seed),
                None => self.cfg.clone(),
            },
        );
        self.log(&format!(
            "[schnell] Lauf aus {} fortgesetzt (Jahr {})",
            dir.display(),
            lauf.stand().jahr()
        ));
        Ok(lauf)
    }

    /// Server beendet: Zwischenstand schreiben, Rechen-Thread beenden.
    pub fn schnell_beenden(&self) {
        if let Some(l) = self.schnell() {
            if !l.ist_beendet() {
                l.beenden();
            }
        }
    }
}

/// Thread-CPU-Zeit in Mikrosekunden (für die Aufteilung der CPU auf die Städte).
pub fn thread_cpu_us() -> u64 {
    // SAFETY: clock_gettime schreibt nur in die übergebene Struktur.
    unsafe {
        let mut ts: libc::timespec = std::mem::zeroed();
        if libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut ts) != 0 {
            return 0;
        }
        (ts.tv_sec as u64) * 1_000_000 + (ts.tv_nsec as u64) / 1_000
    }
}

/// Takt aller Städte in einem Thread.
pub struct Takt {
    tickers: BTreeMap<u32, Ticker>,
    /// CPU-Zeit je Stadt (eigene Rechenzeit plus gleicher Anteil am Rest des Prozesses)
    cpu: BTreeMap<u32, u64>,
    last_proc: u64,
    last_threads: u64,
    last_save: i64,
    was_paused: bool,
    last_ping: i64,
    /// letzte Prüfung der automatischen Folgestadt
    last_folge: i64,
}

/// So oft prüft der Takt, ob eine Folgestadt automatisch entsteht (echte Zeit).
pub const FOLGE_PRUEFEN_MS: i64 = 5_000;

/// SSE-Nachricht zur Pause durch einen Speicherfehler.
pub fn pause_frame(fehler: Option<&str>) -> Bytes {
    json_frame(
        "pause",
        &json!({ "pausiert": fehler.is_some(), "fehler": fehler }),
    )
}

impl Takt {
    pub fn new(now_ms: i64, proc_cpu: u64) -> Self {
        Self {
            tickers: BTreeMap::new(),
            cpu: BTreeMap::new(),
            last_proc: proc_cpu,
            last_threads: 0,
            last_save: now_ms,
            was_paused: false,
            last_ping: now_ms,
            last_folge: now_ms,
        }
    }

    /// Pause bis zum nächsten Takt: die kürzeste aller Städte.
    pub fn sleep_ms(&self) -> u64 {
        self.tickers
            .values()
            .map(|t| t.tick_ms())
            .min()
            .unwrap_or(500)
    }

    /// Ein Takt für alle Städte. Liefert `true`, wenn jetzt gespeichert werden soll.
    pub fn run(
        &mut self,
        welt: &Welt,
        now: i64,
        proc_cpu: u64,
        wall_us: u64,
        thread_cpu: &dyn Fn() -> u64,
    ) -> bool {
        // im Schnelldurchlauf rechnet der Lauf die Städte selbst
        if welt.schnellmodus() {
            self.tickers.clear();
            self.cpu.clear();
            self.last_proc = proc_cpu;
            self.last_threads = 0;
            self.last_save = now;
            return false;
        }
        let staedte = welt.staedte();
        self.tickers
            .retain(|id, _| staedte.iter().any(|s| s.id == *id));
        self.cpu.retain(|id, _| staedte.iter().any(|s| s.id == *id));
        for s in &staedte {
            self.cpu.entry(s.id).or_insert(0);
            let cpu = self.cpu[&s.id];
            self.tickers
                .entry(s.id)
                .or_insert_with(|| Ticker::new(now, cpu, wall_us));
        }
        let pause = welt.speicherstand().pausiert;
        if let Some(fehler) = &pause {
            if !self.was_paused || now - self.last_ping > HEARTBEAT_MS {
                let frame = if self.was_paused {
                    Bytes::from_static(PING.as_bytes())
                } else {
                    pause_frame(Some(fehler))
                };
                for s in &staedte {
                    s.hub.send(frame.clone());
                    s.hub_v1.send(Bytes::from_static(PING.as_bytes()));
                }
                self.last_ping = now;
            }
            self.was_paused = true;
            self.last_proc = proc_cpu;
            self.last_threads = 0;
            return false;
        }
        if self.was_paused {
            self.was_paused = false;
            self.last_save = now;
            for s in &staedte {
                if let Some(t) = self.tickers.get_mut(&s.id) {
                    t.resync(now);
                }
                s.hub.send(pause_frame(None));
            }
        }
        // CPU des restlichen Prozesses (Webserver, Speichern) gleich verteilen
        let rest = proc_cpu
            .saturating_sub(self.last_proc)
            .saturating_sub(self.last_threads);
        let share = rest / staedte.len().max(1) as u64;
        self.last_proc = proc_cpu;
        let mut threads = 0;
        for s in &staedte {
            let Some(ticker) = self.tickers.get_mut(&s.id) else {
                continue;
            };
            let acc = self.cpu.entry(s.id).or_insert(0);
            *acc += share;
            let t0 = thread_cpu();
            ticker.v1 = s.hub_v1.clients() > 0;
            let mut sim = lock(&s.sim);
            let out = ticker.tick(&mut sim, now, *acc, wall_us);
            // unter der Sperre senden: neue Clients bekommen nichts doppelt
            for f in out.frames {
                s.hub.send(f);
            }
            for f in out.v1 {
                s.hub_v1.send(f);
            }
            drop(sim);
            let used = thread_cpu().saturating_sub(t0);
            *acc += used;
            threads += used;
        }
        self.last_threads = threads;
        if now - self.last_folge >= FOLGE_PRUEFEN_MS {
            self.last_folge = now;
            welt.folgestadt_automatisch();
        }
        if !staedte.is_empty() && now - self.last_save >= welt.einstellungen().intervall_ms() {
            self.last_save = now;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::testutil::cfg;

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("citysim-welt-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn welt(name: &str) -> Welt {
        let mut c = cfg(7);
        c.start_einwohner = 8;
        let ram = RamBereich {
            min_mb: 100.0,
            max_mb: 300.0,
        };
        let mut e = Einstellungen::vorgabe(&c, ram);
        for v in &mut e.vorlagen {
            v.einwohner = 50;
        }
        Welt::new(
            c,
            temp_dir(name),
            ram,
            e,
            Box::new(crate::sim::testutil::quiet_sim),
            Arc::new(|_| {}),
        )
    }

    fn gruende(w: &Welt, n: u32) {
        let mut e = w.einstellungen();
        e.start_staedte = n;
        w.set_einstellungen(e).unwrap();
        w.gruenden().unwrap();
    }

    const T0: i64 = 1_765_368_000_000;

    mod folge_name {
        use super::*;

        #[test]
        fn a_free_name_gets_the_prefix_once() {
            assert_eq!(folge_name("Rotfeld", &[]), "Neu-Rotfeld");
            assert_eq!(folge_name("Neu-Neu-Ahorn", &["Ahorn"]), "Neu-Ahorn");
        }

        #[test]
        fn a_taken_name_is_counted_with_roman_numerals() {
            let vergeben = ["Rotfeld", "Neu-Rotfeld"];
            assert_eq!(folge_name("Rotfeld", &vergeben), "Neu-Rotfeld II");
            assert_eq!(folge_name("Neu-Rotfeld", &vergeben), "Neu-Rotfeld II");
            let vergeben = ["Neu-Rotfeld", "Neu-Rotfeld II", "Neu-Rotfeld III"];
            assert_eq!(folge_name("Neu-Rotfeld II", &vergeben), "Neu-Rotfeld IV");
            assert_eq!(roemisch(14), "XIV");
            assert_eq!(roemisch(1999), "MCMXCIX");
        }
    }

    mod gruenden {
        use super::*;

        #[test]
        fn founds_the_start_cities_with_their_templates() {
            let w = welt("found");
            let mut e = w.einstellungen();
            e.vorlagen[1].name = "Zweite".into();
            e.vorlagen[1].wirtschaft = "kommunismus".into();
            w.set_einstellungen(e).unwrap();
            gruende(&w, 2);
            let infos = w.infos();
            assert_eq!(infos.len(), 2);
            assert_eq!((infos[0].id, infos[1].id), (1, 2));
            assert_eq!(infos[1].name, "Zweite");
            assert_eq!(infos[1].wirtschaft, "kommunismus");
            assert!(infos[0].einwohner >= 40);
            let a = lock(&w.stadt(Some(1)).unwrap().sim).seed;
            let b = lock(&w.stadt(Some(2)).unwrap().sim).seed;
            assert_ne!(a, b, "jede Stadt hat ihre eigene Karte");
        }

        #[test]
        fn refuses_while_cities_run() {
            let w = welt("found-twice");
            gruende(&w, 1);
            assert!(w.gruenden().is_err());
            assert_eq!(w.anzahl(), 1);
        }
    }

    mod apply_limits {
        use super::*;

        #[test]
        fn splits_cpu_and_population_between_cities() {
            let w = welt("limits");
            gruende(&w, 2);
            let e = w.einstellungen();
            for s in w.staedte() {
                let sim = lock(&s.sim);
                assert_eq!(sim.cfg.cpu_limit_prozent, e.cpu_prozent / 2.0);
                assert_eq!(sim.cfg.max_einwohner, e.max_einwohner_je_stadt());
            }
        }

        #[test]
        fn a_further_city_keeps_the_population_cap_of_the_others() {
            let w = welt("cap");
            gruende(&w, 1);
            let vorher = lock(&w.stadt(None).unwrap().sim).cfg.max_einwohner;
            let mut c = w.city_config(&w.einstellungen().vorlagen[1], 2);
            c.start_einwohner = 8;
            let mut sim = crate::sim::testutil::quiet_sim(c);
            sim.init(None);
            w.add(sim);
            for s in w.staedte() {
                assert_eq!(lock(&s.sim).cfg.max_einwohner, vorher);
            }
            assert_eq!(vorher, w.einstellungen().max_einwohner_je_stadt());
        }

        #[test]
        fn test_tempo_only_with_a_single_city() {
            let w = welt("tempo");
            gruende(&w, 1);
            {
                let s = w.stadt(None).unwrap();
                let mut sim = lock(&s.sim);
                assert!(sim.cfg.test_tempo);
                sim.set_tempo(100).unwrap();
            }
            let mut c = w.city_config(&w.einstellungen().vorlagen[1], 2);
            c.start_einwohner = 8;
            let mut sim = crate::sim::testutil::quiet_sim(c);
            sim.init(None);
            w.add(sim);
            for s in w.staedte() {
                let sim = lock(&s.sim);
                assert!(!sim.cfg.test_tempo);
                assert_eq!(sim.tempo, 1);
            }
        }
    }

    mod save {
        use super::*;

        #[test]
        fn saves_all_cities_in_one_file_and_restores_them() {
            let w = welt("save");
            gruende(&w, 2);
            let meta = w.save(T0).unwrap().unwrap();
            assert_eq!(meta.staedte.len(), 2);
            assert_eq!(w.speicherstand().letzte, Some(meta.clone()));
            w.clear();
            assert_eq!(w.anzahl(), 0);
            w.laden(&meta.datei, T0 + 1).unwrap();
            assert_eq!(w.anzahl(), 2);
            assert_eq!(w.infos()[1].name, "Weststadt");
            let neu = {
                let mut c = w.cfg.clone();
                c.start_einwohner = 8;
                let mut sim = crate::sim::testutil::quiet_sim(c);
                sim.init(None);
                w.add(sim).id
            };
            assert_eq!(neu, 3, "Nummern laufen nach dem Laden weiter");
        }

        #[test]
        fn failure_pauses_and_stops_further_attempts() {
            let w = welt("save-fail");
            gruende(&w, 1);
            // eine Datei an der Stelle des Ordners verhindert das Speichern
            std::fs::write(w.data_dir.join(storage::SAVE_DIR), b"x").unwrap();
            let err = w.save(T0).unwrap_err();
            assert!(err.contains("Speichern fehlgeschlagen"));
            assert!(w.pausiert());
            std::fs::remove_file(w.data_dir.join(storage::SAVE_DIR)).unwrap();
            w.save_if_running(T0 + 1);
            assert!(
                storage::list_saves(&w.data_dir).is_empty(),
                "kein neuer Versuch"
            );
            w.fortsetzen(T0 + 2).unwrap();
            assert!(!w.pausiert());
            assert_eq!(storage::list_saves(&w.data_dir).len(), 1);
        }

        #[test]
        fn nothing_to_save_without_cities() {
            let w = welt("save-empty");
            assert_eq!(w.save(T0).unwrap(), None);
            assert!(!w.gegruendet());
        }
    }

    mod neu_beginnen {
        use super::*;

        #[test]
        fn saves_then_stops_all_cities() {
            let w = welt("restart");
            gruende(&w, 1);
            w.neu_beginnen(T0).unwrap();
            assert_eq!(w.anzahl(), 0);
            assert_eq!(storage::list_saves(&w.data_dir).len(), 1);
            assert!(w.gegruendet(), "Kennwort bleibt nötig");
        }

        #[test]
        fn can_found_again_afterwards() {
            let w = welt("restart-found");
            gruende(&w, 1);
            w.neu_beginnen(T0).unwrap();
            w.gruenden().unwrap();
            assert_eq!(w.anzahl(), 1);
        }
    }

    mod takt {
        use super::*;

        #[test]
        fn advances_every_city_and_asks_to_save_after_the_interval() {
            let w = welt("takt");
            gruende(&w, 2);
            let mut t = Takt::new(0, 0);
            assert!(!t.run(&w, 0, 0, 0, &|| 0));
            assert!(!t.run(&w, 30_000, 0, 0, &|| 0));
            for s in w.staedte() {
                assert!(lock(&s.sim).sim_ms > 0.0);
            }
            let interval = w.einstellungen().intervall_ms();
            assert!(t.run(&w, interval, 0, 0, &|| 0));
            assert!(!t.run(&w, interval + 500, 0, 0, &|| 0));
        }

        #[test]
        fn pause_freezes_time_and_resume_does_not_catch_up() {
            let w = welt("takt-pause");
            gruende(&w, 1);
            let mut t = Takt::new(0, 0);
            t.run(&w, 0, 0, 0, &|| 0);
            guard(&w.speicher).pausiert = Some("Platte voll".into());
            let s = w.stadt(None).unwrap();
            let before = lock(&s.sim).sim_ms;
            assert!(!t.run(&w, 10_000, 0, 0, &|| 0));
            assert_eq!(lock(&s.sim).sim_ms, before, "Pause hält die Zeit an");
            guard(&w.speicher).pausiert = None;
            t.run(&w, 40_000, 0, 0, &|| 0);
            t.run(&w, 40_500, 0, 0, &|| 0);
            let rate = lock(&s.sim).rate();
            let diff = lock(&s.sim).sim_ms - before;
            assert!(
                diff <= 500.0 * rate + 1e-6,
                "nur die Zeit nach der Pause: {diff}"
            );
        }

        #[test]
        fn cpu_time_is_split_between_cities() {
            let w = welt("takt-cpu");
            gruende(&w, 2);
            let mut t = Takt::new(0, 0);
            let clock = std::cell::Cell::new(0u64);
            let fake = || {
                clock.set(clock.get() + 1_000);
                clock.get()
            };
            t.run(&w, 0, 0, 0, &fake);
            t.run(&w, 500, 10_000, 500_000, &fake);
            // je Stadt 1.000 µs eigener Takt pro Runde; Rest 10.000 − 2.000 geteilt
            assert_eq!(t.cpu[&1], 1_000 + 4_000 + 1_000);
            assert_eq!(t.cpu[&2], t.cpu[&1]);
        }
    }

    mod folgestadt {
        use super::*;

        /// Lässt Haushalte der Stadt auswandern, bis mindestens `wanted` reisen.
        fn send_off(w: &Welt, id: u32, wanted: usize) -> usize {
            let s = w.stadt(Some(id)).unwrap();
            let mut sim = lock(&s.sim);
            let ids: Vec<u32> = sim.residents.keys().copied().collect();
            for rid in ids {
                if sim.life.reisende.len() >= wanted {
                    break;
                }
                if sim.residents.contains_key(&rid) {
                    let hh = sim.household(rid);
                    sim.emigrate(&hh);
                }
            }
            sim.life.reisende.len()
        }

        /// Zwei Städte, die zweite mit Kommunismus und den meisten Reisenden.
        fn ready(name: &str) -> (Welt, usize) {
            let w = welt(name);
            let mut e = w.einstellungen();
            e.vorlagen[1].name = "Rotfeld".into();
            e.vorlagen[1].wirtschaft = "kommunismus".into();
            w.set_einstellungen(e).unwrap();
            gruende(&w, 2);
            let a = send_off(&w, 1, 15);
            let b = send_off(&w, 2, 36);
            (w, a + b)
        }

        #[test]
        fn none_while_nobody_travels() {
            let w = welt("folge-none");
            gruende(&w, 1);
            assert!(w.folgestadt().is_none());
            assert!(w.folgestadt_gruenden(FolgeWahl::default()).is_err());
        }

        #[test]
        fn waits_for_enough_travellers() {
            let w = welt("folge-wait");
            gruende(&w, 2);
            let n = send_off(&w, 1, 10);
            let f = w.folgestadt().unwrap();
            assert_eq!(f.reisende, n);
            assert!(!f.bereit);
            assert!(f.grund.unwrap().contains("50"));
            assert_eq!(f.herkunft.len(), 1);
            assert!(w.folgestadt_gruenden(FolgeWahl::default()).is_err());
            assert_eq!(w.anzahl(), 2);
        }

        #[test]
        fn proposal_follows_the_travellers() {
            let (w, n) = ready("folge-proposal");
            assert!(n >= FOLGESTADT_AB);
            let f = w.folgestadt().unwrap();
            assert!(f.bereit, "{:?}", f.grund);
            assert_eq!(f.herkunft.len(), 2);
            assert_eq!(f.vorschlag.name, "Neu-Rotfeld");
            assert_eq!(f.vorschlag.wirtschaft, "kommunismus");
            assert_eq!(f.vorschlag.steuer % 5, 0);
            assert_ne!(f.vorschlag.richtung, "");
        }

        #[test]
        fn founds_a_new_city_with_all_travellers() {
            let (w, n) = ready("folge-found");
            let id = w.folgestadt_gruenden(FolgeWahl::default()).unwrap();
            assert_eq!(id, 3);
            assert_eq!(w.anzahl(), 3);
            for s in w.staedte().iter().take(2) {
                assert!(lock(&s.sim).life.reisende.is_empty());
            }
            let neu = w.stadt(Some(3)).unwrap();
            let sim = lock(&neu.sim);
            assert_eq!(sim.residents.len(), n);
            assert_eq!(sim.cfg.stadt_name, "Neu-Rotfeld");
            assert_eq!(sim.economy.system.key(), "kommunismus");
            drop(sim);
            assert!(w.folgestadt().is_none());
        }

        #[test]
        fn choice_overrides_name_and_rounds_the_tax() {
            let (w, _) = ready("folge-choice");
            let wahl = FolgeWahl {
                name: Some("  Hafen  ".into()),
                wirtschaft: Some("kapitalismus".into()),
                bloecke: Some(99),
                steuer: Some(23),
                forschungswahl: None,
            };
            let id = w.folgestadt_gruenden(wahl).unwrap();
            let s = w.stadt(Some(id)).unwrap();
            let sim = lock(&s.sim);
            assert_eq!(sim.cfg.stadt_name, "Hafen");
            assert_eq!(sim.economy.system.key(), "kapitalismus");
            assert_eq!(sim.cfg.stadt_bloecke, 16);
            assert!((sim.income_tax() - 0.25).abs() < 1e-9);
        }

        #[test]
        fn fifty_travellers_found_without_confirmation_when_switched_on() {
            let (w, n) = ready("folge-auto");
            assert!(n >= FOLGESTADT_AB);
            assert_eq!(w.folgestadt_automatisch(), None, "Standard: bestätigen");
            assert_eq!(w.anzahl(), 2);
            let mut e = w.einstellungen();
            e.folgestaedte_automatisch = true;
            w.set_einstellungen(e).unwrap();
            assert_eq!(w.folgestadt_automatisch(), Some(3));
            assert_eq!(w.anzahl(), 3);
            assert!(w.folgestadt().is_none());
        }

        #[test]
        fn automatic_founding_waits_for_fifty() {
            let w = welt("folge-auto-wait");
            let mut e = w.einstellungen();
            e.folgestaedte_automatisch = true;
            w.set_einstellungen(e).unwrap();
            gruende(&w, 2);
            send_off(&w, 1, 10);
            assert_eq!(w.folgestadt_automatisch(), None);
            assert_eq!(w.anzahl(), 2);
        }

        #[test]
        fn takes_the_research_choice_of_most_origin_cities() {
            let w = welt("folge-wahl");
            let mut e = w.einstellungen();
            for v in &mut e.vorlagen {
                v.forschungswahl = "einwohner".into();
            }
            w.set_einstellungen(e).unwrap();
            gruende(&w, 2);
            send_off(&w, 1, 30);
            send_off(&w, 2, 30);
            let f = w.folgestadt().unwrap();
            assert_eq!(f.vorschlag.forschungswahl, "einwohner");
            let id = w.folgestadt_gruenden(FolgeWahl::default()).unwrap();
            let s = w.stadt(Some(id)).unwrap();
            assert_eq!(lock(&s.sim).forschungswahl(), Forschungswahl::Einwohner);
        }

        #[test]
        fn the_city_cap_blocks_it() {
            let (w, _) = ready("folge-cap");
            let mut e = w.einstellungen();
            e.max_staedte = 2;
            w.set_einstellungen(e).unwrap();
            let f = w.folgestadt().unwrap();
            assert!(!f.bereit);
            assert!(f.grund.unwrap().contains("Obergrenze"));
            assert!(w.folgestadt_gruenden(FolgeWahl::default()).is_err());
            assert_eq!(w.anzahl(), 2);
        }

        #[test]
        fn emigration_stops_at_the_city_cap() {
            let w = welt("folge-auswandern");
            gruende(&w, 2);
            assert!(lock(&w.stadt(Some(1)).unwrap().sim).cfg.auswandern);
            let mut e = w.einstellungen();
            e.max_staedte = 2;
            w.set_einstellungen(e).unwrap();
            for s in w.staedte() {
                assert!(!lock(&s.sim).cfg.auswandern);
            }
            assert_eq!(send_off(&w, 1, 5), 0);
        }
    }
}
