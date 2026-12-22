//! Wirtschaft (Baustein B6, Spezifikation „Wirtschaftsansicht und Wirtschaftssysteme“).
//!
//! Einmal am Tag rechnet die Stadt ab: Betriebe erzeugen Waren und Werte, Einwohner
//! bekommen Lohn, Rente, Unterstützung oder Grundeinkommen, Eigentümer Gewinne und
//! Mieten, die Stadtkasse nimmt Steuern oder Abgaben ein und bezahlt öffentlichen
//! Dienst, Sozialleistungen, Infrastruktur und Bauten. Daraus entstehen die
//! 12 Kennzahlen der Wirtschaftsansicht.
//!
//! Das Wirtschaftssystem wird beim Gründen der Stadt gewählt (`WIRTSCHAFT`) und
//! lässt sich danach nicht mehr wechseln (Rückfrage 2). Einzige Ausnahme ist die
//! Anarchie (B11, Rückfrage R1): Sie kann per Versammlung oder Machtergreifung in ein
//! anderes System übergehen, nie zurück (`anarchy`). Es legt nur die Regeln fest:
//! Löhne, wer Gewinne und Mieten bekommt, wie die Stadt sich finanziert und wann
//! eine neue Fabrik entsteht (Rückfrage 8).

use super::catalog;
use super::model::{Building, BuildingKind, Kat, Phase, Resident};
use super::supply::FARM;
use super::tech::Ziel;
use super::Simulation;
use crate::config::DAY;
use crate::util::{clamp, r1, round};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Wirtschaftssystem einer Stadt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum System {
    #[default]
    Kapitalismus,
    Planwirtschaft,
    Kommunismus,
    /// Grundeinkommen mit Bedarfsbau („Bedarfswirtschaft“)
    Grundeinkommen,
    /// Keine Stadtregierung, kein Geld, freiwillige Arbeit in Kollektiven (B11)
    Anarchie,
}

pub const SYSTEME: [System; 5] = [
    System::Kapitalismus,
    System::Planwirtschaft,
    System::Kommunismus,
    System::Grundeinkommen,
    System::Anarchie,
];

impl System {
    pub fn name(self) -> &'static str {
        match self {
            System::Kapitalismus => "Kapitalismus",
            System::Planwirtschaft => "Planwirtschaft",
            System::Kommunismus => "Kommunismus",
            System::Grundeinkommen => "Grundeinkommen mit Bedarfsbau",
            System::Anarchie => "Anarchie",
        }
    }

    /// Schlüssel wie in `WIRTSCHAFT` und im Spielstand.
    pub fn key(self) -> &'static str {
        match self {
            System::Kapitalismus => "kapitalismus",
            System::Planwirtschaft => "planwirtschaft",
            System::Kommunismus => "kommunismus",
            System::Grundeinkommen => "grundeinkommen",
            System::Anarchie => "anarchie",
        }
    }

    /// Einstellung `WIRTSCHAFT`; unbekannte Werte ergeben `None`.
    pub fn parse(text: &str) -> Option<System> {
        match text.trim().to_lowercase().as_str() {
            "kapitalismus" => Some(System::Kapitalismus),
            "planwirtschaft" | "plan" => Some(System::Planwirtschaft),
            "kommunismus" => Some(System::Kommunismus),
            "grundeinkommen" | "bge" | "bedarfswirtschaft" => Some(System::Grundeinkommen),
            "anarchie" => Some(System::Anarchie),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------- Startannahmen
/// Stadtkasse bei der Gründung (Taler).
pub const START_KASSE: f64 = 50_000.0;
/// Wertschöpfung eines Arbeitstags bei normaler Leistung (Taler, Preisniveau 1).
pub const WERT_JE_ARBEITSTAG: f64 = 150.0;
/// Ausbringung eines Arbeitstags (Einheiten).
pub const EINHEITEN_JE_ARBEITSTAG: f64 = 2.4;
/// Warenbedarf je Tag: Erwachsene 1 Einheit, Kinder und Schüler 0,6.
pub const BEDARF_KIND: f64 = 0.6;
/// Kommunismus: dieser Anteil der Wertschöpfung wird nach Bedarf zugeteilt
/// (Rechengröße in Talern), der Rest trägt Infrastruktur, Unterhalt und Bau.
pub const ZUTEILUNG_ANTEIL: f64 = 0.84;
/// Infrastruktur (Straßen, Bahn, Verwaltung) je Einwohner und Tag.
pub const INFRASTRUKTUR: f64 = 5.0;
/// Unterhalt städtischer Gebäude je Tag (Anteil der Baukosten).
pub const UNTERHALT: f64 = 0.002;
/// Ersatzbau kostet diesen Anteil der Baukosten.
pub const ERSATZ_ANTEIL: f64 = 0.6;
/// Gebäudezustand: −1 je Tag, Ersatz ab 20 (Rückfrage 6).
pub const ZUSTAND_ERSATZ: u8 = 20;
/// Planperiode der Planwirtschaft in Tagen.
pub const PLAN_TAGE: i64 = 7;
/// Periode des Konjunkturzyklus im Kapitalismus (Tage).
pub const KONJUNKTUR_TAGE: f64 = 60.0;
/// Kapitalismus: neue Fabriken erst, wenn so viele Erwerbsfähige Arbeit suchen (%).
pub const INVESTITION_AB_ALQ: f64 = 5.0;
/// Eigentümer von Betrieben und Mietshäusern: Ehrgeiz ab diesem Wert.
pub const EIGENTUEMER_AB: u8 = 80;
/// Grundeinkommen: Abgabe der privaten Betriebe auf ihre Wertschöpfung.
pub const BGE_ABGABE: f64 = 0.45;
/// Grundeinkommen je Erwachsenem und Tag zu Beginn und seine Grenzen (Taler,
/// Preisniveau 1). Die Höhe folgt dem Haushalt: Überschuss hebt es, Defizit senkt es.
pub const BGE_START: f64 = 40.0;
pub const BGE_MIN: f64 = 20.0;
pub const BGE_MAX: f64 = 60.0;
/// Im Grundeinkommen arbeitet nicht, wer ein Beschäftigungsbedürfnis unter diesem Wert hat.
pub const FREIWILLIG_UNTER: u8 = 22;
/// Miete je Haushalt und Tag nach Wohnstufe (Einfamilienhaus, Mehrfamilienhaus, Hochhaus).
pub const MIETE: [f64; 3] = [24.0, 20.0, 16.0];

/// Branchen, die Waren für die Einwohner erzeugen.
const WAREN_BRANCHEN: [&str; 6] = [
    "Metall",
    "Maschinenbau",
    "Chemie",
    "Textil",
    "Lebensmittel",
    "Logistik",
];
/// Branchen, deren Stellen ein Studium voraussetzen (offene Stellen nach Qualifikation).
const STUDIUM_BRANCHEN: [&str; 4] = ["Forschung", "Bildung", "Gesundheit", "Verwaltung"];
/// Versorgungsbauten, die der Stadt gehören (Stadtwerke und ähnliche).
const STADTWERKE: [&str; 5] = [
    "stadtwerke",
    "klaerwerk",
    "recyclingzentrum",
    "luftreinigungsturm",
    "reservekraftwerk",
];

/// Wertfaktor je Branche.
pub fn wertfaktor(branche: &str) -> f64 {
    match branche {
        "Maschinenbau" => 1.2,
        "Chemie" => 1.15,
        "Energie" => 1.1,
        "Metall" => 1.0,
        "Logistik" => 0.9,
        "Lebensmittel" => 0.85,
        "Textil" => 0.8,
        "Lager" => 0.8,
        _ => 0.7, // Landwirtschaft
    }
}

/// Leistung nach Beschäftigungsbedürfnis: faul 60 %, durchschnittlich 100 %,
/// fleißig 130 % (Rückfrage 7, in allen Systemen gleich).
pub fn leistung(beschaeftigung: u8) -> f64 {
    if beschaeftigung < 34 {
        0.6
    } else if beschaeftigung < 67 {
        1.0
    } else {
        1.3
    }
}

/// Gini-Koeffizient (0 = alle gleich, 1 = einer hat alles).
pub fn gini(values: &[f64]) -> f64 {
    let mut v: Vec<f64> = values.iter().copied().filter(|x| *x >= 0.0).collect();
    let n = v.len();
    let sum: f64 = v.iter().sum();
    if n < 2 || sum <= 0.0 {
        return 0.0;
    }
    v.sort_by(f64::total_cmp);
    let weighted: f64 = v
        .iter()
        .enumerate()
        .map(|(i, x)| (i as f64 + 1.0) * x)
        .sum();
    (2.0 * weighted / (n as f64 * sum) - (n as f64 + 1.0) / n as f64).max(0.0)
}

/// Anteil am Gesamteinkommen je Fünftel (ärmstes zuerst), in %.
pub fn quintile(values: &[f64]) -> [f64; 5] {
    let mut v: Vec<f64> = values.to_vec();
    v.sort_by(f64::total_cmp);
    let sum: f64 = v.iter().sum();
    let mut out = [0.0; 5];
    if v.is_empty() || sum <= 0.0 {
        return out;
    }
    let n = v.len();
    for (i, x) in v.iter().enumerate() {
        out[(i * 5 / n).min(4)] += x;
    }
    out.map(|x| r1(x / sum * 100.0))
}

fn median(values: &mut [f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}

/// fester Streuwert je Person (für Teilzeit und Homeoffice), 0 ≤ x < 1
pub fn streu(id: u32, salz: u32) -> f64 {
    let h = (id ^ salz.wrapping_mul(0x9E37_79B9)).wrapping_mul(2_654_435_761);
    f64::from(h >> 8) / f64::from(1u32 << 24)
}

// ---------------------------------------------------------------- Zustand
/// Planwirtschaft: Plan der laufenden Periode.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    /// Tag, an dem der nächste Plan aufgestellt wird
    pub naechster: i64,
    /// Soll an Waren je Tag (Einheiten)
    pub ziel: f64,
    /// Erfüllung am letzten Tag in %
    pub erfuellung: f64,
}

/// Bautätigkeit seit dem letzten Tagesabschluss.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Bau {
    pub neu: u32,
    pub ersetzt: u32,
    pub verbessert: u32,
    /// Baukosten, die heute die Stadt trägt
    pub kosten: f64,
}

/// Versorgungsgrad je Bereich in %.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Versorgungsgrad {
    pub wohnen: f64,
    pub waren: f64,
    pub schule: f64,
    pub arzt: f64,
    pub gesamt: f64,
}

