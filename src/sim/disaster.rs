//! Katastrophen (Baustein B7): Hungersnot, Stromausfall, starke Verschmutzung und
//! Pandemie entstehen aus dem Zustand der Stadt, nie aus reinem Zufall.
//!
//! Ablauf je Katastrophe (Spezifikation „Versorgung, Katastrophen …“):
//! Normal → Vorwarnung (Schwellwert überschritten, Ereignislog meldet, die Stadt
//! reagiert mit der Gegenmaßnahme) → Ausbruch (die Ursache hält die Vorwarnzeit von
//! 2 Tagen an) → Abklingen (Ursache seit 12 Stunden behoben, Folgen klingen über
//! 3 Tage ab) → Normal. Ketten sind erlaubt, dieselbe Katastrophe läuft nie doppelt.
//!
//! Annahmen: Eine vorhandene Gegenmaßnahme (Lager, Reservekraftwerk, Klärwerk,
//! Krankenhaus) lässt die Vorwarnzeit halb so schnell ablaufen und halbiert die Folgen.
//! Roter Bereich der Luft = Index unter 40. Krankheit: Tageschance 0,2 %, 3 Tage krank,
//! danach 20 Tage immun; Ansteckung je Viertel nach Anteil der Kranken und Dichte.

use super::model::*;
use super::supply::STORE;
use super::tech::Ziel;
use super::world::DISTRICTS;
use super::Simulation;
use crate::config::{DAY, HOUR};
use crate::util::r1;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Vorwarnzeit bis zum Ausbruch in Stunden (Feuerwehr +1 Tag, Frühwarnsystem ×2)
pub const VORWARNZEIT_H: f64 = 48.0;
/// Vorwarnung endet nach so vielen Stunden ohne Warnzeichen
pub const ENTWARNUNG_H: f64 = 6.0;
/// Ausbruch endet nach so vielen Stunden ohne Ursache
pub const ENDE_H: f64 = 12.0;
/// Folgen klingen über so viele Stunden ab
pub const ABKLINGEN_H: f64 = 72.0;

/// Hungersnot: Lager unter so vielen Tagesbedarfen (Vorratshaltung warnt bei 2)
pub const HUNGER_TAGE: f64 = 1.0;
pub const HUNGER_TAGE_FRUEH: f64 = 2.0;
/// Stromausfall: Verbrauch über 90 % der Leistung (Intelligentes Stromnetz warnt ab 80 %)
pub const STROM_AB: f64 = 0.9;
pub const STROM_AB_FRUEH: f64 = 0.8;
/// Verschmutzung: Luftqualität im roten Bereich
pub const LUFT_ROT: f64 = 40.0;
/// Pandemie: so viele Kranke in einem Viertel
pub const KRANKE_AB: f64 = 0.05;
/// kleinere Viertel zählen für die Pandemie-Warnung nicht
pub const KRANKE_MIN_VIERTEL: usize = 20;

/// Tageschance, ohne Ansteckung krank zu werden
pub const KRANK_BASIS: f64 = 0.002;
/// Krankheitsdauer in Tagen
pub const KRANK_TAGE: f64 = 3.0;
/// Immun nach Krankheit (Tage)
pub const IMMUN_TAGE: f64 = 20.0;
/// Immun nach Impfung (Tage)
pub const IMPF_IMMUN_TAGE: f64 = 40.0;
/// Ansteckung je Tag bei 100 % Kranken im Viertel und Dichte 1
pub const UEBERTRAGUNG: f64 = 0.5;
/// Einwohner je Viertel, bei denen die Dichte 1 ist
pub const DICHTE_REF: f64 = 300.0;
/// Einwohner, die ein voll besetztes Krankenhaus versorgt
pub const KRANKENHAUS_EINWOHNER: f64 = 2000.0;
/// Impfprogramm: Anteil der nicht Immunen, die je Tag geimpft werden
pub const IMPF_ANTEIL: f64 = 0.03;
/// Quarantäne senkt die Ansteckung im Viertel auf diesen Anteil
pub const QUARANTAENE: f64 = 0.3;
/// Tageschance kranker Rentner, im Ausbruch der Pandemie zu sterben
pub const TOD_PANDEMIE: f64 = 0.04;
/// Tageschance der Rentner, nach langer Hungersnot zu sterben
pub const TOD_HUNGER: f64 = 0.02;
/// ab so vielen Tagen Hungersnot gibt es Todesfälle
pub const HUNGER_TOD_AB_TAGEN: f64 = 3.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Art {
    Hungersnot,
    Stromausfall,
    Verschmutzung,
    Pandemie,
}

pub const ARTEN: [Art; 4] = [
    Art::Hungersnot,
    Art::Stromausfall,
    Art::Verschmutzung,
    Art::Pandemie,
];

impl Art {
    pub fn name(self) -> &'static str {
        match self {
            Art::Hungersnot => "Hungersnot",
            Art::Stromausfall => "Stromausfall",
            Art::Verschmutzung => "Starke Verschmutzung",
            Art::Pandemie => "Pandemie",
        }
    }

    /// Katalogschlüssel der Gegenmaßnahme
    pub fn gegenmassnahme(self) -> &'static str {
        match self {
            Art::Hungersnot => STORE,
            Art::Stromausfall => "reservekraftwerk",
            Art::Verschmutzung => "klaerwerk",
            Art::Pandemie => "krankenhaus",
        }
    }

    /// Einheit des Messwerts für die Anzeige
    pub fn einheit(self) -> &'static str {
        match self {
            Art::Hungersnot => "Tagesbedarfe im Lager",
            Art::Stromausfall => "% der Kraftwerksleistung",
            Art::Verschmutzung => "Luftqualität",
            Art::Pandemie => "% Kranke im stärksten Viertel",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stufe {
    #[default]
    Normal,
    Vorwarnung,
    Ausbruch,
    Abklingen,
}

/// Was sich in einer Stunde geändert hat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wechsel {
    Vorwarnung,
    Entwarnung,
    Ausbruch,
    Wiederausbruch,
    Ende,
    Vorbei,
}

