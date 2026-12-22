//! Gesetze mit Dynamik und Kriminalität (Baustein B7).
//!
//! Einwohner brechen Regeln, wenn Not oder Gier größer sind als ihre Gesetzestreue
//! plus die Angst vor Entdeckung (Polizeidichte und Höhe der Strafe). Jede Tat hat ein
//! Motiv, eine Entdeckungschance und Folgen für Täter, Opfer und Stadt. Die Statistik
//! zeigt nur bekannte Taten (angezeigt oder entdeckt), die Dunkelziffer bleibt verborgen.
//!
//! Annahmen: Not = Hunger (bis 40) + Geldmangel gegenüber dem Median (bis 40) +
//! Arbeitslosigkeit (25) + keine Wohnung (30). Tageschance bei Überschuss 3 % + 2 % je
//! 10 Punkte, höchstens 25 %. Eine Polizeiwache versorgt 1.500 Einwohner; die Stadt baut
//! Wachen als Pflichtaufgabe. Entdeckung 10 % + Polizei bis 50 % + Zeugen bis 20 % +
//! Forschung − Geschick (3 Punkte je unentdeckter Tat, höchstens 15).

use super::model::*;
use super::tech::Ziel;
use super::world::{DISTRICTS, IND_DISTRICTS};
use super::Simulation;
use crate::config::DAY;
use crate::util::r1;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Einwohner, die eine voll besetzte Polizeiwache versorgt
pub const POLIZEI_EINWOHNER: f64 = 1500.0;
/// Angst vor Entdeckung bei voller Polizeiversorgung
pub const POLIZEI_ANGST: f64 = 20.0;
/// Vorstrafe senkt so viele Tage die Chance auf eine Stelle
pub const VORSTRAFE_TAGE: f64 = 20.0;
/// Chance, mit Vorstrafe bei einer Bewerbung abgelehnt zu werden
pub const VORSTRAFE_ABLEHNUNG: f64 = 0.4;
/// Opfer: Glück sinkt so viele Tage
pub const OPFER_TAGE: f64 = 2.0;
/// Glücksverlust der Opfer
pub const OPFER_GLUECK: f64 = 5.0;
/// Offene Fälle werden so viele Tage weiter ermittelt
pub const ERMITTLUNG_TAGE: u8 = 7;
/// Superheld verhindert Taten in seinem Viertel mit dieser Chance
pub const HELD_CHANCE: f64 = 0.5;
/// Protest frühestens wieder nach so vielen Tagen
pub const PROTEST_PAUSE: i64 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Delikt {
    Diebstahl,
    Einbruch,
    Steuerflucht,
    Schwarzmarkt,
    Schwarzarbeit,
    Muell,
    Vandalismus,
    Bestechung,
}

pub const DELIKTE: [Delikt; 8] = [
    Delikt::Diebstahl,
    Delikt::Einbruch,
    Delikt::Steuerflucht,
    Delikt::Schwarzmarkt,
    Delikt::Schwarzarbeit,
    Delikt::Muell,
    Delikt::Vandalismus,
    Delikt::Bestechung,
];

/// Strafe nach einem Urteil.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Strafe {
    /// ohne Gericht: nur Ermahnung
    Verwarnung,
    /// Taler an die Stadtkasse
    Geld(f64),
    /// gemeinnützige Arbeit statt der eigenen Arbeit (Tage)
    Sozialdienst(f64),
    /// Gefängnis (Tage)
    Haft(f64),
}

impl Delikt {
    pub fn name(self) -> &'static str {
        match self {
            Delikt::Diebstahl => "Diebstahl",
            Delikt::Einbruch => "Einbruch",
            Delikt::Steuerflucht => "Steuerflucht",
            Delikt::Schwarzmarkt => "Schwarzmarkt",
            Delikt::Schwarzarbeit => "Schwarzarbeit",
            Delikt::Muell => "Illegale Müllentsorgung",
            Delikt::Vandalismus => "Vandalismus",
            Delikt::Bestechung => "Bestechung",
        }
    }

    /// Taten mit Opfer werden angezeigt, auch wenn niemand den Täter kennt.
    pub fn hat_opfer(self) -> bool {
        matches!(
            self,
            Delikt::Diebstahl | Delikt::Einbruch | Delikt::Vandalismus
        )
    }

    /// Wie schwer die Strafe abschreckt (Teil der Angst vor Entdeckung).
    pub fn abschreckung(self, gericht: bool) -> f64 {
        if !gericht {
            return 3.0;
        }
        match self.strafe(0.0) {
            Strafe::Verwarnung => 3.0,
            Strafe::Geld(t) if t >= 200.0 => 15.0,
            Strafe::Geld(_) => 8.0,
            Strafe::Sozialdienst(_) => 12.0,
            Strafe::Haft(_) => 20.0,
        }
    }

    /// Typische Strafe; `einkommen` bemisst die Geldstrafe bei Steuerflucht.
    pub fn strafe(self, einkommen: f64) -> Strafe {
        match self {
            Delikt::Diebstahl => Strafe::Sozialdienst(1.0),
            Delikt::Einbruch => Strafe::Haft(2.0),
            Delikt::Steuerflucht => Strafe::Geld((10.0 * einkommen).max(200.0)),
            Delikt::Schwarzmarkt => Strafe::Geld(60.0),
            Delikt::Schwarzarbeit => Strafe::Geld(40.0),
            Delikt::Muell => Strafe::Geld(100.0),
            Delikt::Vandalismus => Strafe::Sozialdienst(2.0),
            Delikt::Bestechung => Strafe::Haft(5.0),
        }
    }
}

/// Akte eines Einwohners (nur wer schon einmal Täter oder Opfer war).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Akte {
    #[serde(default)]
    pub taten: u16,
    #[serde(default)]
    pub entdeckt: u16,
    #[serde(default)]
    pub strafen: u16,
    #[serde(default)]
    pub vorstrafe_bis: f64,
    #[serde(default)]
    pub haft_bis: f64,
    #[serde(default)]
    pub dienst_bis: f64,
    #[serde(default)]
    pub opfer_bis: f64,
    /// Anarchie: aus dem Kollektiv ausgeschlossen bis (B11)
    #[serde(default, skip_serializing_if = "crate::sim::model::is_zero")]
    pub ausschluss_bis: f64,
}

/// Noch nicht aufgeklärte Tat.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Fall {
    pub art: Delikt,
    pub taeter: u32,
    #[serde(default)]
    pub opfer: Option<u32>,
    pub d: usize,
    pub t: f64,
    pub tage: u8,
}