impl Default for Versorgungsgrad {
    /// noch nicht gerechnet: voll versorgt
    fn default() -> Self {
        Self {
            wohnen: 100.0,
            waren: 100.0,
            schule: 100.0,
            arzt: 100.0,
            gesamt: 100.0,
        }
    }
}

/// Die 12 Kennzahlen der Wirtschaftsansicht (ein Tag).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Kennzahlen {
    // Leistung
    pub bip: f64,
    /// Einheiten je Tag und Branche (nur im aktuellen Stand, nicht im Verlauf)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub produktion: Option<BTreeMap<String, f64>>,
    pub versorgung: Versorgungsgrad,
    // Arbeit
    pub arbeitslosenquote: f64,
    pub offene_stellen: u32,
    pub stellen_ausbildung: u32,
    pub stellen_studium: u32,
    // Einkommen
    pub einkommen: f64,
    pub gini: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fuenftel: Option<[f64; 5]>,
    /// % pro Jahr; `None` = entfällt (Kommunismus)
    pub inflation: Option<f64>,
    pub preisniveau: f64,
    // Staat
    /// % des Stadtprodukts; `None` = entfällt (Kommunismus)
    pub abgabenquote: Option<f64>,
    pub einnahmen: f64,
    pub ausgaben: f64,
    pub saldo: f64,
    pub kasse: f64,
    // Bauen
    pub bau_neu: u32,
    pub bau_ersetzt: u32,
    pub bau_verbessert: u32,
    pub leerstand_wohnen: f64,
    pub leerstand_stellen: f64,
    // Wohlbefinden
    pub zufriedenheit: f64,
    // je System
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planerfuellung: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub konjunktur: Option<f64>,
    /// Grundeinkommen je Erwachsenem und Tag (Taler, nur im Grundeinkommen)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grundeinkommen: Option<f64>,
    /// Zusammenhalt 0–100 (Leitwert der Anarchie)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zusammenhalt: Option<f64>,
    /// Anarchie: % der Erwerbsfähigen, die freiwillig nicht arbeiten
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub freiwillig_ohne_arbeit: Option<f64>,
}

impl Kennzahlen {
    /// Fassung für den Verlauf: ohne Branchen und Fünftel.
    pub fn fuer_verlauf(&self) -> Kennzahlen {
        Kennzahlen {
            produktion: None,
            fuenftel: None,
            ..self.clone()
        }
    }
}

/// Wirtschaft einer Stadt (im Spielstand unter `wirtschaft`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Economy {
    pub system: System,
    pub kasse: f64,
    pub preisniveau: f64,
    /// Gebäudezustand 0–100 je Gebäude
    #[serde(default)]
    pub zustand: BTreeMap<u32, u8>,
    #[serde(default)]
    pub plan: Plan,
    #[serde(default)]
    pub bau: Bau,
    /// Median des Haushaltseinkommens je Kopf (für die Zufriedenheit)
    #[serde(default)]
    pub median: f64,
    #[serde(default)]
    pub kennzahlen: Kennzahlen,
    /// Planwirtschaft: am Plantag darf für Arbeitsuchende gebaut werden
    #[serde(skip)]
    pub plan_bau: bool,
    /// Grundeinkommen je Erwachsenem und Tag bei Preisniveau 1 (Kinder die Hälfte)
    #[serde(default = "bge_start")]
    pub grundeinkommen: f64,
    /// Während der Gründung entstehen Fabriken für alle Startbewohner
    #[serde(skip)]
    pub gruendung: bool,
    /// Stand der Anarchie (Zusammenhalt, Ordnungsfrage), nur in der Anarchie
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anarchie: Option<super::anarchy::Anarchie>,
}

fn bge_start() -> f64 {
    BGE_START
}

impl Default for Economy {
    fn default() -> Self {
        Self::new(System::default())
    }
}

impl Economy {
    pub fn new(system: System) -> Self {
        Self {
            system,
            kasse: START_KASSE,
            preisniveau: 1.0,
            zustand: BTreeMap::new(),
            plan: Plan::default(),
            bau: Bau::default(),
            median: 0.0,
            kennzahlen: Kennzahlen::default(),
            plan_bau: false,
            grundeinkommen: BGE_START,
            gruendung: false,
            anarchie: (system == System::Anarchie).then(super::anarchy::Anarchie::new),
        }
    }
}

/// Wer ein Gebäude bezahlt und wem es gehört.
fn gehoert_stadt(system: System, b: &Building) -> bool {
    match system {
        // Anarchie: Betriebe gehören den Kollektiven, gerechnet wie Gemeingut
        System::Kommunismus | System::Anarchie => true,
        // Privat bleiben nur Einfamilienhäuser
        System::Planwirtschaft => !(b.kind == BuildingKind::Wohnen && b.level <= 1),
        System::Kapitalismus | System::Grundeinkommen => {
            b.kind == BuildingKind::Oeffentlich || STADTWERKE.contains(&b.key.as_str())
        }
    }
}

/// Anteil der Baukosten, den die Stadt trägt.
fn stadt_zahlt(system: System, b: &Building) -> f64 {
    if gehoert_stadt(system, b) {
        1.0
    } else if system == System::Grundeinkommen && b.kind == BuildingKind::Wohnen {
        0.5 // Wohnhäuser gemischt
    } else {
        0.0
    }
}

fn baukosten(key: &str) -> f64 {
    catalog::get(key)
        .and_then(|t| t.baukosten)
        .map_or(0.0, f64::from)
}

/// Erzeugt der Betrieb Waren oder Werte (Fabriken, Höfe, Lager)?
fn produziert(b: &Building) -> bool {
    b.kind == BuildingKind::Industrie || b.key == FARM || b.key == "lager"
}

impl Simulation {
    // ------------------------------------------------------------ Einstieg
    /// Neue Wirtschaft beim Gründen: Kasse, Preisniveau 1, Zustand aller Gebäude.
    pub(crate) fn start_economy(&mut self) {
        self.economy = Economy::new(self.cfg.wirtschaft);
        self.init_condition();
        self.economy.kennzahlen = self.settle(false);
    }

    /// Gebäude ohne Zustand (Gründung, ältere Spielstände) bekommen 40–100,
    /// damit nicht alle am selben Tag ersetzt werden.
    pub(crate) fn init_condition(&mut self) {
        let ids: Vec<u32> = self.buildings.keys().copied().collect();
        for id in ids {
            self.economy
                .zustand
                .entry(id)
                .or_insert_with(|| 40 + (streu(id, 7) * 61.0) as u8);
        }
    }

    /// Faktor auf die Forschung je System (Kapitalismus: Innovation, Plan: weniger).
    pub fn research_factor(&self) -> f64 {
        let sys = match self.economy.system {
            System::Kapitalismus => 1.15,
            // Anarchie: keine Finanzierung, dafür freie Themenwahl
            System::Planwirtschaft | System::Anarchie => 0.9,
            _ => 1.0,
        };
        sys * self.cut_research_factor()
    }

    /// Faktor auf die Emission je System (Kapitalismus ohne Regulierung, Bedarfsbau sparsam).
    pub fn system_emission_factor(&self) -> f64 {
        let sys = match self.economy.system {
            System::Kapitalismus => 1.1,
            System::Grundeinkommen => 0.9,
            _ => 1.0,
        };
        sys * self.regulation_emission_factor()
    }