/// Zustand einer Katastrophe.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Lage {
    pub stufe: Stufe,
    /// Beginn der Stufe (Simulationszeit)
    pub seit: f64,
    /// Stunden mit Ursache in der Vorwarnung (mit Gegenmaßnahme halb gezählt)
    pub uhr: f64,
    /// Stunden ohne Warnzeichen (Vorwarnung) bzw. ohne Ursache (Ausbruch)
    pub ruhig: f64,
    /// Stärke der Folgen 0–1
    pub staerke: f64,
    /// letzter Messwert
    pub wert: f64,
}

impl Lage {
    /// Eine Stunde weiter. `ursache`: Schwellwert der Katastrophe überschritten;
    /// `warnung`: Warnschwelle (Forschung kann sie früher legen) überschritten;
    /// `schutz`: Gegenmaßnahme 0–1; `vorwarnzeit` in Stunden.
    pub fn advance(
        &mut self,
        now: f64,
        ursache: bool,
        warnung: bool,
        schutz: f64,
        vorwarnzeit: f64,
    ) -> Option<Wechsel> {
        let schutz = schutz.clamp(0.0, 1.0);
        let voll = 1.0 - 0.5 * schutz;
        match self.stufe {
            Stufe::Normal => {
                if warnung || ursache {
                    *self = Lage {
                        stufe: Stufe::Vorwarnung,
                        seit: now,
                        wert: self.wert,
                        ..Lage::default()
                    };
                    return Some(Wechsel::Vorwarnung);
                }
            }
            Stufe::Vorwarnung => {
                if ursache {
                    self.uhr += voll;
                }
                if warnung || ursache {
                    self.ruhig = 0.0;
                } else {
                    self.ruhig += 1.0;
                }
                if self.uhr >= vorwarnzeit {
                    self.stufe = Stufe::Ausbruch;
                    self.seit = now;
                    self.ruhig = 0.0;
                    self.staerke = voll;
                    return Some(Wechsel::Ausbruch);
                }
                if self.ruhig >= ENTWARNUNG_H {
                    *self = Lage {
                        wert: self.wert,
                        ..Lage::default()
                    };
                    self.seit = now;
                    return Some(Wechsel::Entwarnung);
                }
            }
            Stufe::Ausbruch => {
                self.staerke = voll;
                if ursache {
                    self.ruhig = 0.0;
                } else {
                    self.ruhig += 1.0;
                }
                if self.ruhig >= ENDE_H {
                    self.stufe = Stufe::Abklingen;
                    self.seit = now;
                    self.ruhig = 0.0;
                    return Some(Wechsel::Ende);
                }
            }
            Stufe::Abklingen => {
                if ursache {
                    self.stufe = Stufe::Ausbruch;
                    self.seit = now;
                    self.ruhig = 0.0;
                    self.staerke = voll;
                    return Some(Wechsel::Wiederausbruch);
                }
                self.staerke = (self.staerke - 1.0 / ABKLINGEN_H).max(0.0);
                if self.staerke <= 0.0 {
                    *self = Lage {
                        wert: self.wert,
                        ..Lage::default()
                    };
                    self.seit = now;
                    return Some(Wechsel::Vorbei);
                }
            }
        }
        None
    }

    /// Stärke der Folgen (nur im Ausbruch und beim Abklingen).
    pub fn wirkung(&self) -> f64 {
        match self.stufe {
            Stufe::Ausbruch | Stufe::Abklingen => self.staerke,
            _ => 0.0,
        }
    }
}

/// Katastrophen der Stadt (im Spielstand).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Disasters {
    #[serde(default)]
    pub lagen: BTreeMap<Art, Lage>,
    /// Ausbrüche je Art seit Gründung
    #[serde(default)]
    pub ausbrueche: BTreeMap<Art, u32>,
    /// Todesfälle je Art seit Gründung
    #[serde(default)]
    pub tote: BTreeMap<Art, u32>,
    /// Viertel unter Quarantäne (Bakteriologie)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quarantaene: Option<usize>,
}

impl Disasters {
    pub fn lage(&self, art: Art) -> Lage {
        self.lagen.get(&art).cloned().unwrap_or_default()
    }

    pub fn stufe(&self, art: Art) -> Stufe {
        self.lagen.get(&art).map_or(Stufe::Normal, |l| l.stufe)
    }

    pub fn wirkung(&self, art: Art) -> f64 {
        self.lagen.get(&art).map_or(0.0, Lage::wirkung)
    }
}