/// Zähler eines Tages.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct CrimeDay {
    /// alle Taten (Dunkelziffer eingeschlossen)
    pub alle: u32,
    /// angezeigt oder entdeckt
    pub bekannt: u32,
    /// Täter ermittelt
    pub aufgeklaert: u32,
    pub verurteilt: u32,
    pub verhindert: u32,
    #[serde(default)]
    pub je_art: BTreeMap<Delikt, u32>,
    #[serde(default)]
    pub proteste: u32,
    #[serde(default)]
    pub streiks: u32,
}

/// Anlass eines Protests (wird mit der Politik zum Pflichtantrag).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Thema {
    Kriminalitaet,
    Hunger,
    Unzufriedenheit,
    Kasse,
    Steuern,
}

impl Thema {
    pub fn name(self) -> &'static str {
        match self {
            Thema::Kriminalitaet => "Kriminalität",
            Thema::Hunger => "Hunger",
            Thema::Unzufriedenheit => "Unzufriedenheit",
            Thema::Kasse => "Kürzungen",
            Thema::Steuern => "Steuern",
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Crime {
    #[serde(default)]
    pub akten: BTreeMap<u32, Akte>,
    #[serde(default)]
    pub offen: Vec<Fall>,
    /// Sicherheit je Viertel 0–100
    #[serde(default)]
    pub sicherheit: Vec<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held: Option<u32>,
    #[serde(default)]
    pub heute: CrimeDay,
    /// die letzten 20 Tage (neueste zuletzt)
    #[serde(default)]
    pub tage: Vec<CrimeDay>,
    #[serde(default)]
    pub gesamt: CrimeDay,
    /// Tage mit Protest
    #[serde(default)]
    pub protest_tage: Vec<i64>,
    /// letzter Protest: Anlass und Tag (für die Politik)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protest: Option<(Thema, i64)>,
    /// Streik: Industrieviertel und Ende
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub streik: Option<(usize, f64)>,
}

impl Crime {
    pub fn akte(&self, rid: u32) -> Option<&Akte> {
        self.akten.get(&rid)
    }

    pub(crate) fn count(&mut self, f: impl Fn(&mut CrimeDay)) {
        f(&mut self.heute);
        f(&mut self.gesamt);
    }
}

/// Eine mögliche Tat mit ihrem Motiv.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Versuchung {
    pub art: Delikt,
    pub motiv: f64,
    pub schwelle: f64,
}

impl Versuchung {
    pub fn ueberschuss(&self) -> f64 {
        self.motiv - self.schwelle
    }
}

/// Tageschance, eine Tat zu begehen, bei diesem Überschuss des Motivs.
pub fn tat_chance(ueberschuss: f64) -> f64 {
    if ueberschuss <= 0.0 {
        0.0
    } else {
        (0.03 + 0.02 * ueberschuss / 10.0).min(0.25)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct CrimeStats {
    /// bekannte Taten der letzten 20 Tage je 1000 Einwohner
    pub je_1000: f64,
    pub bekannt: u32,
    pub aufgeklaert: u32,
    pub verurteilt: u32,
    pub aufklaerungsquote: f64,
    /// alle Taten der letzten 20 Tage (nur hier sichtbar)
    pub dunkelziffer: u32,
    pub je_art: Vec<(Delikt, &'static str, u32)>,
    pub haeftlinge: usize,
    pub sozialdienst: usize,
    pub vorbestraft: usize,
    pub polizei: f64,
    pub gericht: bool,
    pub gefaengnis: bool,
    pub sicherheit: Vec<(&'static str, f64)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub held: Option<String>,
    pub proteste: u32,
    pub streiks: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub streik: Option<&'static str>,
}

impl Simulation {
    // ------------------------------------------------------------------ Lage
    /// Polizeiversorgung 0–1 (Wachen × 1.500 Einwohner, nach Besetzung).
    pub fn police_coverage(&self) -> f64 {
        // Anarchie: Nachbarschaftswache aus Freiwilligen mit halber Wirkung (B11)
        if self.is_anarchy() {
            return super::anarchy::WACHE;
        }
        let pop = self.residents.len() as f64;
        if pop <= 0.0 {
            return 1.0;
        }
        let plaetze: f64 = self
            .buildings
            .values()
            .filter(|b| b.key == "polizei")
            .map(|b| {
                let besetzt = if b.jobs > 0 {
                    b.arbeiter.len() as f64 / f64::from(b.jobs)
                } else {
                    1.0
                };
                POLIZEI_EINWOHNER * besetzt.clamp(0.25, 1.0)
            })
            .sum();
        (plaetze / pop).min(self.police_cap())
    }

    /// Gerichtswesen erforscht: Täter werden verurteilt statt nur ermahnt.
    pub fn has_court(&self) -> bool {
        self.effect(Ziel::Urteile) > 0.0
    }

    pub fn in_custody(&self, rid: u32) -> bool {
        self.crime
            .akte(rid)
            .is_some_and(|a| a.haft_bis > self.sim_ms)
    }

    pub fn in_service(&self, rid: u32) -> bool {
        self.crime
            .akte(rid)
            .is_some_and(|a| a.dienst_bis > self.sim_ms)
    }

    pub fn has_record(&self, rid: u32) -> bool {
        self.crime
            .akte(rid)
            .is_some_and(|a| a.vorstrafe_bis > self.sim_ms)
    }

    /// Glück: Opfer −5, Haft −15, Sozialdienst −5.
    pub fn crime_happiness(&self, r: &Resident) -> f64 {
        let Some(a) = self.crime.akte(r.id) else {
            return 0.0;
        };
        let now = self.sim_ms;
        let mut h = 0.0;
        if a.opfer_bis > now {
            h -= OPFER_GLUECK;
        }
        if a.haft_bis > now {
            h -= 15.0;
        } else if a.dienst_bis > now {
            h -= 5.0;
        }
        if a.ausschluss_bis > now {
            h -= super::anarchy::AUSSCHLUSS_GLUECK;
        }
        h
    }

    /// Mietfaktor eines Viertels: unsichere Viertel bis −10 %.
    pub fn safety_rent_factor(&self, d: usize) -> f64 {
        let s = self.crime.sicherheit.get(d).copied().unwrap_or(100.0);
        0.9 + 0.1 * s / 100.0
    }

    /// Streikt das Viertel dieses Betriebs gerade?
    pub fn on_strike(&self, b: &Building) -> bool {
        b.kind == BuildingKind::Industrie
            && self
                .crime
                .streik
                .is_some_and(|(d, bis)| d == b.d && bis > self.sim_ms)
    }

    /// Not 0–100: Hunger, Geldmangel, Arbeitslosigkeit, keine Wohnung.
    pub fn hardship(&self, r: &Resident) -> f64 {
        let mut not = 40.0 * self.supply.mangel.nahrung.min(1.0);
        let median = self.economy.median;
        if median > 0.0 && f64::from(r.haushalt) < median {
            not += 40.0 * (1.0 - f64::from(r.haushalt) / median);
        }
        let phase = self.phase(r);
        if phase.works() && r.job.is_none() && self.wants_job(r) {
            not += 25.0;
        }
        if r.home.is_none() {
            not += 30.0;
        }
        not.min(100.0)
    }

    /// Angst vor Entdeckung: Polizei (bis 20, Einsatzleitstelle +25 %) + Strafe.
    pub fn fear(&self, art: Delikt, polizei: f64, gericht: bool) -> f64 {
        let einsatz = 1.0 + self.effect(Ziel::Einsatz).max(0.0);
        (POLIZEI_ANGST * polizei * einsatz).min(30.0)
            + art.abschreckung(gericht)
            + self.penalty_deterrence(gericht)
    }

    /// Versuchungen eines Einwohners: je mögliche Tat Motiv und Schwelle
    /// (Gesetzestreue + Angst).
    pub fn temptations(&self, r: &Resident, polizei: f64, gericht: bool) -> Vec<Versuchung> {
        let phase = self.phase(r);
        if phase < Phase::Schule {
            return Vec::new();
        }
        let tr = self.traits(r);
        let treue = f64::from(tr.gesetzestreue.min(100));
        let gier = f64::from(tr.gier.min(100));
        let not = self.hardship(r);
        // Resozialisierung: Rückfall nach Strafe seltener
        let rueckfall = if self.crime.akte(r.id).is_some_and(|a| a.strafen > 0) {
            (1.0 + self.effect(Ziel::Rueckfall)).max(0.0)
        } else {
            1.0
        };
        let sys = self.economy.system;
        let steuern = matches!(
            sys,
            super::economy::System::Kapitalismus | super::economy::System::Grundeinkommen
        );
        let knapp = self.economy.kennzahlen.versorgung.waren < 100.0;
        let plan = matches!(
            sys,
            super::economy::System::Planwirtschaft | super::economy::System::Kommunismus
        );
        let job = r.job.and_then(|j| self.buildings.get(&j));
        let median = self.economy.median.max(1.0);
        let mut out = Vec::new();
        // Anarchie: in Spannungen mehr Taten
        let lage = self.anarchy_crime_factor();
        let mut add = |art: Delikt, motiv: f64| {
            out.push(Versuchung {
                art,
                motiv: motiv * rueckfall * lage,
                schwelle: treue + self.fear(art, polizei, gericht),
            });
        };
        // Jugendliche: nur Vandalismus aus Frust
        let frust = (60.0 - r.glueck).max(0.0) * 2.0;
        add(Delikt::Vandalismus, frust);
        if phase == Phase::Schule {
            return out;
        }
        add(Delikt::Diebstahl, not);
        add(Delikt::Einbruch, not.max(gier) * 0.8);
        if steuern
            && (f64::from(r.einkommen) >= 1.5 * median
                || tr.ehrgeiz >= super::economy::EIGENTUEMER_AB)
        {
            // höhere Steuern, mehr Steuerflucht (P4)
            add(Delikt::Steuerflucht, gier * (0.6 + 2.0 * self.income_tax()));
        }
        let schwarz = if knapp {
            not.max(gier * 0.7)
        } else {
            gier * 0.7
        };
        add(Delikt::Schwarzmarkt, schwarz * if plan { 1.3 } else { 1.0 });
        if phase.works() && r.job.is_none() {
            add(Delikt::Schwarzarbeit, not);
        }
        if job.is_some_and(|b| b.kind == BuildingKind::Industrie) && tr.ehrgeiz >= 70 {
            add(Delikt::Muell, gier);
        }
        out
    }

    /// Entdeckungschance einer Tat im Viertel `d`.
    pub fn detection_chance(&self, d: usize, taeter: u32, polizei: f64) -> f64 {
        let einsatz = 1.0 + self.effect(Ziel::Einsatz).max(0.0);
        let zeugen = (self.district_population(d) as f64 / 100.0).min(4.0) * 0.05;
        let geschick = self.crime.akte(taeter).map_or(0.0, |a| {
            (3.0 * f64::from(a.taten.saturating_sub(a.entdeckt))).min(15.0)
        }) / 100.0;
        (0.10 + (0.5 * polizei * einsatz).min(0.5) + zeugen + self.effect(Ziel::Entdeckung)
            - geschick)
            .clamp(0.02, 0.95)
    }

    // ------------------------------------------------------------------ Tagesablauf
    /// Einmal am Tag: Polizei planen, Versuchungen, Taten, Ermittlungen, Superheld,
    /// Protest und Streik.
    pub(crate) fn crime_day(&mut self) {
        let now = self.sim_ms;
        if self.crime.sicherheit.len() != DISTRICTS.len() {
            self.crime.sicherheit = vec![100.0; DISTRICTS.len()];
        }
        for s in &mut self.crime.sicherheit {
            *s = (*s + 2.0).min(100.0);
        }
        self.plan_police();
        let polizei = self.police_coverage();
        let gericht = self.has_court();
        // Taten
        let ids: Vec<u32> = self.residents.keys().copied().collect();
        for rid in ids {
            if self.in_custody(rid) {
                continue;
            }
            let Some(r) = self.residents.get(&rid) else {
                continue;
            };
            let best = self
                .temptations(r, polizei, gericht)
                .into_iter()
                .filter(|v| v.ueberschuss() > 0.0)
                .max_by(|a, b| a.ueberschuss().total_cmp(&b.ueberschuss()));
            let Some(v) = best else { continue };
            if self.rng.chance(tat_chance(v.ueberschuss())) {
                self.commit(rid, v.art, polizei);
            }
        }
        self.investigate(polizei);
        self.unrest();
        // Tag abschließen (der Verlauf übernimmt die Zähler)
        let tag = std::mem::take(&mut self.crime.heute);
        self.crime.tage.push(tag);
        if self.crime.tage.len() > 20 {
            self.crime.tage.remove(0);
        }
        self.crime.akten.retain(|_, a| {
            a.vorstrafe_bis > now
                || a.haft_bis > now
                || a.dienst_bis > now
                || a.opfer_bis > now
                || a.ausschluss_bis > now
                || a.taten > 0
        });
        let lebend: Vec<u32> = self.crime.akten.keys().copied().collect();
        for id in lebend {
            if !self.residents.contains_key(&id) {
                self.crime.akten.remove(&id);
            }
        }
        if self
            .crime
            .held
            .is_some_and(|h| !self.residents.contains_key(&h))
        {
            self.crime.held = None;
        }
    }

    /// Polizeiwachen als Pflichtaufgabe: eine je 1.500 Einwohner (ab 50 Einwohnern).
    pub(crate) fn plan_police(&mut self) {
        // Anarchie: keine Polizeiwache als Pflichtbau
        if self.residents.len() < 50 || self.is_anarchy() {
            return;
        }
        let soll = (self.residents.len() as f64 / POLIZEI_EINWOHNER).ceil() as usize;
        if self.count_key("polizei") < soll {
            if let Some(bid) = self.build_public("polizei") {
                self.push_entry(
                    Kat::Kriminalitaet,
                    "Eine neue Polizeiwache hat eröffnet".into(),
                    None,
                    Some(bid),
                );
            }
        }
    }

    /// Eine Tat: Superheld, Schaden, Entdeckung.
    pub(crate) fn commit(&mut self, rid: u32, art: Delikt, polizei: f64) {
        let Some(r) = self.residents.get(&rid) else {
            return;
        };
        let d = r
            .home
            .and_then(|h| self.buildings.get(&h))
            .map_or(0, |b| b.d);
        // Superheld im Viertel
        if let Some(h) = self.crime.held.filter(|h| *h != rid) {
            let held_d = self
                .residents
                .get(&h)
                .and_then(|x| x.home)
                .and_then(|x| self.buildings.get(&x))
                .map(|b| b.d);
            if held_d == Some(d) && self.rng.chance(HELD_CHANCE) {
                self.crime.count(|c| c.verhindert += 1);
                let name = self.residents[&h].vn.clone();
                self.push_entry(
                    Kat::Kriminalitaet,
                    format!(
                        "Superheld {name} verhindert eine Tat ({}) in {}",
                        art.name(),
                        DISTRICTS[d].name
                    ),
                    Some(h),
                    None,
                );
                return;
            }
        }
        let opfer = if art.hat_opfer() {
            self.victim_in(d, rid)
        } else {
            None
        };
        self.crime.akten.entry(rid).or_default().taten += 1;
        self.crime.count(|c| {
            c.alle += 1;
        });
        self.damage(rid, art, d, opfer);
        let entdeckt = self.rng.chance(self.detection_chance(d, rid, polizei));
        if entdeckt || art.hat_opfer() {
            self.crime.count(|c| {
                c.bekannt += 1;
                *c.je_art.entry(art).or_default() += 1;
            });
        }
        if entdeckt {
            self.solve(rid, art, d, false);
        } else {
            // unentdeckt: Gesetzestreue sinkt
            self.set_resident(rid, |r| {
                if let Some(e) = r.eig.as_mut() {
                    e.gesetzestreue = e
                        .gesetzestreue
                        .saturating_sub(2)
                        .max(super::life::TREUE_MIN as u8 / 2);
                }
            });
            self.crime.offen.push(Fall {
                art,
                taeter: rid,
                opfer,
                d,
                t: self.sim_ms,
                tage: 0,
            });
            if let Some(o) = opfer {
                self.push_entry(
                    Kat::Kriminalitaet,
                    format!(
                        "{} in {} angezeigt, Täter unbekannt",
                        art.name(),
                        DISTRICTS[d].name
                    ),
                    Some(o),
                    None,
                );
            }
        }
        // Superheld: ein Opfer mit Gesetzestreue 100 wird zum Helden
        if self.crime.held.is_none() {
            if let Some(o) = opfer.filter(|o| {
                self.residents
                    .get(o)
                    .is_some_and(|x| self.traits(x).gesetzestreue >= 100)
            }) {
                self.crime.held = Some(o);
                let name = format!("{} {}", self.residents[&o].vn, self.residents[&o].nn);
                self.announce(
                    Kat::Kriminalitaet,
                    format!("{name} wurde Opfer eines Verbrechens und wird zum Superhelden"),
                );
            }
        }
    }

    /// Ein anderes Opfer im Viertel (nicht aus dem eigenen Haushalt).
    fn victim_in(&mut self, d: usize, taeter: u32) -> Option<u32> {
        let home = self.residents.get(&taeter).and_then(|r| r.home);
        let cands: Vec<u32> = self
            .residents
            .values()
            .filter(|r| r.id != taeter && r.home.is_some() && r.home != home)
            .filter(|r| {
                r.home
                    .and_then(|h| self.buildings.get(&h))
                    .is_some_and(|b| b.d == d)
            })
            .map(|r| r.id)
            .collect();
        if cands.is_empty() {
            return None;
        }
        Some(cands[self.rng.index(cands.len())])
    }

    /// Schaden der Tat für Opfer und Stadt.
    fn damage(&mut self, rid: u32, art: Delikt, d: usize, opfer: Option<u32>) {
        let now = self.sim_ms;
        if let Some(o) = opfer {
            self.crime.akten.entry(o).or_default().opfer_bis = now + OPFER_TAGE * DAY;
        }
        let einkommen = self
            .residents
            .get(&rid)
            .map_or(0.0, |r| f64::from(r.einkommen));
        let minus = match art {
            Delikt::Diebstahl => 2.0,
            Delikt::Einbruch => 4.0,
            Delikt::Vandalismus => 1.0,
            _ => 0.0,
        };
        if let Some(s) = self.crime.sicherheit.get_mut(d) {
            *s = (*s - minus).max(0.0);
        }
        match art {
            Delikt::Diebstahl => {
                // bei Hunger fehlt Ware im Lager
                if self.supply.mangel.nahrung > 0.0 {
                    self.supply.lager.entnehmen(1.0);
                }
            }
            Delikt::Steuerflucht => self.economy.kasse -= 0.2 * einkommen * 5.0,
            Delikt::Schwarzmarkt => {
                self.economy.kasse -= 15.0;
                self.set_resident(rid, |r| r.glueck = (r.glueck + 3.0).min(100.0));
            }
            Delikt::Schwarzarbeit => {
                self.economy.kasse -= 5.0;
                self.set_resident(rid, |r| r.einkommen += 30.0);
            }
            Delikt::Muell => {
                let at = self
                    .residents
                    .get(&rid)
                    .and_then(|r| r.job)
                    .and_then(|j| self.buildings.get(&j))
                    .map(|b| self.world.plots[b.plot].front);
                if let Some(k) = at {
                    let c = self.cell_of(k);
                    self.pollution[c] += 20.0;
                }
            }
            Delikt::Vandalismus => {
                let ziel: Vec<u32> = self
                    .buildings
                    .values()
                    .filter(|b| b.d == d && b.kind != BuildingKind::Wohnen)
                    .map(|b| b.id)
                    .collect();
                if !ziel.is_empty() {
                    let b = ziel[self.rng.index(ziel.len())];
                    if let Some(z) = self.economy.zustand.get_mut(&b) {
                        *z = z.saturating_sub(5).max(1);
                    }
                }
            }
            Delikt::Einbruch | Delikt::Bestechung => {}
        }
    }

    /// Täter ermittelt: Urteil (mit Gericht) oder Ermahnung.
    pub(crate) fn solve(&mut self, rid: u32, art: Delikt, d: usize, spaet: bool) {
        let now = self.sim_ms;
        self.crime.count(|c| c.aufgeklaert += 1);
        self.crime.akten.entry(rid).or_default().entdeckt += 1;
        let Some(r) = self.residents.get(&rid) else {
            return;
        };
        let name = format!("{} {}", r.vn, r.nn);
        let einkommen = f64::from(r.einkommen);
        let wie = if spaet { "aufgeklärt" } else { "entdeckt" };
        if self.is_anarchy() {
            // keine Gesetze und kein Gefängnis: Ausschluss aus dem Kollektiv (R3)
            let tage = super::anarchy::AUSSCHLUSS_TAGE;
            let a = self.crime.akten.entry(rid).or_default();
            a.ausschluss_bis = now + tage * DAY;
            a.strafen += 1;
            self.push_entry(
                Kat::Kriminalitaet,
                format!(
                    "{} in {} {wie}: {name} wird für {tage} Tage aus dem Kollektiv ausgeschlossen",
                    art.name(),
                    DISTRICTS[d].name
                ),
                Some(rid),
                None,
            );
            return;
        }
        if !self.has_court() {
            // Ermahnung wirkt schwächer als eine Strafe
            self.set_resident(rid, |r| {
                if let Some(e) = r.eig.as_mut() {
                    e.gesetzestreue = (e.gesetzestreue + 1).min(100);
                }
            });
            self.push_entry(
                Kat::Kriminalitaet,
                format!(
                    "{} in {} {wie}: {name} wird ermahnt",
                    art.name(),
                    DISTRICTS[d].name
                ),
                Some(rid),
                None,
            );
            return;
        }
        let mut strafe = art.strafe(einkommen);
        if let Strafe::Haft(t) = strafe {
            if self.count_key("gefaengnis") == 0 && self.build_public("gefaengnis").is_none() {
                strafe = Strafe::Sozialdienst(t.min(2.0));
            }
        }
        let text = match strafe {
            Strafe::Verwarnung => "Ermahnung".to_string(),
            Strafe::Geld(t) => {
                self.economy.kasse += t;
                self.set_resident(rid, |r| r.glueck = (r.glueck - 5.0).max(0.0));
                format!("Geldstrafe {} Taler", t.round())
            }
            Strafe::Sozialdienst(t) => {
                self.crime.akten.entry(rid).or_default().dienst_bis = now + t * DAY;
                format!("{} Tage Sozialdienst", t)
            }
            Strafe::Haft(t) => {
                self.crime.akten.entry(rid).or_default().haft_bis = now + t * DAY;
                format!("{} Tage Haft", t)
            }
        };
        let a = self.crime.akten.entry(rid).or_default();
        a.strafen += 1;
        a.vorstrafe_bis = now + VORSTRAFE_TAGE * DAY;
        self.crime.count(|c| c.verurteilt += 1);
        self.set_resident(rid, |r| {
            if let Some(e) = r.eig.as_mut() {
                e.gesetzestreue = (e.gesetzestreue + 3).min(100);
            }
        });
        self.push_entry(
            Kat::Kriminalitaet,
            format!(
                "{} in {} {wie}: {name} verurteilt zu {text}",
                art.name(),
                DISTRICTS[d].name
            ),
            Some(rid),
            None,
        );
    }

    /// Offene Fälle: Aufklärung in den Folgetagen, die Chance halbiert sich je Tag.
    fn investigate(&mut self, polizei: f64) {
        let offen = std::mem::take(&mut self.crime.offen);
        let mut rest = Vec::new();
        for mut f in offen {
            f.tage += 1;
            if !self.residents.contains_key(&f.taeter) {
                continue;
            }
            let chance =
                self.detection_chance(f.d, f.taeter, polizei) * 0.5f64.powi(i32::from(f.tage));
            if self.rng.chance(chance) {
                if !f.art.hat_opfer() {
                    self.crime.count(|c| {
                        c.bekannt += 1;
                        *c.je_art.entry(f.art).or_default() += 1;
                    });
                }
                self.solve(f.taeter, f.art, f.d, true);
            } else if f.tage < ERMITTLUNG_TAGE {
                rest.push(f);
            }
        }
        self.crime.offen = rest;
    }

    /// Protest, Streik und Auswanderung, wenn es kippt.
    fn unrest(&mut self) {
        let tag = self.day_index();
        let n = self.residents.len();
        if n == 0 {
            return;
        }
        let glueck = self.residents.values().map(|r| r.glueck).sum::<f64>() / n as f64;
        let bekannt_5: u32 = self
            .crime
            .tage
            .iter()
            .rev()
            .take(4)
            .map(|c| c.bekannt)
            .sum::<u32>()
            + self.crime.heute.bekannt;
        let je_1000 = f64::from(bekannt_5) / n as f64 * 1000.0;
        let thema = if self.disaster(super::disaster::Art::Hungersnot) > 0.0 {
            Some(Thema::Hunger)
        } else if je_1000 > 15.0 {
            Some(Thema::Kriminalitaet)
        } else if glueck < 45.0 {
            Some(Thema::Unzufriedenheit)
        } else {
            self.pending_protest_topic()
        };
        let pause = self
            .crime
            .protest_tage
            .last()
            .is_some_and(|t| tag - t < PROTEST_PAUSE);
        if let (Some(th), false) = (thema, pause) {
            self.crime.protest_tage.push(tag);
            self.crime.protest_tage.retain(|t| tag - t < 20);
            self.crime.protest = Some((th, tag));
            self.crime.count(|c| c.proteste += 1);
            if let Some(rh) = self
                .buildings
                .values()
                .find(|b| b.key == "rathaus")
                .map(|b| b.id)
            {
                self.building_emote(rh, "boese", 8000.0);
            }
            self.announce(
                Kat::Politik,
                format!(
                    "Protest am Rathaus: Die Einwohner demonstrieren wegen {}",
                    th.name()
                ),
            );
            // Streik: wiederholter Protest und unzufriedene Fabrikarbeiter
            let proteste = self
                .crime
                .protest_tage
                .iter()
                .filter(|t| tag - **t < 10)
                .count();
            if proteste >= 2 && self.crime.streik.is_none_or(|(_, bis)| bis <= self.sim_ms) {
                let mut best: Option<(usize, f64)> = None;
                for d in IND_DISTRICTS {
                    let (mut sum, mut k) = (0.0, 0usize);
                    for b in self
                        .buildings
                        .values()
                        .filter(|b| b.d == d && b.kind == BuildingKind::Industrie)
                    {
                        for w in &b.arbeiter {
                            if let Some(r) = self.residents.get(w) {
                                sum += r.glueck;
                                k += 1;
                            }
                        }
                    }
                    if k > 0
                        && sum / (k as f64) < 50.0
                        && best.is_none_or(|(_, g)| sum / (k as f64) < g)
                    {
                        best = Some((d, sum / k as f64));
                    }
                }
                if let Some((d, _)) = best {
                    self.crime.streik = Some((d, self.sim_ms + DAY));
                    self.crime.count(|c| c.streiks += 1);
                    self.announce(
                        Kat::Wirtschaft,
                        format!(
                            "Streik: Die Fabriken in {} stehen einen Tag still",
                            DISTRICTS[d].name
                        ),
                    );
                }
            }
        }
        // unsichere Viertel: Haushalte ziehen weg
        let unsicher: Vec<usize> = (0..self.crime.sicherheit.len())
            .filter(|d| self.crime.sicherheit[*d] < 50.0)
            .collect();
        if !unsicher.is_empty() {
            let mut gehen = Vec::new();
            let mut seen = std::collections::BTreeSet::new();
            let adults: Vec<(u32, usize)> = self
                .residents
                .values()
                .filter(|r| self.phase(r) >= Phase::Ausbildung)
                .filter_map(|r| {
                    r.home
                        .and_then(|h| self.buildings.get(&h))
                        .map(|b| (r.id, b.d))
                })
                .filter(|(_, d)| unsicher.contains(d))
                .collect();
            for (rid, _) in adults {
                if seen.contains(&rid) {
                    continue;
                }
                let hh = self.household(rid);
                seen.extend(hh.iter().copied());
                if self.rng.chance(0.005) {
                    gehen.extend(hh);
                }
            }
            if !gehen.is_empty() {
                let k = gehen.len();
                self.emigrate(&gehen);
                self.push_news(
                    Kat::Kriminalitaet,
                    format!("Aus Angst vor Kriminalität ziehen {k} Einwohner weg"),
                );
            }
        }
    }

    // ------------------------------------------------------------------ Anzeige
    pub fn crime_stats(&self) -> CrimeStats {
        let now = self.sim_ms;
        let tage: Vec<&CrimeDay> = self
            .crime
            .tage
            .iter()
            .chain(std::iter::once(&self.crime.heute))
            .collect();
        let sum = |f: fn(&CrimeDay) -> u32| tage.iter().map(|c| f(c)).sum::<u32>();
        let bekannt = sum(|c| c.bekannt);
        let aufgeklaert = sum(|c| c.aufgeklaert);
        let n = self.residents.len().max(1) as f64;
        let je_art = DELIKTE
            .iter()
            .map(|a| {
                (
                    *a,
                    a.name(),
                    tage.iter()
                        .map(|c| c.je_art.get(a).copied().unwrap_or(0))
                        .sum(),
                )
            })
            .collect();
        CrimeStats {
            je_1000: r1(f64::from(bekannt) / n * 1000.0),
            bekannt,
            aufgeklaert,
            verurteilt: sum(|c| c.verurteilt),
            aufklaerungsquote: if bekannt > 0 {
                r1(f64::from(aufgeklaert.min(bekannt)) / f64::from(bekannt) * 100.0)
            } else {
                0.0
            },
            dunkelziffer: sum(|c| c.alle).saturating_sub(bekannt),
            je_art,
            haeftlinge: self
                .crime
                .akten
                .values()
                .filter(|a| a.haft_bis > now)
                .count(),
            sozialdienst: self
                .crime
                .akten
                .values()
                .filter(|a| a.dienst_bis > now && a.haft_bis <= now)
                .count(),
            vorbestraft: self
                .crime
                .akten
                .values()
                .filter(|a| a.vorstrafe_bis > now)
                .count(),
            polizei: r1(self.police_coverage() * 100.0),
            gericht: self.has_court(),
            gefaengnis: self.count_key("gefaengnis") > 0,
            sicherheit: (0..DISTRICTS.len())
                .map(|d| {
                    (
                        DISTRICTS[d].name,
                        r1(self.crime.sicherheit.get(d).copied().unwrap_or(100.0)),
                    )
                })
                .collect(),
            held: self
                .crime
                .held
                .and_then(|h| self.residents.get(&h))
                .map(|r| format!("{} {}", r.vn, r.nn)),
            proteste: sum(|c| c.proteste),
            streiks: sum(|c| c.streiks),
            streik: self
                .crime
                .streik
                .filter(|(_, bis)| *bis > now)
                .map(|(d, _)| DISTRICTS[d].name),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::testutil::{learn, sim};

    fn first(s: &Simulation) -> u32 {
        *s.residents.keys().next().unwrap()
    }

    fn set_moral(s: &mut Simulation, rid: u32, treue: u8, gier: u8) {
        s.set_resident(rid, |r| {
            let e = r.eig.as_mut().unwrap();
            e.gesetzestreue = treue;
            e.gier = gier;
        });
    }

    mod tat_chance {
        use super::*;

        #[test]
        fn no_excess_no_crime() {
            assert_eq!(tat_chance(0.0), 0.0);
            assert_eq!(tat_chance(-5.0), 0.0);
        }

        #[test]
        fn grows_with_excess_and_is_capped() {
            assert!((tat_chance(10.0) - 0.05).abs() < 1e-9);
            assert_eq!(tat_chance(500.0), 0.25);
        }
    }

    mod strafe {
        use super::*;

        #[test]
        fn tax_evasion_fine_follows_income() {
            assert_eq!(Delikt::Steuerflucht.strafe(10.0), Strafe::Geld(200.0));
            assert_eq!(Delikt::Steuerflucht.strafe(80.0), Strafe::Geld(800.0));
        }

        #[test]
        fn without_court_only_a_little_deterrence() {
            assert_eq!(Delikt::Einbruch.abschreckung(false), 3.0);
            assert_eq!(Delikt::Einbruch.abschreckung(true), 20.0);
            assert_eq!(Delikt::Diebstahl.abschreckung(true), 12.0);
        }
    }

    mod hardship {
        use super::*;

        #[test]
        fn unemployed_and_homeless_suffer() {
            let mut s = sim(1);
            let rid = first(&s);
            let base = s.hardship(&s.residents[&rid].clone());
            s.quit_job(rid);
            s.set_resident(rid, |r| r.home = None);
            let not = s.hardship(&s.residents[&rid].clone());
            assert!(not >= base + 55.0 - 0.1, "{base} {not}");
        }

        #[test]
        fn hunger_counts_for_everybody() {
            let mut s = sim(1);
            let rid = first(&s);
            let base = s.hardship(&s.residents[&rid].clone());
            s.supply.mangel.nahrung = 1.0;
            let not = s.hardship(&s.residents[&rid].clone());
            assert!((not - base - 40.0).abs() < 1e-9 || not == 100.0);
        }
    }

    mod fear {
        use super::*;

        #[test]
        fn police_raises_fear() {
            let s = sim(2);
            assert_eq!(
                s.fear(Delikt::Diebstahl, 1.0, false),
                s.fear(Delikt::Diebstahl, 0.0, false) + POLIZEI_ANGST
            );
        }

        #[test]
        fn dispatch_centre_adds_a_quarter() {
            let mut s = sim(2);
            let before = s.fear(Delikt::Diebstahl, 1.0, false);
            learn(&mut s, &["SI6"]);
            assert_eq!(before, 20.0 + 3.0);
            assert_eq!(s.fear(Delikt::Diebstahl, 1.0, false), 25.0 + 3.0);
        }

        #[test]
        fn harsher_penalties_deter_more_with_a_court() {
            let mut s = sim(2);
            let (mit, ohne) = (
                s.fear(Delikt::Einbruch, 0.0, true),
                s.fear(Delikt::Einbruch, 0.0, false),
            );
            s.politics.strafmass = 2;
            assert_eq!(s.fear(Delikt::Einbruch, 0.0, true), mit + 10.0);
            assert_eq!(s.fear(Delikt::Einbruch, 0.0, false), ohne + 4.0);
        }
    }

    mod temptations {
        use super::*;

        #[test]
        fn honest_resident_has_no_excess() {
            let mut s = sim(3);
            let rid = first(&s);
            set_moral(&mut s, rid, 100, 0);
            s.set_resident(rid, |r| r.glueck = 80.0);
            let v = s.temptations(&s.residents[&rid].clone(), 0.0, false);
            assert!(v.iter().all(|t| t.ueberschuss() <= 0.0), "{v:?}");
        }

        #[test]
        fn greedy_resident_without_police_is_tempted() {
            let mut s = sim(3);
            let rid = first(&s);
            set_moral(&mut s, rid, 30, 90);
            let v = s.temptations(&s.residents[&rid].clone(), 0.0, false);
            assert!(
                v.iter()
                    .any(|t| t.art == Delikt::Einbruch && t.ueberschuss() > 0.0),
                "{v:?}"
            );
            // mit voller Polizei und Gericht reicht es nicht mehr
            set_moral(&mut s, rid, 60, 90);
            s.set_resident(rid, |r| r.glueck = 80.0);
            let v = s.temptations(&s.residents[&rid].clone(), 1.0, true);
            assert!(v.iter().all(|t| t.ueberschuss() <= 0.0), "{v:?}");
        }

        #[test]
        fn tax_evasion_only_where_taxes_exist() {
            let mut s = sim(3);
            let rid = first(&s);
            s.set_resident(rid, |r| r.einkommen = 500.0);
            s.economy.median = 50.0;
            let has = |s: &Simulation| {
                s.temptations(&s.residents[&rid].clone(), 0.0, false)
                    .iter()
                    .any(|t| t.art == Delikt::Steuerflucht)
            };
            assert!(!has(&s), "Kommunismus kennt keine Steuern");
            s.economy.system = crate::sim::economy::System::Kapitalismus;
            assert!(has(&s));
        }
    }

    mod detection_chance {
        use super::*;

        #[test]
        fn police_and_research_raise_the_chance() {
            let mut s = sim(4);
            let rid = first(&s);
            let none = s.detection_chance(0, rid, 0.0);
            let police = s.detection_chance(0, rid, 1.0);
            assert!((police - none - 0.5).abs() < 1e-9);
            learn(&mut s, &["SI1"]);
            assert!((s.detection_chance(0, rid, 0.0) - none - 0.1).abs() < 1e-9);
        }

        #[test]
        fn skilled_repeat_offenders_are_harder_to_catch() {
            let mut s = sim(4);
            let rid = first(&s);
            let before = s.detection_chance(0, rid, 0.0);
            s.crime.akten.entry(rid).or_default().taten = 10;
            let after = s.detection_chance(0, rid, 0.0);
            assert!(
                (before - after - 0.08).abs() < 1e-9 || after == 0.02,
                "{before} {after}"
            );
        }
    }

    mod plan_police {
        use super::*;

        #[test]
        fn small_village_has_no_police() {
            let mut s = sim(5);
            s.plan_police();
            assert_eq!(s.count_key("polizei"), 0);
            assert_eq!(s.police_coverage(), 0.0);
        }

        #[test]
        fn town_builds_a_station_that_covers_it() {
            let mut s = sim(5);
            for _ in 0..50 {
                s.spawn_resident(0.0);
            }
            s.plan_police();
            assert_eq!(s.count_key("polizei"), 1);
            // auch unbesetzt wirkt eine Wache zu einem Viertel: 375 Plätze > 58 Einwohner
            assert_eq!(s.police_coverage(), 1.0);
        }

        #[test]
        fn council_stations_raise_the_cap() {
            let mut s = sim(5);
            for _ in 0..50 {
                s.spawn_resident(0.0);
            }
            s.plan_police();
            s.politics.polizei_extra = 2;
            assert_eq!(s.police_coverage(), 1.5);
        }
    }

    mod commit {
        use super::*;

        #[test]
        fn undetected_theft_is_reported_and_stays_open() {
            let mut s = sim(6);
            let rid = first(&s);
            // Entdeckung unmöglich machen: Chance 2 % und Zufall darüber
            let mut found = false;
            for _ in 0..20 {
                s.commit(rid, Delikt::Diebstahl, 0.0);
                if !s.crime.offen.is_empty() {
                    found = true;
                    break;
                }
            }
            assert!(found);
            assert!(s.crime.heute.bekannt >= 1);
            assert!(s.crime.heute.alle >= s.crime.heute.bekannt);
        }

        #[test]
        fn hero_prevents_crimes_in_his_district() {
            let mut s = sim(6);
            let ids: Vec<u32> = s.residents.keys().copied().collect();
            let (taeter, held) = (ids[0], ids[1]);
            let home = s.residents[&taeter].home.unwrap();
            s.move_into(&[held], home);
            s.crime.held = Some(held);
            for _ in 0..40 {
                s.commit(taeter, Delikt::Vandalismus, 1.0);
            }
            assert!(s.crime.heute.verhindert > 0);
            assert!(s.news.iter().any(|n| n.text.starts_with("Superheld")));
        }
    }

    mod solve {
        use super::*;

        #[test]
        fn without_court_offenders_are_only_warned() {
            let mut s = sim(7);
            let rid = first(&s);
            s.solve(rid, Delikt::Einbruch, 0, false);
            assert!(!s.has_record(rid));
            assert!(!s.in_custody(rid));
            assert!(s.news.last().unwrap().text.contains("ermahnt"));
            assert_eq!(s.crime.heute.aufgeklaert, 1);
            assert_eq!(s.crime.heute.verurteilt, 0);
        }

        #[test]
        fn court_sends_burglars_to_a_new_prison() {
            let mut s = sim(7);
            learn(&mut s, &["SI2"]);
            let rid = first(&s);
            s.solve(rid, Delikt::Einbruch, 0, false);
            assert!(s.in_custody(rid));
            assert!(s.has_record(rid));
            assert_eq!(s.count_key("gefaengnis"), 1);
            assert_eq!(s.crime.heute.verurteilt, 1);
            // Häftlinge gehen nicht zur Arbeit
            assert!(s.workplace(&s.residents[&rid].clone()).is_none());
        }

        #[test]
        fn fines_go_to_the_city() {
            let mut s = sim(7);
            learn(&mut s, &["SI2"]);
            let rid = first(&s);
            let kasse = s.economy.kasse;
            s.solve(rid, Delikt::Muell, 0, true);
            assert_eq!(s.economy.kasse, kasse + 100.0);
            assert!(s.news.last().unwrap().text.contains("aufgeklärt"));
        }
    }

    mod investigate {
        use super::*;

        #[test]
        fn open_cases_are_dropped_after_a_week() {
            let mut s = sim(8);
            let rid = first(&s);
            s.crime.offen.push(Fall {
                art: Delikt::Steuerflucht,
                taeter: rid,
                opfer: None,
                d: 0,
                t: 0.0,
                tage: 0,
            });
            for _ in 0..8 {
                s.investigate(0.0);
            }
            assert!(s.crime.offen.is_empty());
        }

        #[test]
        fn police_solves_cases_later() {
            let mut solved = 0;
            for seed in 0..30 {
                let mut s = sim(seed);
                let rid = first(&s);
                s.crime.offen.push(Fall {
                    art: Delikt::Diebstahl,
                    taeter: rid,
                    opfer: None,
                    d: 0,
                    t: 0.0,
                    tage: 0,
                });
                for _ in 0..7 {
                    s.investigate(1.0);
                }
                solved += s.crime.heute.aufgeklaert;
            }
            assert!(solved >= 10, "{solved}");
        }
    }

    mod unrest {
        use super::*;
        use crate::sim::disaster::{Art, Lage, Stufe};

        #[test]
        fn famine_brings_protest_but_not_every_day() {
            let mut s = sim(9);
            s.disasters.lagen.insert(
                Art::Hungersnot,
                Lage {
                    stufe: Stufe::Ausbruch,
                    staerke: 1.0,
                    ..Lage::default()
                },
            );
            s.unrest();
            assert_eq!(s.crime.protest.map(|p| p.0), Some(Thema::Hunger));
            assert_eq!(s.crime.heute.proteste, 1);
            s.unrest();
            assert_eq!(s.crime.heute.proteste, 1, "Pause von 3 Tagen");
        }

        #[test]
        fn calm_city_does_not_protest() {
            let mut s = sim(9);
            for id in s.residents.keys().copied().collect::<Vec<_>>() {
                s.set_resident(id, |r| r.glueck = 80.0);
            }
            s.unrest();
            assert_eq!(s.crime.heute.proteste, 0);
            assert!(s.crime.streik.is_none());
        }
    }

    mod crime_day {
        use super::*;

        #[test]
        fn keeps_twenty_days_and_safety_per_district() {
            let mut s = sim(10);
            for _ in 0..25 {
                s.crime_day();
            }
            assert_eq!(s.crime.tage.len(), 20);
            assert_eq!(s.crime.sicherheit.len(), DISTRICTS.len());
        }

        #[test]
        fn greedy_city_without_police_has_crime() {
            let mut s = sim(10);
            for id in s.residents.keys().copied().collect::<Vec<_>>() {
                set_moral(&mut s, id, 30, 90);
            }
            for _ in 0..20 {
                s.crime_day();
            }
            assert!(s.crime.gesamt.alle > 0);
            assert!(s.crime_stats().dunkelziffer + s.crime_stats().bekannt > 0);
        }
    }

    mod crime_stats {
        use super::*;

        #[test]
        fn clearance_rate_is_solved_over_known() {
            let mut s = sim(11);
            s.crime.heute.bekannt = 4;
            s.crime.heute.aufgeklaert = 1;
            s.crime.heute.alle = 10;
            let st = s.crime_stats();
            assert_eq!(st.aufklaerungsquote, 25.0);
            assert_eq!(st.dunkelziffer, 6);
        }

        #[test]
        fn empty_city_has_no_rate() {
            let s = sim(11);
            let st = s.crime_stats();
            assert_eq!(st.bekannt, 0);
            assert_eq!(st.aufklaerungsquote, 0.0);
            assert_eq!(st.je_art.len(), DELIKTE.len());
        }
    }

    mod has_record {
        use super::*;

        #[test]
        fn record_makes_job_search_harder() {
            let mut fails = [0, 0];
            for (i, record) in [false, true].into_iter().enumerate() {
                for seed in 0..20 {
                    let mut s = sim(seed);
                    let rid = first(&s);
                    s.quit_job(rid);
                    if record {
                        s.crime.akten.entry(rid).or_default().vorstrafe_bis = s.sim_ms + DAY;
                    }
                    if !s.find_job(rid) {
                        fails[i] += 1;
                    }
                }
            }
            assert!(fails[1] > fails[0], "{fails:?}");
        }

        #[test]
        fn record_expires() {
            let mut s = sim(12);
            let rid = first(&s);
            s.crime.akten.entry(rid).or_default().vorstrafe_bis = s.sim_ms + DAY;
            assert!(s.has_record(rid));
            s.sim_ms += 2.0 * DAY;
            assert!(!s.has_record(rid));
        }
    }
}