    /// Konjunktur im Kapitalismus (−1 bis 1), sonst 0.
    pub fn konjunktur(&self) -> f64 {
        if self.economy.system != System::Kapitalismus {
            return 0.0;
        }
        let tag = self.sim_ms / DAY + f64::from(self.seed % 60);
        (tag / KONJUNKTUR_TAGE * std::f64::consts::TAU).sin()
    }

    /// Faktor auf die Fabrikstellen (Konjunktur ±10 %).
    pub fn job_factor(&self) -> f64 {
        1.0 + 0.1 * self.konjunktur()
    }

    /// Darf für Arbeitsuchende eine neue Fabrik entstehen? (Rückfrage 8)
    pub fn factory_for_jobs(&self) -> bool {
        if self.economy.gruendung {
            return true;
        }
        match self.economy.system {
            // Investoren bauen nur im Aufschwung und erst, wenn genug Arbeitsuchende da sind
            System::Kapitalismus => {
                self.konjunktur() >= 0.0
                    && self.economy.kennzahlen.arbeitslosenquote >= INVESTITION_AB_ALQ
            }
            // nur am Plantag
            System::Planwirtschaft => self.economy.plan_bau,
            System::Kommunismus => true,
            // Fabriken nur bei Warenmangel (siehe `bedarfsbau`); in der Anarchie, wenn
            // Freiwillige Waren vermissen
            System::Grundeinkommen | System::Anarchie => false,
        }
    }

    /// Sucht diese Person Arbeit? Im Grundeinkommen und in der Anarchie arbeiten
    /// manche freiwillig nicht.
    pub fn wants_job(&self, r: &Resident) -> bool {
        !matches!(
            self.economy.system,
            System::Grundeinkommen | System::Anarchie
        ) || self.traits(r).beschaeftigung >= FREIWILLIG_UNTER
    }

    /// Arbeitet in Teilzeit (Forschung „BGE“: 10 %).
    pub fn teilzeit(&self, r: &Resident) -> bool {
        streu(r.id, 3) < self.effect(Ziel::Teilzeit)
    }

    /// Büroberufe in Fabriken im Homeoffice (Computer, Internet): je Stufe ein Fünftel
    /// des Anteils, weil etwa jede fünfte Stelle einer Fabrik im Büro ist.
    pub fn factory_homeoffice(&self, r: &Resident, job: &Building) -> bool {
        job.kind == BuildingKind::Industrie
            && streu(r.id, 5) < 0.2 * self.effect(Ziel::Homeoffice).min(1.0)
    }

    // ------------------------------------------------------------ Bauen
    /// Neues Gebäude: zählt für die Bauleistung, die Stadt zahlt ihren Anteil.
    pub(crate) fn note_new_building(&mut self, id: u32) {
        let Some(b) = self.buildings.get(&id) else {
            return;
        };
        let kosten = baukosten(&b.key) * stadt_zahlt(self.economy.system, b);
        self.economy.bau.neu += 1;
        self.economy.bau.kosten += kosten * self.economy.preisniveau;
        self.economy.zustand.insert(id, 100);
    }

    /// Aufstockung: kostet den Unterschied der Baukosten.
    pub(crate) fn note_upgrade(&mut self, id: u32, alt: &str) {
        let Some(b) = self.buildings.get(&id) else {
            return;
        };
        let kosten =
            (baukosten(&b.key) - baukosten(alt)).max(0.0) * stadt_zahlt(self.economy.system, b);
        self.economy.bau.verbessert += 1;
        self.economy.bau.kosten += kosten * self.economy.preisniveau;
        self.economy.zustand.insert(id, 100);
    }

    /// Gebäude altern um 1 Punkt am Tag; ab Zustand 20 werden sie am selben Ort ersetzt.
    pub(crate) fn age_buildings(&mut self) {
        let ids: Vec<u32> = self.buildings.keys().copied().collect();
        self.economy
            .zustand
            .retain(|id, _| self.buildings.contains_key(id));
        for id in ids {
            let z = self.economy.zustand.entry(id).or_insert(100);
            *z = z.saturating_sub(1);
            if *z > ZUSTAND_ERSATZ {
                continue;
            }
            *z = 100;
            let b = &self.buildings[&id];
            let kosten = baukosten(&b.key) * ERSATZ_ANTEIL * stadt_zahlt(self.economy.system, b);
            self.economy.bau.ersetzt += 1;
            self.economy.bau.kosten += kosten * self.economy.preisniveau;
            if let Some(b) = self.buildings.get_mut(&id) {
                b.umgebaut = Some(self.sim_ms);
            }
        }
    }

    /// Grundeinkommen: neue Fabrik nur, wenn Waren fehlen (Rückfrage 8).
    fn bedarfsbau(&mut self, waren: f64) {
        if waren >= 0.98 {
            return;
        }
        // nur bauen, wenn die Warenbetriebe besetzt sind (sonst fehlen Leute, keine Fabriken)
        let (stellen, frei) = self
            .buildings
            .values()
            .filter(|b| {
                b.branche
                    .as_deref()
                    .is_some_and(|x| WAREN_BRANCHEN.contains(&x))
            })
            .fold((0usize, 0usize), |(s, f), b| {
                (
                    s + b.jobs as usize,
                    f + (b.jobs as usize).saturating_sub(b.arbeiter.len()),
                )
            });
        if stellen > 0 && frei * 20 > stellen {
            return;
        }
        let branchen: Vec<(&str, f64)> = WAREN_BRANCHEN.iter().map(|b| (*b, 1.0)).collect();
        let Some(branche) = self.rng.weighted(&branchen) else {
            return;
        };
        let Some(d) = self.factory_district() else {
            return;
        };
        if self.build_factory_of(d, Some(branche)).is_some() {
            self.hire_unemployed();
        }
    }

    /// Arbeitsuchende versuchen es noch einmal (nach Plan oder Neubau).
    fn hire_unemployed(&mut self) {
        let seekers: Vec<u32> = self
            .residents
            .values()
            .filter(|r| self.phase(r).works() && r.job.is_none() && r.home.is_some())
            .map(|r| r.id)
            .collect();
        for rid in seekers {
            self.find_job(rid);
        }
    }

    /// Planwirtschaft: alle 7 Tage neuer Plan. Das Soll schätzt den Bedarf; die
    /// Schätzung ist umso genauer, je besser das Rathaus besetzt ist.
    fn plan_day(&mut self, bedarf: f64) {
        let tag = self.day_index();
        if tag < self.economy.plan.naechster && self.economy.plan.ziel > 0.0 {
            return;
        }
        let q = self.plan_quality();
        let e = 0.02 + 0.15 * (1.0 - q);
        let fehler = self.rng.range(-e, e);
        self.economy.plan.ziel = (bedarf * (1.05 + fehler)).max(1.0);
        self.economy.plan.naechster = tag + PLAN_TAGE;
        // Wer Arbeit sucht, bekommt sie jetzt (der Plan sieht neue Betriebe vor),
        // und für die Berufsanfänger der Planperiode entstehen Stellen im Voraus
        self.economy.plan_bau = true;
        self.hire_unemployed();
        self.economy.plan_bau = false;
        self.plan_reserve();
        self.push_news(
            Kat::Wirtschaft,
            format!(
                "Neuer Plan für {PLAN_TAGE} Tage: {} Einheiten Waren am Tag",
                round(self.economy.plan.ziel)
            ),
        );
    }

    /// Plan-Reserve: so viele neue Fabrikstellen, wie in der nächsten Planperiode
    /// Menschen ins Arbeitsleben kommen und keine freie Stelle vorfinden würden.
    pub(crate) fn plan_reserve(&mut self) -> usize {
        let tage = PLAN_TAGE as f64;
        let anfaenger = self
            .residents
            .values()
            .filter(|r| !self.phase(r).works() && self.phase_at(r, self.age_days(r) + tage).works())
            .count();
        let mut frei: usize = self
            .buildings
            .values()
            .filter(|b| b.kind != BuildingKind::Wohnen && b.key != FARM)
            .map(|b| (b.jobs as usize).saturating_sub(b.arbeiter.len()))
            .sum();
        let mut neu = 0;
        while frei < anfaenger {
            let Some(id) = self.build_factory_for_jobs() else {
                break;
            };
            frei += self.buildings[&id].jobs as usize;
            neu += 1;
        }
        neu
    }

    /// Planungsqualität 0–1: besetzte Stellen im Rathaus, Akademiker zählen mehr.
    pub fn plan_quality(&self) -> f64 {
        let Some(rh) = self
            .buildings
            .values()
            .find(|b| b.key == super::life::RATHAUS)
        else {
            return 0.3;
        };
        let n = rh.arbeiter.len() as f64;
        if n == 0.0 {
            return 0.3;
        }
        let akad = rh
            .arbeiter
            .iter()
            .filter(|id| self.residents.get(id).is_some_and(|r| r.studium))
            .count() as f64;
        clamp(n / f64::from(rh.jobs.max(1)), 0.0, 1.0) * (0.6 + 0.4 * akad / n)
    }