/// Anzeige einer Katastrophe im Browser.
#[derive(Debug, Clone, Serialize)]
pub struct LageView {
    pub art: Art,
    pub name: &'static str,
    pub stufe: Stufe,
    pub wert: f64,
    pub einheit: &'static str,
    /// Warnschwelle in der Einheit des Werts
    pub schwelle: f64,
    pub staerke: f64,
    /// Stunden in der Stufe
    pub stunden: f64,
    /// Stunden bis zum Ausbruch (nur in der Vorwarnung)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ausbruch_in: Option<f64>,
    pub gegenmassnahme: &'static str,
    pub schutz: f64,
    pub ausbrueche: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct DisasterStats {
    pub lagen: Vec<LageView>,
    pub kranke: usize,
    pub kranke_prozent: f64,
    pub geimpft: usize,
    pub versorgung_gesundheit: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quarantaene: Option<&'static str>,
}

/// Zahl mit einer Nachkommastelle und deutschem Komma.
fn dez(v: f64) -> String {
    format!("{v:.1}").replace('.', ",")
}

impl Simulation {
    // ------------------------------------------------------------------ Messen
    /// Vorwarnzeit in Stunden: Feuerwehr (SI3) +1 Tag, Frühwarnsystem (SI7) verdoppelt.
    pub fn warning_hours(&self) -> f64 {
        let mut h = VORWARNZEIT_H;
        if self.research.has("SI3") {
            h += 24.0;
        }
        if self.research.has("SI7") {
            h *= 2.0;
        }
        h
    }

    /// Messwert je Katastrophe.
    pub fn disaster_metric(&self, art: Art) -> f64 {
        match art {
            Art::Hungersnot => {
                let pop = self.residents.len() as f64;
                if pop > 0.0 {
                    self.supply.lager.bestand / pop
                } else {
                    99.0
                }
            }
            Art::Stromausfall => self.supply.strom_last,
            Art::Verschmutzung => self.air_quality().index,
            Art::Pandemie => self
                .sick_by_district()
                .iter()
                .filter(|(n, _)| *n >= KRANKE_MIN_VIERTEL)
                .map(|(n, k)| *k as f64 / *n as f64)
                .fold(0.0, f64::max),
        }
    }

    /// Warnschwelle (Vorratshaltung und Intelligentes Stromnetz warnen früher).
    pub fn warn_threshold(&self, art: Art) -> f64 {
        match art {
            Art::Hungersnot if self.research.has("I1") => HUNGER_TAGE_FRUEH,
            Art::Hungersnot => HUNGER_TAGE,
            Art::Stromausfall if self.research.has("I5") => STROM_AB_FRUEH,
            Art::Stromausfall => STROM_AB,
            Art::Verschmutzung => LUFT_ROT,
            Art::Pandemie => KRANKE_AB,
        }
    }

    /// (Ursache, Warnzeichen) für einen Messwert.
    pub fn disaster_signals(&self, art: Art, m: f64) -> (bool, bool) {
        let w = self.warn_threshold(art);
        match art {
            Art::Hungersnot => (m < HUNGER_TAGE, m < w),
            Art::Stromausfall => (m >= STROM_AB, m >= w),
            Art::Verschmutzung => (m < LUFT_ROT, m < w),
            Art::Pandemie => (m >= KRANKE_AB, m >= w),
        }
    }

    /// Gegenmaßnahme 0–1: genug Lager für den Winter, Reservekraftwerk, Klärwerk,
    /// Krankenhausversorgung.
    pub fn protection(&self, art: Art) -> f64 {
        match art {
            Art::Hungersnot => {
                let need = self.food_stores_for_winter().max(1) as f64;
                (self.food_stores() as f64 / need).min(1.0)
            }
            Art::Stromausfall | Art::Verschmutzung => {
                if self.count_key(art.gegenmassnahme()) > 0 {
                    1.0
                } else {
                    0.0
                }
            }
            Art::Pandemie => self.health_coverage(),
        }
    }

    /// Anteil der Einwohner, die ein Krankenhaus versorgt (Besetzung zählt, ein leeres
    /// Krankenhaus hilft zu einem Viertel).
    pub fn health_coverage(&self) -> f64 {
        let pop = self.residents.len() as f64;
        if pop <= 0.0 {
            return 1.0;
        }
        let plaetze: f64 = self
            .buildings
            .values()
            .filter(|b| b.key == "krankenhaus")
            .map(|b| {
                let besetzt = if b.jobs > 0 {
                    b.arbeiter.len() as f64 / f64::from(b.jobs)
                } else {
                    1.0
                };
                KRANKENHAUS_EINWOHNER * besetzt.clamp(0.25, 1.0)
            })
            .sum();
        (plaetze / pop).min(1.0)
    }

    pub fn is_sick(&self, r: &Resident) -> bool {
        r.krank_bis > self.sim_ms
    }

    /// Einwohner und Kranke je Viertel (nach Wohnung).
    pub fn sick_by_district(&self) -> Vec<(usize, usize)> {
        let mut out = vec![(0usize, 0usize); DISTRICTS.len()];
        for r in self.residents.values() {
            if let Some(b) = r.home.and_then(|h| self.buildings.get(&h)) {
                out[b.d].0 += 1;
                if self.is_sick(r) {
                    out[b.d].1 += 1;
                }
            }
        }
        out
    }

    // ------------------------------------------------------------------ Folgen
    /// Stärke einer laufenden Katastrophe (0 = keine).
    pub fn disaster(&self, art: Art) -> f64 {
        self.disasters.wirkung(art)
    }

    /// Fährt die Müllabfuhr? Stromausfall und schwere Pandemie legen sie lahm.
    pub fn waste_collection_runs(&self) -> bool {
        self.disaster(Art::Stromausfall) < 0.5 && self.disaster(Art::Pandemie) < 0.5
    }

    /// Fährt die Straßenbahn? Bei Stromausfall nicht.
    pub fn trams_run(&self) -> bool {
        self.disaster(Art::Stromausfall) < 0.5
    }