    // ------------------------------------------------------------ Einkommen
    /// Tageslohn ohne Preisniveau; `None` = kein Lohn (Kommunismus).
    fn lohn(&self, r: &Resident) -> f64 {
        let sys = self.economy.system;
        let phase = self.phase(r);
        let tr = self.traits(r);
        let karriere = clamp(
            (self.age_days(r) - self.career_start_days(r)) * 0.01,
            0.0,
            0.6,
        );
        let akad = r.studium;
        let mut lohn = match sys {
            System::Kommunismus | System::Anarchie => 0.0,
            System::Kapitalismus => {
                if phase == Phase::Ausbildung {
                    25.0
                } else {
                    let base = if akad { 95.0 } else { 60.0 };
                    base * (1.0 + karriere)
                        * (0.8 + 0.4 * f64::from(tr.begabung) / 100.0)
                        * (1.0 + 0.05 * self.konjunktur())
                }
            }
            System::Planwirtschaft => {
                let stufe = if phase == Phase::Ausbildung {
                    40.0
                } else if karriere >= 0.3 && tr.begabung >= 70 {
                    170.0 // Leitung
                } else if akad {
                    120.0
                } else {
                    75.0
                };
                // Normprämie nach Leistung (0,7–1,3) und Planprämie bei erfülltem Plan
                let norm = 0.7 + 0.6 * f64::from(tr.beschaeftigung) / 100.0;
                let praemie = if self.economy.plan.erfuellung >= 100.0 {
                    1.1
                } else {
                    1.0
                };
                stufe * norm * praemie
            }
            System::Grundeinkommen => {
                if phase == Phase::Ausbildung {
                    15.0
                } else if akad {
                    55.0 + 35.0 * karriere / 0.6
                } else {
                    35.0 + 25.0 * karriere / 0.6
                }
            }
        };
        if self.teilzeit(r) {
            lohn *= 0.6;
        }
        lohn
    }

    /// Leistung einer Person am Arbeitsplatz (Teilzeit 60 %).
    fn arbeitsleistung(&self, r: &Resident) -> f64 {
        if self.is_sick(r) {
            return 0.0;
        }
        let t = if self.teilzeit(r) { 0.6 } else { 1.0 };
        leistung(self.traits(r).beschaeftigung) * t
    }

    /// Haushalte: Partner und Kinder in derselben Wohnung.
    fn households(&self) -> Vec<Vec<u32>> {
        let mut seen: BTreeSet<u32> = BTreeSet::new();
        let mut out = Vec::new();
        // Erwachsene zuerst, damit Kinder bei ihren Eltern landen
        let mut ids: Vec<(bool, u32)> = self
            .residents
            .values()
            .map(|r| (self.phase(r) < Phase::Ausbildung, r.id))
            .collect();
        ids.sort();
        for (_, rid) in ids {
            if seen.contains(&rid) {
                continue;
            }
            let hh: Vec<u32> = self
                .household(rid)
                .into_iter()
                .filter(|x| !seen.contains(x))
                .collect();
            seen.extend(hh.iter().copied());
            out.push(hh);
        }
        out
    }

    // ------------------------------------------------------------ Tagesabschluss
    /// Tagesabrechnung der Wirtschaft (im Tagesabschluss).
    pub(crate) fn economy_day(&mut self) {
        self.age_buildings();
        let k = self.settle(true);
        let waren = k.versorgung.waren / 100.0;
        self.economy.kennzahlen = k;
        self.economy.bau = Bau::default();
        match self.economy.system {
            System::Kapitalismus => self.refresh_factory_jobs(),
            System::Planwirtschaft => {
                let bedarf = self.goods_demand();
                self.plan_day(bedarf);
            }
            System::Grundeinkommen => {
                self.adjust_basic_income();
                self.bedarfsbau(waren);
            }
            System::Anarchie => self.bedarfsbau(waren),
            System::Kommunismus => {}
        }
    }

    /// Grundeinkommen nachführen: der halbe Saldo des Tages (abzüglich 1/30 der
    /// Schulden) wird auf die Köpfe umgelegt, in den Grenzen BGE_MIN bis BGE_MAX.
    fn adjust_basic_income(&mut self) {
        let k = &self.economy.kennzahlen;
        let ziel = if k.kasse < 0.0 { -k.kasse / 30.0 } else { 0.0 };
        let koepfe: f64 = self
            .residents
            .values()
            .map(|r| {
                if self.phase(r) < Phase::Ausbildung {
                    0.5
                } else {
                    1.0
                }
            })
            .sum();
        if koepfe <= 0.0 {
            return;
        }
        let p = self.economy.preisniveau.max(0.01);
        let neu = self.economy.grundeinkommen + 0.5 * (k.saldo - ziel) / (koepfe * p);
        self.economy.grundeinkommen = clamp(neu, BGE_MIN, BGE_MAX);
    }

    /// Warenbedarf je Tag in Einheiten.
    pub fn goods_demand(&self) -> f64 {
        self.residents
            .values()
            .map(|r| {
                if self.phase(r) < Phase::Ausbildung {
                    BEDARF_KIND
                } else {
                    1.0
                }
            })
            .sum()
    }

    /// Rechnet einen Tag ab. Mit `apply = false` nur die Kennzahlen (Vorschau beim
    /// Start), ohne Kasse, Preise und Einkommen zu verändern.
    pub(crate) fn settle(&mut self, apply: bool) -> Kennzahlen {
        let sys = self.economy.system;
        let p = self.economy.preisniveau;
        let roh = 1.0 + self.effect(Ziel::Rohstoffe);

        // --- Produktion
        let mut produktion: BTreeMap<String, f64> = BTreeMap::new();
        let mut waren_kap = 0.0;
        // (Gebäude, Einheiten, Wert, Ware, privat)
        let mut betriebe: Vec<(u32, f64, f64, bool, bool)> = Vec::new();
        let strom = self.factory_power_factor();
        // Anarchie in Spannungen: Waren werden nur im eigenen Viertel geteilt
        let viertel_teilen = sys == System::Anarchie && self.shares_by_district();
        let mut wert_viertel: BTreeMap<usize, f64> = BTreeMap::new();
        for b in self.buildings.values().filter(|b| produziert(b)) {
            let kraft: f64 = b
                .arbeiter
                .iter()
                .filter_map(|id| self.residents.get(id))
                .map(|r| self.arbeitsleistung(r))
                .sum::<f64>()
                * if self.on_strike(b) {
                    0.0
                } else if b.kind == BuildingKind::Industrie {
                    strom * self.regulation_output_factor()
                } else {
                    1.0
                };
            let branche = b.branche.clone().unwrap_or_else(|| "Landwirtschaft".into());
            let ware = WAREN_BRANCHEN.contains(&branche.as_str());
            let einheiten = kraft * EINHEITEN_JE_ARBEITSTAG;
            let wert = kraft * WERT_JE_ARBEITSTAG * wertfaktor(&branche) * roh * p;
            if ware {
                waren_kap += einheiten;
            }
            if viertel_teilen && !b.arbeiter.is_empty() {
                let je = wert / b.arbeiter.len() as f64;
                for id in &b.arbeiter {
                    let d = self.home_district(*id).unwrap_or(b.d);
                    *wert_viertel.entry(d).or_default() += je;
                }
            }
            betriebe.push((b.id, einheiten, wert, ware, !gehoert_stadt(sys, b)));
        }
        let bedarf = self.goods_demand();
        // Planwirtschaft: produziert wird höchstens das Soll
        let mut planerfuellung = None;
        let mut plan_faktor = 1.0;
        if sys == System::Planwirtschaft {
            let ziel = if self.economy.plan.ziel > 0.0 {
                self.economy.plan.ziel
            } else {
                bedarf * 1.05
            };
            if waren_kap > ziel {
                plan_faktor = ziel / waren_kap;
            }
            let erf = clamp(waren_kap.min(ziel) / ziel * 100.0, 0.0, 150.0);
            planerfuellung = Some(r1(erf));
            if apply {
                self.economy.plan.erfuellung = erf;
            }
        }
        let mut waren_menge = 0.0;
        let mut v_alle = 0.0;
        let mut v_privat = 0.0;
        for (id, e, w, ware, privat) in &betriebe {
            let (e, w) = if *ware {
                (e * plan_faktor, w * plan_faktor)
            } else {
                (*e, *w)
            };
            let branche = self.buildings[id]
                .branche
                .clone()
                .unwrap_or_else(|| "Landwirtschaft".into());
            *produktion.entry(branche).or_default() += e;
            if *ware {
                waren_menge += e;
            }
            v_alle += w;
            if *privat {
                v_privat += w;
            }
        }
        let waren = if bedarf > 0.0 {
            (waren_menge / bedarf).min(1.0)
        } else {
            1.0
        };

        // --- Einkommen je Person
        let mut einkommen: BTreeMap<u32, f64> = BTreeMap::new();
        // Kommunismus: Bedarfsgewichte (Kinder 0,5, Rente 0,8, sonst 1)
        let bedarf_gewicht = |ph: Phase| {
            if ph < Phase::Ausbildung {
                0.5
            } else if ph == Phase::Rente {
                0.8
            } else {
                1.0
            }
        };
        let gemein = matches!(sys, System::Kommunismus | System::Anarchie);
        // Anarchie: bei Knappheit bekommen, wer Freunde hat, zuerst (ohne Freunde 70 %)
        let knapp = sys == System::Anarchie && waren < 1.0;
        let teil = |r: &Resident| {
            let g = bedarf_gewicht(self.phase(r));
            if knapp && !self.has_friend(r.id) {
                g * super::anarchy::OHNE_FREUNDE
            } else {
                g
            }
        };
        let je_gewicht = if gemein {
            let summe: f64 = self.residents.values().map(teil).sum();
            if summe > 0.0 {
                ZUTEILUNG_ANTEIL * v_alle / summe
            } else {
                0.0
            }
        } else {
            0.0
        };
        // je Viertel: Wert der Arbeit seiner Bewohner geteilt durch seinen Bedarf
        let mut je_viertel: BTreeMap<usize, f64> = BTreeMap::new();
        if viertel_teilen {
            let mut summe: BTreeMap<usize, f64> = BTreeMap::new();
            for r in self.residents.values() {
                if let Some(d) = self.home_district(r.id) {
                    *summe.entry(d).or_default() += teil(r);
                }
            }
            for (d, g) in summe {
                if g > 0.0 {
                    let v = wert_viertel.get(&d).copied().unwrap_or(0.0);
                    je_viertel.insert(d, ZUTEILUNG_ANTEIL * v / g);
                }
            }
        }
        // Löhne: private Betriebe, städtische Betriebe, öffentlicher Dienst
        let (mut w_privat, mut w_stadt, mut w_dienst, mut transfer) = (0.0, 0.0, 0.0, 0.0);
        let mut eigentuemer: Vec<(u32, f64)> = Vec::new();
        for r in self.residents.values() {
            let phase = self.phase(r);
            let tr = self.traits(r);
            if (phase.works() || phase == Phase::Rente) && tr.ehrgeiz >= EIGENTUEMER_AB {
                eigentuemer.push((r.id, f64::from(tr.ehrgeiz)));
            }
            let kind = phase < Phase::Ausbildung;
            let job = r.job.and_then(|j| self.buildings.get(&j));
            let mut e = 0.0;
            if gemein {
                let je = if viertel_teilen {
                    self.home_district(r.id)
                        .and_then(|d| je_viertel.get(&d).copied())
                        .unwrap_or(je_gewicht)
                } else {
                    je_gewicht
                };
                let z = teil(r) * je;
                transfer += z;
                e += z;
            } else if let Some(b) = job {
                let l = self.lohn(r) * p;
                if !produziert(b) {
                    w_dienst += l;
                } else if gehoert_stadt(sys, b) {
                    w_stadt += l;
                } else {
                    w_privat += l;
                }
                e += l;
            } else {
                let t = match (sys, phase) {
                    (System::Grundeinkommen, _) => 0.0,
                    (System::Kapitalismus, Phase::Rente) => 35.0,
                    (_, Phase::Rente) => 40.0,
                    (_, Phase::Studium) => {
                        if sys == System::Kapitalismus {
                            15.0
                        } else {
                            30.0
                        }
                    }
                    (_, ph) if ph.works() => {
                        if sys == System::Kapitalismus {
                            20.0
                        } else {
                            30.0
                        }
                    }
                    _ => 0.0,
                } * p;
                transfer += t;
                e += t;
            }
            if sys == System::Grundeinkommen {
                let g = self.economy.grundeinkommen * if kind { 0.5 } else { 1.0 } * p;
                transfer += g;
                e += g;
            }
            einkommen.insert(r.id, e);
        }

        // --- Haushalte und Mieten
        let haushalte = self.households();
        let belegung = {
            let (mut cap, mut belegt) = (0usize, 0usize);
            for b in self
                .buildings
                .values()
                .filter(|b| b.kind == BuildingKind::Wohnen)
            {
                cap += self.capacity(b.level);
                belegt += b.bewohner.len();
            }
            if cap > 0 {
                belegt as f64 / cap as f64
            } else {
                1.0
            }
        };
        let mut mieten = 0.0;
        for hh in &haushalte {
            let Some(home) = hh
                .first()
                .and_then(|id| self.residents.get(id))
                .and_then(|r| r.home)
                .and_then(|h| self.buildings.get(&h))
            else {
                continue;
            };
            if home.level <= 1 || gemein {
                continue; // Einfamilienhäuser bewohnen ihre Eigentümer; Gemeingut ohne Miete
            }
            let stufe = MIETE[usize::from(home.level - 1).min(2)];
            mieten += stufe
                * p
                * self.rent_disaster_factor()
                * self.safety_rent_factor(home.d)
                * match sys {
                    System::Kapitalismus => 0.8 + 0.4 * belegung,
                    System::Planwirtschaft => 0.7,
                    _ => 1.0,
                };
        }

        // --- Gewinne, Steuern und Abgaben
        // Überschuss der städtischen Betriebe (Erlös minus Löhne, auch negativ)
        let ertrag_stadt = v_alle - v_privat - w_stadt;
        let mut einnahmen = 0.0;
        let mut abgaben = 0.0;
        let mut an_eigentuemer = 0.0;
        let mut an_belegschaft = 0.0;
        match sys {
            System::Kapitalismus => {
                let gewinn = (v_privat - w_privat).max(0.0);
                let steuer_u = self.corporate_tax() * gewinn;
                abgaben += steuer_u;
                einnahmen += ertrag_stadt;
                an_eigentuemer = gewinn - steuer_u + mieten;
            }
            System::Grundeinkommen => {
                let abgabe = BGE_ABGABE * v_privat;
                abgaben += abgabe + 0.5 * mieten;
                einnahmen += ertrag_stadt;
                let gewinn = (v_privat - w_privat - abgabe).max(0.0);
                an_eigentuemer = 0.5 * gewinn + 0.5 * mieten;
                an_belegschaft = 0.5 * gewinn;
            }
            System::Planwirtschaft => {
                // Abführungen: Überschüsse der Betriebe und die Mieten gehen an die Stadt
                abgaben += ertrag_stadt + mieten;
            }
            System::Kommunismus | System::Anarchie => {
                einnahmen += v_alle;
            }
        }
        // Gewinne verteilen
        if an_eigentuemer > 0.0 {
            let summe: f64 = eigentuemer.iter().map(|x| x.1).sum();
            if summe > 0.0 {
                for (id, w) in &eigentuemer {
                    *einkommen.entry(*id).or_default() += an_eigentuemer * w / summe;
                }
            } else {
                einnahmen += an_eigentuemer;
            }
        }
        if an_belegschaft > 0.0 {
            let arbeiter: Vec<u32> = self
                .buildings
                .values()
                .filter(|b| produziert(b) && !gehoert_stadt(sys, b))
                .flat_map(|b| b.arbeiter.iter().copied())
                .collect();
            if !arbeiter.is_empty() {
                let anteil = an_belegschaft / arbeiter.len() as f64;
                for id in arbeiter {
                    *einkommen.entry(id).or_default() += anteil;
                }
            }
        }
        // Einkommensteuer
        let steuer_satz = self.income_tax();
        let steuerpflichtig = w_privat + w_stadt + w_dienst + an_eigentuemer + an_belegschaft;
        abgaben += steuer_satz * steuerpflichtig;
        einnahmen += abgaben;

        // --- Ausgaben der Stadt
        let einwohner = self.residents.len() as f64;
        let unterhalt: f64 = self
            .buildings
            .values()
            .filter(|b| gehoert_stadt(sys, b))
            .map(|b| baukosten(&b.key))
            .sum::<f64>()
            * UNTERHALT
            * p;
        let subvention = if sys == System::Planwirtschaft {
            // feste, niedrige Preise: die Stadt trägt 15 % des Warenkorbs
            0.15 * bedarf * 25.0 * p
        } else {
            0.0
        };
        // Löhne der städtischen Betriebe stecken schon in `ertrag_stadt`
        // Kürzungen (Politik, P3) sparen je Stufe 5 % der laufenden Ausgaben
        let ausgaben =
            (w_dienst + transfer + subvention + INFRASTRUKTUR * einwohner * p + unterhalt)
                * self.cut_spending_factor()
                + self.economy.bau.kosten;
        let saldo = einnahmen - ausgaben;
        let kasse = self.economy.kasse + if apply { saldo } else { 0.0 };

        // --- Haushaltseinkommen, gewichtet nach Haushaltsgröße (erste erwachsene
        // Person 1, weitere 0,5, Kinder 0,3), damit große Familien vergleichbar sind
        let mut hh_einkommen: Vec<f64> = Vec::with_capacity(haushalte.len());
        let mut je_kopf: Vec<(u32, f64)> = Vec::new();
        for hh in &haushalte {
            let summe: f64 = hh
                .iter()
                .map(|id| einkommen.get(id).copied().unwrap_or(0.0))
                .sum();
            let kinder = hh
                .iter()
                .filter(|id| {
                    self.residents
                        .get(id)
                        .is_some_and(|r| self.phase(r) < Phase::Ausbildung)
                })
                .count() as f64;
            let erwachsene = (hh.len() as f64 - kinder).max(1.0);
            let gewicht = 1.0 + 0.5 * (erwachsene - 1.0) + 0.3 * kinder;
            let pk = summe / gewicht;
            hh_einkommen.push(pk);
            je_kopf.extend(hh.iter().map(|id| (*id, pk)));
        }
        let mut pk_werte: Vec<f64> = je_kopf.iter().map(|x| x.1).collect();
        let med = median(&mut pk_werte);
        let mit_einkommen: Vec<f64> = einkommen.values().copied().filter(|x| *x > 0.0).collect();
        let schnitt = if mit_einkommen.is_empty() {
            0.0
        } else {
            mit_einkommen.iter().sum::<f64>() / mit_einkommen.len() as f64
        };

        // --- Arbeit, Leerstand, Versorgung
        let (mut stellen, mut frei_aus, mut frei_stud) = (0u32, 0u32, 0u32);
        let (mut wohn_cap, mut wohn_belegt) = (0usize, 0usize);
        let mut krankenhaeuser = 0.0;
        let mut schulen = 0.0;
        for b in self.buildings.values() {
            if b.kind == BuildingKind::Wohnen {
                wohn_cap += self.capacity(b.level);
                wohn_belegt += b.bewohner.len();
                continue;
            }
            if b.key == "krankenhaus" {
                krankenhaeuser += 1.0;
            }
            if b.key == super::life::SCHULE {
                schulen += 1.0;
            }
            stellen += b.jobs;
            let frei = b.jobs.saturating_sub(b.arbeiter.len() as u32);
            if b.branche
                .as_deref()
                .is_some_and(|x| STUDIUM_BRANCHEN.contains(&x))
            {
                frei_stud += frei;
            } else {
                frei_aus += frei;
            }
        }
        let (mut erwerb, mut arbeitslos, mut schueler, mut ohne_wohnung) = (0, 0, 0, 0);
        let mut freiwillig = 0;
        for r in self.residents.values() {
            let ph = self.phase(r);
            if ph.works() {
                erwerb += 1;
                if r.job.is_none() {
                    // Anarchie: wer freiwillig nicht arbeitet, ist nicht arbeitslos
                    if sys == System::Anarchie && !self.wants_job(r) {
                        freiwillig += 1;
                    } else {
                        arbeitslos += 1;
                    }
                }
            }
            if ph == Phase::Schule {
                schueler += 1;
            }
            if r.home.is_none() {
                ohne_wohnung += 1;
            }
        }
        let pct = |a: f64, b: f64| if b > 0.0 { r1(a / b * 100.0) } else { 0.0 };
        let wohnen = if einwohner > 0.0 {
            1.0 - ohne_wohnung as f64 / einwohner
        } else {
            1.0
        };
        let schule = if schueler > 0 {
            (schulen * super::life::SCHUELER_JE_SCHULE as f64 / schueler as f64).min(1.0)
        } else {
            1.0
        };
        let arzt = if einwohner > 0.0 {
            ((1500.0 + 2500.0 * krankenhaeuser) / einwohner).min(1.0)
        } else {
            1.0
        };
        let versorgung = Versorgungsgrad {
            wohnen: r1(wohnen * 100.0),
            waren: r1(waren * 100.0),
            schule: r1(schule * 100.0),
            arzt: r1(arzt * 100.0),
            gesamt: r1((wohnen + waren + schule + arzt) / 4.0 * 100.0),
        };
        // Stadtprodukt: Wert der Produktion plus öffentlicher Dienst zu Kosten
        let bip = v_alle + w_dienst;

        // --- Zufriedenheit (Wirtschaftsanteil): Arbeit und Wohnen
        let mut zufr = 0.0;
        let mut n_zufr = 0.0;
        let pk_map: BTreeMap<u32, f64> = je_kopf.iter().copied().collect();
        for r in self.residents.values() {
            let ph = self.phase(r);
            if ph < Phase::Ausbildung {
                continue;
            }
            let mut s = 50.0;
            s += match (ph, r.job.is_some()) {
                (Phase::Rente, _) | (Phase::Studium, _) => 10.0,
                (Phase::Ausbildung, true) => 10.0,
                (_, true) => 15.0,
                _ if sys == System::Grundeinkommen => 0.0,
                _ if sys == System::Anarchie && !self.wants_job(r) => 0.0,
                _ => -20.0,
            };
            s += self.income_mood(pk_map.get(&r.id).copied().unwrap_or(0.0), med) * 15.0 / 8.0;
            if let Some(h) = r.home.and_then(|h| self.buildings.get(&h)) {
                s += [0.0, 6.0, 2.0, -1.0][usize::from(h.level).min(3)];
            }
            s -= 20.0 * (1.0 - waren);
            zufr += clamp(s, 0.0, 100.0);
            n_zufr += 1.0;
        }

        // --- Preise
        let inflation = match sys {
            System::Kapitalismus => Some(2.5 + 2.0 * self.konjunktur() + 20.0 * (1.0 - waren)),
            System::Grundeinkommen => {
                let anteil = if bip > 0.0 { transfer / bip } else { 0.0 };
                Some(1.5 + 15.0 * (1.0 - waren) + 5.0 * (anteil - 0.45).max(0.0) * 10.0)
            }
            System::Planwirtschaft => Some(0.0),
            System::Kommunismus | System::Anarchie => None,
        };

        let mut produktion_r: BTreeMap<String, f64> = BTreeMap::new();
        for (k, v) in produktion {
            produktion_r.insert(k, r1(v));
        }
        let kz = Kennzahlen {
            bip: round(bip),
            produktion: Some(produktion_r),
            versorgung,
            arbeitslosenquote: pct(arbeitslos as f64, erwerb as f64),
            offene_stellen: frei_aus + frei_stud,
            stellen_ausbildung: frei_aus,
            stellen_studium: frei_stud,
            einkommen: r1(schnitt),
            gini: (gini(&hh_einkommen) * 1000.0).round() / 1000.0,
            fuenftel: Some(quintile(&hh_einkommen)),
            inflation: inflation.map(r1),
            preisniveau: (p * 1000.0).round() / 1000.0,
            abgabenquote: if gemein {
                None
            } else {
                Some(pct(abgaben, bip))
            },
            einnahmen: round(einnahmen),
            ausgaben: round(ausgaben),
            saldo: round(saldo),
            kasse: round(kasse),
            bau_neu: self.economy.bau.neu,
            bau_ersetzt: self.economy.bau.ersetzt,
            bau_verbessert: self.economy.bau.verbessert,
            leerstand_wohnen: pct(wohn_cap.saturating_sub(wohn_belegt) as f64, wohn_cap as f64),
            leerstand_stellen: pct((frei_aus + frei_stud) as f64, f64::from(stellen)),
            zufriedenheit: if n_zufr > 0.0 { r1(zufr / n_zufr) } else { 0.0 },
            planerfuellung,
            konjunktur: (sys == System::Kapitalismus)
                .then(|| r1(self.konjunktur() * 100.0) / 100.0),
            grundeinkommen: (sys == System::Grundeinkommen)
                .then(|| r1(self.economy.grundeinkommen * p)),
            zusammenhalt: self.economy.anarchie.as_ref().map(|a| r1(a.zusammenhalt)),
            freiwillig_ohne_arbeit: (sys == System::Anarchie)
                .then(|| pct(f64::from(freiwillig), f64::from(erwerb))),
        };

        if apply {
            self.economy.kasse = kasse;
            self.economy.median = med;
            for (id, e) in &einkommen {
                if let Some(r) = self.residents.get_mut(id) {
                    r.einkommen = *e as f32;
                }
            }
            for (id, pk) in &je_kopf {
                if let Some(r) = self.residents.get_mut(id) {
                    r.haushalt = *pk as f32;
                }
            }
            if let Some(pi) = inflation {
                let tage = (self.cfg.jahr_ms / DAY).max(1.0);
                self.economy.preisniveau = p * (1.0 + pi / 100.0).powf(1.0 / tage);
            }
        } else if self.economy.median == 0.0 {
            self.economy.median = med;
        }
        kz
    }