    /// Faktor für die Fabrikproduktion (Stromausfall halbiert sie bei voller Stärke).
    pub fn factory_power_factor(&self) -> f64 {
        1.0 - 0.5 * self.disaster(Art::Stromausfall)
    }

    /// Faktor für die Wasserleistung (Stadtwerke stehen, Verschmutzung).
    pub fn water_disaster_factor(&self) -> f64 {
        (1.0 - 0.7 * self.disaster(Art::Stromausfall))
            * (1.0 - 0.2 * self.disaster(Art::Verschmutzung))
    }

    /// Mietfaktor (Verschmutzung senkt die Mieten um bis zu 20 %).
    pub fn rent_disaster_factor(&self) -> f64 {
        1.0 - 0.2 * self.disaster(Art::Verschmutzung)
    }

    /// Zusätzliche Auswanderung bei starker Verschmutzung (Tageschance je Haushalt).
    pub fn emigration_disaster_chance(&self) -> f64 {
        0.01 * self.disaster(Art::Verschmutzung)
    }

    /// Glück durch Katastrophen und eigene Krankheit (≤ 0).
    pub fn disaster_happiness(&self, r: &Resident) -> f64 {
        let mut h = -10.0 * self.disaster(Art::Hungersnot)
            - 5.0 * self.disaster(Art::Verschmutzung)
            - 5.0 * self.disaster(Art::Pandemie)
            - 3.0 * self.disaster(Art::Stromausfall);
        if self.is_sick(r) {
            h -= 10.0;
        }
        h
    }

    // ------------------------------------------------------------------ Ablauf
    /// Jede Simulationsstunde: messen, Stufen fortschreiben, melden und reagieren.
    pub(crate) fn disaster_hour(&mut self) {
        let vorwarnzeit = self.warning_hours();
        for art in ARTEN {
            let m = self.disaster_metric(art);
            let (ursache, warnung) = self.disaster_signals(art, m);
            let schutz = self.protection(art);
            let now = self.sim_ms;
            let lage = self.disasters.lagen.entry(art).or_default();
            lage.wert = m;
            let wechsel = lage.advance(now, ursache, warnung, schutz, vorwarnzeit);
            if let Some(w) = wechsel {
                self.on_disaster_change(art, w, m, vorwarnzeit);
            }
        }
        // Stromausfall: Netz bricht zusammen
        let s = self.disaster(Art::Stromausfall);
        if s > 0.0 {
            self.supply.mangel.strom = self.supply.mangel.strom.max(0.6 * s);
        }
    }

    fn on_disaster_change(&mut self, art: Art, w: Wechsel, m: f64, vorwarnzeit: f64) {
        let name = art.name();
        let text = match w {
            Wechsel::Vorwarnung => {
                let text = format!(
                    "Vorwarnung {name}: {} – Ausbruch in {} Stunden, wenn sich nichts ändert",
                    self.describe_metric(art, m),
                    vorwarnzeit.round()
                );
                self.react_to_warning(art);
                text
            }
            Wechsel::Entwarnung => format!("Entwarnung: keine {name} mehr zu befürchten"),
            Wechsel::Ausbruch => {
                *self.disasters.ausbrueche.entry(art).or_default() += 1;
                format!("{name} ausgebrochen: {}", self.describe_metric(art, m))
            }
            Wechsel::Wiederausbruch => format!("{name} flammt wieder auf"),
            Wechsel::Ende => format!("{name} vorüber, die Folgen klingen ab"),
            Wechsel::Vorbei => format!("Die Folgen der {name} sind abgeklungen"),
        };
        if matches!(w, Wechsel::Vorbei) {
            self.push_news(Kat::Katastrophe, text);
        } else {
            self.announce(Kat::Katastrophe, text);
        }
    }

    fn describe_metric(&self, art: Art, m: f64) -> String {
        match art {
            Art::Hungersnot => format!("Vorrat reicht nur noch {} Tage", dez(m)),
            Art::Stromausfall => {
                format!("Stromverbrauch bei {} % der Leistung", (m * 100.0).round())
            }
            Art::Verschmutzung => format!("Luftqualität {} von 100", m.round()),
            Art::Pandemie => format!("{} % Kranke in einem Viertel", (m * 100.0).round()),
        }
    }

    /// Die Stadt reagiert auf eine Vorwarnung mit der Gegenmaßnahme, sofern sie
    /// freigeschaltet ist und fehlt (später entscheidet der Stadtrat).
    pub(crate) fn react_to_warning(&mut self, art: Art) {
        if art == Art::Hungersnot && !self.supply.notfall {
            // Notfallplan: mehr Bauern, bis das Lager wieder gefüllt ist
            self.supply.notfall = true;
            self.push_news(
                Kat::Versorgung,
                format!(
                    "Notfallplan: {} % mehr Bauern, bis das Lager wieder gefüllt ist",
                    ((super::supply::NOTFALL_BAUERN - 1.0) * 100.0).round()
                ),
            );
        }
        if self.politics_decides(art) {
            return;
        }
        self.build_countermeasure(art);
    }

    /// Baut die Gegenmaßnahme; `true`, wenn ein Gebäude entstanden ist.
    pub(crate) fn build_countermeasure(&mut self, art: Art) -> bool {
        let key = art.gegenmassnahme();
        let unlocked = match art {
            Art::Hungersnot => true,
            Art::Stromausfall => self.research.has("I3"),
            Art::Verschmutzung => self.research.has("U1"),
            Art::Pandemie => self.research.has("M1"),
        };
        if !unlocked || self.protection(art) >= 1.0 {
            return false;
        }
        let bid = if art == Art::Hungersnot {
            self.build_supply(STORE, 5)
        } else {
            self.build_public(key)
        };
        if let Some(bid) = bid {
            let name = super::catalog::get(key).map_or(key, |t| t.name);
            self.push_entry(
                Kat::Katastrophe,
                format!("Gegenmaßnahme gegen {}: neues Gebäude {name}", art.name()),
                None,
                Some(bid),
            );
            return true;
        }
        false
    }