    /// Haushaltslage: Einkommen je Kopf im Verhältnis zum Median, −8 bis +8.
    pub fn income_mood(&self, je_kopf: f64, median: f64) -> f64 {
        if je_kopf <= 0.0 || median <= 0.0 {
            return 0.0;
        }
        clamp(
            8.0 * (je_kopf / median).ln() / std::f64::consts::LN_2,
            -8.0,
            8.0,
        )
    }

    /// Wirtschaftlicher Anteil der Zufriedenheit einer Person (für `update_happiness`).
    pub fn economy_happiness(&self, r: &Resident) -> f64 {
        let k = &self.economy.kennzahlen;
        let mut h = self.income_mood(f64::from(r.haushalt), self.economy.median);
        // Grundeinkommen und Anarchie: wer freiwillig nicht arbeitet, vermisst nichts
        if matches!(
            self.economy.system,
            System::Grundeinkommen | System::Anarchie
        ) && !self.wants_job(r)
        {
            h = h.max(0.0);
        }
        // Warenmangel (Planwirtschaft: sinkt bei Mangel)
        h -= 12.0 * (1.0 - k.versorgung.waren / 100.0).max(0.0);
        if self.economy.system == System::Kommunismus && self.phase(r).works() {
            // ohne Lohnanreiz: Fleißige unzufrieden, Faule zufrieden
            let tr = self.traits(r);
            if tr.beschaeftigung >= 67 || tr.ehrgeiz >= 75 {
                h -= 6.0;
            } else if tr.beschaeftigung < 34 {
                h += 3.0;
            }
        }
        if self.economy.system == System::Anarchie {
            h += self.anarchy_happiness(r);
        }
        h
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::testutil::{quiet_sim, sim};

    fn city(system: System) -> Simulation {
        let mut c = crate::sim::testutil::cfg(5);
        c.wirtschaft = system;
        c.start_einwohner = 120;
        let mut s = quiet_sim(c);
        s.init(None);
        s
    }

    mod key {
        use super::*;

        #[test]
        fn parses_back_to_the_same_system() {
            for sys in SYSTEME {
                assert_eq!(System::parse(sys.key()), Some(sys));
            }
            assert_eq!(System::parse("Anarchie"), Some(System::Anarchie));
        }

        #[test]
        fn matches_the_saved_name() {
            let json = serde_json::to_string(&System::Grundeinkommen).unwrap();
            assert_eq!(json, format!("\"{}\"", System::Grundeinkommen.key()));
        }
    }

    mod anarchie {
        use super::*;

        #[test]
        fn no_money_no_rent_and_shared_by_need() {
            let mut s = city(System::Anarchie);
            let k = s.settle(true);
            assert_eq!(k.inflation, None);
            assert_eq!(k.abgabenquote, None);
            assert!(k.zusammenhalt.is_some());
            assert!(k.freiwillig_ohne_arbeit.is_some());
            assert!(s.residents.values().all(|r| r.einkommen >= 0.0));
            assert_eq!(s.income_tax(), 0.0);
            assert!((s.research_factor() - 0.9).abs() < 1e-9);
        }

        #[test]
        fn voluntary_idlers_are_not_unemployed() {
            let mut s = city(System::Anarchie);
            let rid = *s.residents.keys().next().unwrap();
            s.residents
                .get_mut(&rid)
                .unwrap()
                .eig
                .as_mut()
                .unwrap()
                .beschaeftigung = 10;
            assert!(!s.wants_job(&s.residents[&rid]));
            s.quit_job(rid);
            let mit = s.settle(false);
            assert!(mit.freiwillig_ohne_arbeit.unwrap() > 0.0);
            let k = city(System::Kommunismus).settle(false);
            assert_eq!(k.freiwillig_ohne_arbeit, None);
            assert_eq!(k.zusammenhalt, None);
        }

        #[test]
        fn tensions_share_only_within_the_district() {
            let mut s = city(System::Anarchie);
            assert!(!s.shares_by_district());
            s.economy.anarchie.as_mut().unwrap().lage = crate::sim::anarchy::Lage::Spannungen;
            assert!(s.shares_by_district());
            s.settle(true);
            // Viertel ohne Arbeit bekommen nichts aus anderen Vierteln
            let je: Vec<f32> = s.residents.values().map(|r| r.einkommen).collect();
            assert!(je.iter().any(|e| *e > 0.0));
        }
    }

    mod gini {
        use super::*;

        #[test]
        fn equal_incomes_give_zero() {
            assert_eq!(gini(&[10.0, 10.0, 10.0, 10.0]), 0.0);
            assert_eq!(gini(&[]), 0.0);
        }

        #[test]
        fn one_has_everything_gives_nearly_one() {
            let g = gini(&[0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 100.0]);
            assert!((g - 0.9).abs() < 1e-9, "{g}");
            let g = gini(&[1.0, 2.0, 3.0, 4.0]);
            assert!((g - 0.25).abs() < 1e-9, "{g}");
        }
    }

    mod quintile {
        use super::*;

        #[test]
        fn shares_add_up_to_hundred() {
            let q = quintile(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0]);
            assert!((q.iter().sum::<f64>() - 100.0).abs() < 0.5);
            assert!(q[0] < q[4]);
        }

        #[test]
        fn empty_gives_zeros() {
            assert_eq!(quintile(&[]), [0.0; 5]);
        }
    }