    /// Bis zur Politik (B7c) entscheidet niemand: die Stadt baut sofort.
    pub(crate) fn politics_decides(&mut self, _art: Art) -> bool {
        false
    }

    /// Tagesabschluss: Gesundheit und Auswanderung wegen Verschmutzung.
    pub(crate) fn disaster_day(&mut self) {
        self.health_day();
        self.pollution_emigration();
    }

    /// Starke Verschmutzung: Haushalte wandern aus.
    pub(crate) fn pollution_emigration(&mut self) {
        let p = self.emigration_disaster_chance();
        if p <= 0.0 {
            return;
        }
        let mut seen = std::collections::BTreeSet::new();
        let mut gehen: Vec<u32> = Vec::new();
        let adults: Vec<u32> = self
            .residents
            .values()
            .filter(|r| r.home.is_some() && self.phase(r) >= Phase::Ausbildung)
            .map(|r| r.id)
            .collect();
        for rid in adults {
            if seen.contains(&rid) {
                continue;
            }
            let hh = self.household(rid);
            seen.extend(hh.iter().copied());
            if self.rng.chance(p) {
                gehen.extend(hh);
            }
        }
        if !gehen.is_empty() {
            let n = gehen.len();
            self.emigrate(&gehen);
            self.push_news(
                Kat::Katastrophe,
                format!("Starke Verschmutzung: {n} Einwohner ziehen weg"),
            );
        }
    }

    /// Tagesabschluss der Gesundheit: Ansteckung, Impfung, Quarantäne, Todesfälle.
    pub(crate) fn health_day(&mut self) {
        let now = self.sim_ms;
        let cov = self.health_coverage();
        let krankheit = (1.0 + self.effect(Ziel::Krankheit)).max(0.2);
        let dauer = KRANK_TAGE * krankheit * (1.0 - 0.3 * cov);
        let viertel = self.sick_by_district();
        // Quarantäne für das Viertel mit den meisten Kranken, solange die Pandemie droht
        self.disasters.quarantaene =
            if self.research.has("M4") && self.disasters.stufe(Art::Pandemie) != Stufe::Normal {
                (0..viertel.len())
                    .filter(|d| viertel[*d].0 > 0)
                    .max_by(|a, b| {
                        let sa = viertel[*a].1 as f64 / viertel[*a].0 as f64;
                        let sb = viertel[*b].1 as f64 / viertel[*b].0 as f64;
                        sa.total_cmp(&sb)
                    })
            } else {
                None
            };
        // Ketten: Stromausfall (kein Wasser) und Hunger erhöhen die Ansteckung,
        // Verschmutzung macht häufiger krank
        let kette =
            1.0 + 0.5 * self.disaster(Art::Stromausfall) + 0.3 * self.disaster(Art::Hungersnot);
        let basis = KRANK_BASIS * krankheit * (1.0 + self.disaster(Art::Verschmutzung));
        let schutz = 1.0 - 0.6 * cov;
        let rate: Vec<f64> = viertel
            .iter()
            .enumerate()
            .map(|(d, (n, k))| {
                if *n == 0 {
                    return basis;
                }
                let anteil = *k as f64 / *n as f64;
                let dichte = (*n as f64 / DICHTE_REF).clamp(0.2, 2.5);
                let q = if self.disasters.quarantaene == Some(d) {
                    QUARANTAENE
                } else {
                    1.0
                };
                basis + UEBERTRAGUNG * anteil * dichte * schutz * q * kette
            })
            .collect();
        let impfen = self.effect(Ziel::Impfprogramm) > 0.0
            && self.disasters.stufe(Art::Pandemie) != Stufe::Normal;
        let pandemie = self.disaster(Art::Pandemie);
        let hunger = self.disaster(Art::Hungersnot);
        let hunger_lang = self.disasters.stufe(Art::Hungersnot) == Stufe::Ausbruch
            && (now - self.disasters.lage(Art::Hungersnot).seit) >= HUNGER_TOD_AB_TAGEN * DAY;
        let mut tote: Vec<(u32, Art)> = Vec::new();
        let ids: Vec<u32> = self.residents.keys().copied().collect();
        for rid in ids {
            let (d, krank, immun, rente) = {
                let r = &self.residents[&rid];
                let d = r.home.and_then(|h| self.buildings.get(&h)).map(|b| b.d);
                (
                    d,
                    self.is_sick(r),
                    r.immun_bis > now,
                    self.phase(r) == Phase::Rente,
                )
            };
            if krank {
                if rente && pandemie > 0.0 && self.rng.chance(TOD_PANDEMIE * pandemie * schutz) {
                    tote.push((rid, Art::Pandemie));
                    continue;
                }
            } else if !immun {
                let p = d.map_or(basis, |d| rate[d]);
                if self.rng.chance(p.min(0.9)) {
                    let bis = now + dauer * self.rng.range(0.7, 1.3) * DAY;
                    self.set_resident(rid, |r| {
                        r.krank_bis = bis;
                        r.immun_bis = bis + IMMUN_TAGE * DAY;
                    });
                    continue;
                }
                if impfen && self.rng.chance(IMPF_ANTEIL) {
                    self.set_resident(rid, |r| r.immun_bis = now + IMPF_IMMUN_TAGE * DAY);
                }
            }
            if rente && hunger_lang && self.rng.chance(TOD_HUNGER * hunger) {
                tote.push((rid, Art::Hungersnot));
            }
        }
        // Todesfälle: Lebensende auf jetzt, `deaths` räumt auf
        let mut je_art: BTreeMap<Art, u32> = BTreeMap::new();
        for (rid, art) in &tote {
            self.set_resident(*rid, |r| r.tod = now);
            *je_art.entry(*art).or_default() += 1;
        }
        for (art, n) in je_art {
            *self.disasters.tote.entry(art).or_default() += n;
            self.push_news(
                Kat::Katastrophe,
                format!("{}: {n} Todesfälle heute", art.name()),
            );
        }
        if !tote.is_empty() {
            self.deaths();
        }
    }

    // ------------------------------------------------------------------ Anzeige
    pub fn disaster_stats(&self) -> DisasterStats {
        let vorwarnzeit = self.warning_hours();
        let lagen = ARTEN
            .iter()
            .map(|&art| {
                let l = self.disasters.lage(art);
                let (wert, schwelle) = match art {
                    Art::Stromausfall => (l.wert * 100.0, self.warn_threshold(art) * 100.0),
                    Art::Pandemie => (l.wert * 100.0, self.warn_threshold(art) * 100.0),
                    _ => (l.wert, self.warn_threshold(art)),
                };
                let schutz = self.protection(art);
                LageView {
                    art,
                    name: art.name(),
                    stufe: l.stufe,
                    wert: r1(wert),
                    einheit: art.einheit(),
                    schwelle: r1(schwelle),
                    staerke: r1(l.wirkung()),
                    stunden: ((self.sim_ms - l.seit) / HOUR).max(0.0).floor(),
                    ausbruch_in: (l.stufe == Stufe::Vorwarnung).then(|| {
                        ((vorwarnzeit - l.uhr) / (1.0 - 0.5 * schutz))
                            .max(0.0)
                            .ceil()
                    }),
                    gegenmassnahme: super::catalog::get(art.gegenmassnahme())
                        .map_or("", |t| t.name),
                    schutz: r1(schutz),
                    ausbrueche: self.disasters.ausbrueche.get(&art).copied().unwrap_or(0),
                }
            })
            .collect();
        let now = self.sim_ms;
        let kranke = self
            .residents
            .values()
            .filter(|r| r.krank_bis > now)
            .count();
        let geimpft = self
            .residents
            .values()
            .filter(|r| r.immun_bis > now && r.krank_bis <= now)
            .count();
        let n = self.residents.len().max(1) as f64;
        DisasterStats {
            lagen,
            kranke,
            kranke_prozent: r1(kranke as f64 / n * 100.0),
            geimpft,
            versorgung_gesundheit: r1(self.health_coverage() * 100.0),
            quarantaene: self.disasters.quarantaene.map(|d| DISTRICTS[d].name),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::testutil::{learn, sim};

    fn hours(l: &mut Lage, n: usize, ursache: bool, warnung: bool, schutz: f64) -> Vec<Wechsel> {
        (0..n)
            .filter_map(|i| l.advance(i as f64 * HOUR, ursache, warnung, schutz, VORWARNZEIT_H))
            .collect()
    }

    mod advance {
        use super::*;

        #[test]
        fn warning_turns_into_outbreak_after_two_days() {
            let mut l = Lage::default();
            let w = hours(&mut l, 1, true, true, 0.0);
            assert_eq!(w, vec![Wechsel::Vorwarnung]);
            let w = hours(&mut l, 47, true, true, 0.0);
            assert!(w.is_empty());
            let w = hours(&mut l, 1, true, true, 0.0);
            assert_eq!(w, vec![Wechsel::Ausbruch]);
            assert_eq!(l.stufe, Stufe::Ausbruch);
            assert_eq!(l.wirkung(), 1.0);
        }

        #[test]
        fn countermeasure_halves_clock_and_effects() {
            let mut l = Lage::default();
            hours(&mut l, 1, true, true, 1.0);
            let w = hours(&mut l, 95, true, true, 1.0);
            assert!(w.is_empty(), "{w:?}");
            let w = hours(&mut l, 1, true, true, 1.0);
            assert_eq!(w, vec![Wechsel::Ausbruch]);
            assert_eq!(l.wirkung(), 0.5);
        }

        #[test]
        fn calm_warning_ends_without_outbreak() {
            let mut l = Lage::default();
            hours(&mut l, 10, true, true, 0.0);
            let w = hours(&mut l, 6, false, false, 0.0);
            assert_eq!(w, vec![Wechsel::Entwarnung]);
            assert_eq!(l.stufe, Stufe::Normal);
            assert_eq!(l.uhr, 0.0);
        }

        #[test]
        fn early_warning_alone_does_not_advance_the_clock() {
            let mut l = Lage::default();
            let w = hours(&mut l, 200, false, true, 0.0);
            assert_eq!(w, vec![Wechsel::Vorwarnung]);
            assert_eq!(l.stufe, Stufe::Vorwarnung);
        }

        #[test]
        fn outbreak_ends_and_fades_over_three_days() {
            let mut l = Lage::default();
            hours(&mut l, 49, true, true, 0.0);
            let w = hours(&mut l, 12, false, false, 0.0);
            assert_eq!(w, vec![Wechsel::Ende]);
            hours(&mut l, 36, false, false, 0.0);
            assert!((l.wirkung() - 0.5).abs() < 0.02, "{}", l.wirkung());
            let w = hours(&mut l, 40, false, false, 0.0);
            assert_eq!(w, vec![Wechsel::Vorbei]);
            assert_eq!(l.wirkung(), 0.0);
        }

        #[test]
        fn cause_during_fading_flares_up_again() {
            let mut l = Lage::default();
            hours(&mut l, 49, true, true, 0.0);
            hours(&mut l, 12, false, false, 0.0);
            let w = hours(&mut l, 1, true, true, 0.0);
            assert_eq!(w, vec![Wechsel::Wiederausbruch]);
            assert_eq!(l.stufe, Stufe::Ausbruch);
        }
    }

    mod warning_hours {
        use super::*;

        #[test]
        fn default_is_two_days() {
            assert_eq!(sim(1).warning_hours(), 48.0);
        }

        #[test]
        fn fire_brigade_adds_a_day_and_early_warning_doubles() {
            let mut s = sim(1);
            learn(&mut s, &["SI3"]);
            assert_eq!(s.warning_hours(), 72.0);
            learn(&mut s, &["SI7"]);
            assert_eq!(s.warning_hours(), 144.0);
        }
    }

    mod disaster_signals {
        use super::*;

        #[test]
        fn power_warns_at_90_or_80_with_smart_grid() {
            let mut s = sim(2);
            assert_eq!(s.disaster_signals(Art::Stromausfall, 0.85), (false, false));
            assert_eq!(s.disaster_signals(Art::Stromausfall, 0.95), (true, true));
            learn(&mut s, &["I5"]);
            assert_eq!(s.disaster_signals(Art::Stromausfall, 0.85), (false, true));
        }

        #[test]
        fn famine_warns_earlier_with_storage_research() {
            let mut s = sim(2);
            assert_eq!(s.disaster_signals(Art::Hungersnot, 1.5), (false, false));
            assert_eq!(s.disaster_signals(Art::Hungersnot, 0.5), (true, true));
            learn(&mut s, &["I1"]);
            assert_eq!(s.disaster_signals(Art::Hungersnot, 1.5), (false, true));
        }

        #[test]
        fn pollution_and_pandemic_thresholds() {
            let s = sim(2);
            assert_eq!(s.disaster_signals(Art::Verschmutzung, 39.0), (true, true));
            assert_eq!(s.disaster_signals(Art::Verschmutzung, 41.0), (false, false));
            assert_eq!(s.disaster_signals(Art::Pandemie, 0.06), (true, true));
            assert_eq!(s.disaster_signals(Art::Pandemie, 0.04), (false, false));
        }
    }

    mod disaster_metric {
        use super::*;

        #[test]
        fn famine_metric_is_days_of_food() {
            let mut s = sim(3);
            let n = s.residents.len() as f64;
            s.supply.lager.bestand = n * 0.5;
            assert!((s.disaster_metric(Art::Hungersnot) - 0.5).abs() < 1e-9);
        }

        #[test]
        fn pandemic_metric_ignores_small_districts() {
            let mut s = sim(3);
            let now = s.sim_ms;
            for r in s.residents.values_mut() {
                r.krank_bis = now + DAY;
            }
            // 8 Einwohner: Viertel zu klein für eine Pandemie-Warnung
            assert_eq!(s.disaster_metric(Art::Pandemie), 0.0);
            assert_eq!(s.sick_by_district().iter().map(|v| v.1).sum::<usize>(), 8);
        }
    }

    mod protection {
        use super::*;

        #[test]
        fn reserve_plant_protects_against_blackout() {
            let mut s = sim(4);
            assert_eq!(s.protection(Art::Stromausfall), 0.0);
            learn(&mut s, &["I3"]);
            s.plan_research();
            assert_eq!(s.protection(Art::Stromausfall), 1.0);
        }

        #[test]
        fn hospital_covers_small_city() {
            let mut s = sim(4);
            assert_eq!(s.health_coverage(), 0.0);
            learn(&mut s, &["M1"]);
            s.plan_research();
            // 8 Einwohner, ein (auch leeres) Krankenhaus reicht
            assert_eq!(s.health_coverage(), 1.0);
        }
    }

    mod disaster_hour {
        use super::*;

        #[test]
        fn empty_store_warns_then_breaks_out() {
            let mut s = sim(5);
            s.supply.lager.bestand = 0.0;
            s.disaster_hour();
            assert_eq!(s.disasters.stufe(Art::Hungersnot), Stufe::Vorwarnung);
            assert!(s
                .news
                .iter()
                .any(|n| n.kat == Kat::Katastrophe && n.text.starts_with("Vorwarnung Hungersnot")));
            for _ in 0..200 {
                s.supply.lager.bestand = 0.0;
                s.disaster_hour();
            }
            assert_eq!(s.disasters.stufe(Art::Hungersnot), Stufe::Ausbruch);
            assert_eq!(s.disasters.ausbrueche[&Art::Hungersnot], 1);
        }

        #[test]
        fn blackout_raises_power_shortage() {
            let mut s = sim(5);
            s.disasters.lagen.insert(
                Art::Stromausfall,
                Lage {
                    stufe: Stufe::Ausbruch,
                    staerke: 1.0,
                    ..Lage::default()
                },
            );
            s.supply.strom_last = 1.2;
            s.disaster_hour();
            assert!(s.supply.mangel.strom >= 0.6);
            assert!(!s.trams_run());
            assert!(!s.waste_collection_runs());
            assert_eq!(s.factory_power_factor(), 0.5);
        }
    }

    mod react_to_warning {
        use super::*;

        #[test]
        fn famine_warning_starts_the_emergency_plan() {
            let mut s = sim(6);
            let before = s.farmers_needed();
            s.react_to_warning(Art::Hungersnot);
            assert!(s.supply.notfall);
            assert!(s.farmers_needed() >= before);
            // gefülltes Lager beendet den Notfallplan
            s.supply.lager.bestand = s.supply.lager.kapazitaet;
            s.supply_hour(s.sim_ms + HOUR);
            assert!(!s.supply.notfall);
        }

        #[test]
        fn locked_countermeasure_is_not_built() {
            let mut s = sim(6);
            let before = s.buildings.len();
            s.react_to_warning(Art::Verschmutzung);
            assert_eq!(s.buildings.len(), before);
        }

        #[test]
        fn hospitals_are_added_until_city_is_covered() {
            let mut s = sim(6);
            learn(&mut s, &["M1"]);
            assert!(s.build_countermeasure(Art::Pandemie));
            assert_eq!(s.count_key("krankenhaus"), 1);
            // versorgt: kein zweites
            assert!(!s.build_countermeasure(Art::Pandemie));
        }
    }

    mod health_day {
        use super::*;

        #[test]
        fn sick_people_infect_their_district() {
            let mut a = sim(7);
            let mut b = sim(7);
            let now = b.sim_ms;
            let ids: Vec<u32> = b.residents.keys().copied().take(4).collect();
            for id in ids {
                b.set_resident(id, |r| {
                    r.krank_bis = now + 2.0 * DAY;
                    r.immun_bis = now + 20.0 * DAY;
                });
            }
            let mut infected_a = 0;
            let mut infected_b = 0;
            for _ in 0..5 {
                let (na, nb) = (a.sim_ms, b.sim_ms);
                a.health_day();
                b.health_day();
                infected_a += a
                    .residents
                    .values()
                    .filter(|r| r.krank_bis > na && r.immun_bis > 0.0)
                    .count();
                infected_b += b.residents.values().filter(|r| r.krank_bis > nb).count();
            }
            assert!(infected_b > infected_a, "{infected_a} {infected_b}");
        }

        #[test]
        fn recovered_people_are_immune() {
            let mut s = sim(7);
            let now = s.sim_ms;
            for r in s.residents.values_mut() {
                r.immun_bis = now + 10.0 * DAY;
            }
            for _ in 0..3 {
                s.health_day();
            }
            assert!(s.residents.values().all(|r| r.krank_bis == 0.0));
        }

        #[test]
        fn pandemic_kills_sick_pensioners() {
            let mut s = sim(8);
            let now = s.sim_ms;
            s.disasters.lagen.insert(
                Art::Pandemie,
                Lage {
                    stufe: Stufe::Ausbruch,
                    staerke: 1.0,
                    ..Lage::default()
                },
            );
            let ids: Vec<u32> = s.residents.keys().copied().collect();
            for id in &ids {
                s.set_resident(*id, |r| {
                    r.krank_bis = now + 100.0 * DAY;
                    r.immun_bis = now + 120.0 * DAY;
                    // Rentner: 95 % der Lebensdauer erreicht
                    let l = r.tod - r.geb;
                    r.geb = now - 0.95 * l;
                    r.tod = r.geb + l;
                });
            }
            let n = s.residents.len();
            for _ in 0..60 {
                s.health_day();
            }
            assert!(s.residents.len() < n);
            assert!(s.disasters.tote[&Art::Pandemie] > 0);
        }

        #[test]
        fn vaccination_runs_only_when_pandemic_threatens() {
            let mut s = sim(9);
            learn(&mut s, &["M1", "M2"]);
            for _ in 0..30 {
                s.health_day();
            }
            let now = s.sim_ms;
            let geimpft = |s: &Simulation| {
                s.residents
                    .values()
                    .filter(|r| r.immun_bis > now && r.krank_bis == 0.0)
                    .count()
            };
            assert_eq!(geimpft(&s), 0);
            s.disasters.lagen.insert(
                Art::Pandemie,
                Lage {
                    stufe: Stufe::Vorwarnung,
                    ..Lage::default()
                },
            );
            for _ in 0..60 {
                s.health_day();
            }
            assert!(geimpft(&s) > 0);
        }
    }

    mod disaster_happiness {
        use super::*;

        #[test]
        fn sickness_and_famine_lower_happiness() {
            let mut s = sim(10);
            let rid = *s.residents.keys().next().unwrap();
            assert_eq!(s.disaster_happiness(&s.residents[&rid].clone()), 0.0);
            s.disasters.lagen.insert(
                Art::Hungersnot,
                Lage {
                    stufe: Stufe::Ausbruch,
                    staerke: 1.0,
                    ..Lage::default()
                },
            );
            let now = s.sim_ms;
            s.set_resident(rid, |r| r.krank_bis = now + DAY);
            assert_eq!(s.disaster_happiness(&s.residents[&rid].clone()), -20.0);
        }

        #[test]
        fn fading_disaster_counts_with_its_strength() {
            let mut s = sim(10);
            s.disasters.lagen.insert(
                Art::Verschmutzung,
                Lage {
                    stufe: Stufe::Abklingen,
                    staerke: 0.5,
                    ..Lage::default()
                },
            );
            let r = s.residents.values().next().unwrap().clone();
            assert_eq!(s.disaster_happiness(&r), -2.5);
            assert_eq!(s.rent_disaster_factor(), 0.9);
        }
    }
}