    mod leistung {
        use super::*;

        #[test]
        fn lazy_average_and_diligent() {
            assert_eq!(leistung(10), 0.6);
            assert_eq!(leistung(50), 1.0);
            assert_eq!(leistung(90), 1.3);
        }

        #[test]
        fn borders() {
            assert_eq!(leistung(33), 0.6);
            assert_eq!(leistung(34), 1.0);
            assert_eq!(leistung(67), 1.3);
        }
    }

    mod system_parse {
        use super::*;

        #[test]
        fn knows_all_four_systems() {
            assert_eq!(System::parse("Kapitalismus"), Some(System::Kapitalismus));
            assert_eq!(System::parse("plan"), Some(System::Planwirtschaft));
            assert_eq!(System::parse("kommunismus"), Some(System::Kommunismus));
            assert_eq!(System::parse("BGE"), Some(System::Grundeinkommen));
        }

        #[test]
        fn rejects_unknown() {
            assert_eq!(System::parse("Tauschhandel"), None);
        }
    }

    mod settle {
        use super::*;

        #[test]
        fn capitalism_pays_wages_profits_and_collects_taxes() {
            let mut s = city(System::Kapitalismus);
            let k = s.settle(true);
            assert!(k.bip > 0.0);
            assert!(k.einnahmen > 0.0 && k.ausgaben > 0.0);
            let q = k.abgabenquote.unwrap();
            assert!((10.0..45.0).contains(&q), "Abgabenquote {q}");
            assert!(k.gini > 0.2, "Gewinne machen ungleich: {}", k.gini);
            assert!((s.economy.kasse - (START_KASSE + k.saldo)).abs() < 1.0);
            assert!(s.residents.values().any(|r| r.einkommen > 0.0));
        }

        #[test]
        fn communism_has_no_taxes_and_little_inequality() {
            let mut s = city(System::Kommunismus);
            let k = s.settle(true);
            assert_eq!(k.abgabenquote, None);
            assert_eq!(k.inflation, None);
            assert!(k.gini < 0.25, "Gini {}", k.gini);
            assert!(k.einnahmen > 0.0, "Produktion geht an die Stadt");
        }

        #[test]
        fn basic_income_reaches_everyone() {
            let mut s = city(System::Grundeinkommen);
            s.settle(true);
            for r in s.residents.values() {
                assert!(r.einkommen >= 20.0, "{} hat {}", r.id, r.einkommen);
            }
        }

        #[test]
        fn preview_changes_nothing() {
            let mut s = city(System::Kapitalismus);
            let kasse = s.economy.kasse;
            let p = s.economy.preisniveau;
            s.settle(false);
            assert_eq!(s.economy.kasse, kasse);
            assert_eq!(s.economy.preisniveau, p);
        }

        #[test]
        fn plan_caps_production_at_target() {
            let mut s = city(System::Planwirtschaft);
            s.economy.plan.ziel = 10.0;
            let k = s.settle(true);
            let waren: f64 = WAREN_BRANCHEN
                .iter()
                .filter_map(|b| k.produktion.as_ref().unwrap().get(*b))
                .sum();
            // je Branche auf eine Nachkommastelle gerundet
            assert!(waren <= 10.3, "höchstens das Soll: {waren}");
            assert_eq!(k.planerfuellung, Some(100.0));
            assert!(k.versorgung.waren < 10.0, "Fehlplanung macht Mangel");
        }
    }

    mod factory_for_jobs {
        use super::*;

        #[test]
        fn depends_on_the_system() {
            assert!(!city(System::Grundeinkommen).factory_for_jobs());
            assert!(city(System::Kommunismus).factory_for_jobs());
            let mut s = city(System::Planwirtschaft);
            assert!(!s.factory_for_jobs());
            s.economy.plan_bau = true;
            assert!(s.factory_for_jobs());
        }

        #[test]
        fn capitalism_waits_for_enough_job_seekers() {
            let mut s = city(System::Kapitalismus);
            let tag = (0..60)
                .find(|d| {
                    s.sim_ms = f64::from(*d) * DAY;
                    s.konjunktur() > 0.5
                })
                .unwrap();
            s.sim_ms = f64::from(tag) * DAY;
            s.economy.kennzahlen.arbeitslosenquote = INVESTITION_AB_ALQ - 1.0;
            assert!(!s.factory_for_jobs());
            s.economy.kennzahlen.arbeitslosenquote = INVESTITION_AB_ALQ;
            assert!(s.factory_for_jobs());
        }

        #[test]
        fn capitalism_builds_only_in_the_upswing() {
            let mut s = city(System::Kapitalismus);
            s.economy.kennzahlen.arbeitslosenquote = 10.0;
            let mut seen = (false, false);
            for d in 0..60 {
                s.sim_ms = f64::from(d) * DAY;
                if s.factory_for_jobs() {
                    seen.0 = true;
                    assert!(s.konjunktur() >= 0.0);
                } else {
                    seen.1 = true;
                }
            }
            assert_eq!(seen, (true, true));
        }
    }

    mod wants_job {
        use super::*;

        #[test]
        fn basic_income_lets_some_stay_home() {
            let s = city(System::Grundeinkommen);
            let mut r = s.residents.values().next().unwrap().clone();
            let mut t = s.traits(&r);
            t.beschaeftigung = 10;
            r.eig = Some(t);
            assert!(!s.wants_job(&r));
            t.beschaeftigung = 50;
            r.eig = Some(t);
            assert!(s.wants_job(&r));
        }

        #[test]
        fn everyone_works_elsewhere() {
            let s = city(System::Kapitalismus);
            let mut r = s.residents.values().next().unwrap().clone();
            let mut t = s.traits(&r);
            t.beschaeftigung = 0;
            r.eig = Some(t);
            assert!(s.wants_job(&r));
        }
    }

    mod age_buildings {
        use super::*;

        #[test]
        fn worn_buildings_are_replaced_and_counted() {
            let mut s = sim(1);
            let id = *s.buildings.keys().next().unwrap();
            s.economy.zustand.insert(id, ZUSTAND_ERSATZ + 1);
            s.economy.bau = Bau::default();
            s.age_buildings();
            assert_eq!(s.economy.zustand[&id], 100);
            assert_eq!(s.economy.bau.ersetzt, 1);
        }

        #[test]
        fn others_lose_one_point() {
            let mut s = sim(1);
            let id = *s.buildings.keys().next().unwrap();
            s.economy.zustand.insert(id, 80);
            s.age_buildings();
            assert_eq!(s.economy.zustand[&id], 79);
        }
    }

    mod init_condition {
        use super::*;

        #[test]
        fn spreads_between_forty_and_hundred() {
            let mut s = sim(1);
            s.economy.zustand.clear();
            s.init_condition();
            assert_eq!(s.economy.zustand.len(), s.buildings.len());
            assert!(s.economy.zustand.values().all(|z| (40..=100).contains(z)));
        }

        #[test]
        fn keeps_known_values() {
            let mut s = sim(1);
            let id = *s.buildings.keys().next().unwrap();
            s.economy.zustand.insert(id, 33);
            s.init_condition();
            assert_eq!(s.economy.zustand[&id], 33);
        }
    }

    mod income_mood {
        use super::*;

        #[test]
        fn double_the_median_is_plus_eight() {
            let s = sim(1);
            assert!((s.income_mood(200.0, 100.0) - 8.0).abs() < 1e-9);
            assert!((s.income_mood(50.0, 100.0) + 8.0).abs() < 1e-9);
        }

        #[test]
        fn unknown_income_is_neutral() {
            let s = sim(1);
            assert_eq!(s.income_mood(0.0, 100.0), 0.0);
            assert_eq!(s.income_mood(80.0, 0.0), 0.0);
        }
    }

    mod economy_day {
        use super::*;

        #[test]
        fn plan_is_drawn_up_every_seven_days() {
            let mut s = city(System::Planwirtschaft);
            s.economy_day();
            let first = s.economy.plan.naechster;
            assert!(s.economy.plan.ziel > 0.0);
            assert_eq!(first, s.day_index() + PLAN_TAGE);
            let ziel = s.economy.plan.ziel;
            s.economy_day();
            assert_eq!(s.economy.plan.ziel, ziel, "gilt bis zum nächsten Plan");
        }

        #[test]
        fn prices_rise_in_capitalism_and_stay_in_plan() {
            let mut k = city(System::Kapitalismus);
            let mut p = city(System::Planwirtschaft);
            for _ in 0..5 {
                k.economy_day();
                p.economy_day();
            }
            assert!(k.economy.preisniveau > 1.0);
            assert_eq!(p.economy.preisniveau, 1.0);
        }
    }

    mod plan_reserve {
        use super::*;

        /// Alle Stellen besetzt, ein Schüler kommt in 3 Tagen in die Ausbildung.
        fn plan_city_without_free_jobs() -> Simulation {
            let mut s = city(System::Planwirtschaft);
            for b in s.buildings.values_mut() {
                b.jobs = b.arbeiter.len() as u32;
            }
            let rid = *s.residents.keys().next().unwrap();
            let mut r = s.residents[&rid].clone();
            r.studium = false;
            let start = crate::sim::life::SCHULE_ENDE * s.youth_scale(&r);
            s.set_age(&mut r, start - 3.0);
            r.job = None;
            s.residents.insert(rid, r);
            s
        }

        #[test]
        fn builds_factories_for_upcoming_starters() {
            let mut s = plan_city_without_free_jobs();
            let vorher = s.buildings.len();
            assert!(s.plan_reserve() >= 1);
            assert!(s.buildings.len() > vorher);
        }

        #[test]
        fn free_jobs_are_enough() {
            let mut s = plan_city_without_free_jobs();
            let id = s
                .buildings
                .values()
                .find(|b| b.kind == BuildingKind::Industrie)
                .unwrap()
                .id;
            s.buildings.get_mut(&id).unwrap().jobs += 1000;
            assert_eq!(s.plan_reserve(), 0);
        }
    }

    mod adjust_basic_income {
        use super::*;

        #[test]
        fn surplus_raises_and_deficit_lowers_it() {
            let mut s = city(System::Grundeinkommen);
            s.economy.kennzahlen.kasse = 0.0;
            s.economy.kennzahlen.saldo = 1000.0;
            s.adjust_basic_income();
            let hoch = s.economy.grundeinkommen;
            assert!(hoch > BGE_START);
            s.economy.kennzahlen.saldo = -3000.0;
            s.adjust_basic_income();
            assert!(s.economy.grundeinkommen < hoch);
        }

        #[test]
        fn stays_within_limits_and_pays_back_debts() {
            let mut s = city(System::Grundeinkommen);
            s.economy.kennzahlen.saldo = 1e9;
            s.adjust_basic_income();
            assert_eq!(s.economy.grundeinkommen, BGE_MAX);
            // ausgeglichener Tag, aber Schulden: das Grundeinkommen sinkt
            s.economy.kennzahlen.saldo = 0.0;
            s.economy.kennzahlen.kasse = -1e6;
            s.adjust_basic_income();
            assert!(s.economy.grundeinkommen < BGE_MAX);
            s.economy.kennzahlen.saldo = -1e9;
            s.adjust_basic_income();
            assert_eq!(s.economy.grundeinkommen, BGE_MIN);
        }
    }

    mod founding {
        use super::*;

        #[test]
        fn every_system_gives_founders_jobs() {
            for sys in [
                System::Kapitalismus,
                System::Planwirtschaft,
                System::Kommunismus,
                System::Grundeinkommen,
            ] {
                let s = city(sys);
                let ohne = s
                    .residents
                    .values()
                    .filter(|r| s.phase(r).works() && r.home.is_some() && s.wants_job(r))
                    .filter(|r| r.job.is_none())
                    .count();
                assert_eq!(ohne, 0, "{sys:?}");
                assert!(!s.economy.gruendung, "Gründung ist vorbei");
            }
        }

        #[test]
        fn after_founding_the_system_decides_again() {
            let s = city(System::Grundeinkommen);
            assert!(!s.factory_for_jobs());
        }
    }

    mod communism_pool {
        use super::*;

        #[test]
        fn shares_most_of_the_output_by_need() {
            let mut s = city(System::Kommunismus);
            let k = s.settle(true);
            let summe: f64 = s.residents.values().map(|r| f64::from(r.einkommen)).sum();
            let soll = ZUTEILUNG_ANTEIL * k.bip;
            assert!(
                (summe - soll).abs() <= soll * 0.01 + 1.0,
                "{summe} statt {soll}"
            );
        }

        #[test]
        fn children_get_half_of_an_adult() {
            let mut s = city(System::Kommunismus);
            s.settle(true);
            let kind = s
                .residents
                .values()
                .find(|r| s.phase(r) < Phase::Ausbildung)
                .map(|r| r.einkommen);
            let erw = s
                .residents
                .values()
                .find(|r| s.phase(r) == Phase::Beruf)
                .map(|r| r.einkommen);
            if let (Some(k), Some(e)) = (kind, erw) {
                assert!((f64::from(k) * 2.0 - f64::from(e)).abs() < 0.01);
            } else {
                panic!("Teststadt braucht Kinder und Berufstätige");
            }
        }
    }
}
