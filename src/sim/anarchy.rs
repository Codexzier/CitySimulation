//! Anarchie (Baustein B11): keine Stadtregierung, kein Geld, freiwillige Arbeit.
//!
//! Was die Anarchie in den anderen Teilen ändert, steht dort (Wirtschaft: Zuteilung
//! nach Bedarf wie im Kommunismus, freiwillige Arbeit wie im Grundeinkommen;
//! Politik: kein Rat; Kriminalität: Nachbarschaftswache und Ausschluss statt Polizei
//! und Gefängnis; Forschung: Freiwillige, Faktor 0,9, die Einwohner wählen). Hier steht
//! der Leitwert Zusammenhalt mit seinen Phasen und den beiden Ausgängen:
//!
//! - Zusammenhalt Z (0–100, täglich) = 0,4 · Ø Sozialbedürfnis plus 0,3 · (100 − Ø
//!   Gier) plus 0,3 · Versorgungsgrad, minus 5 je 100 Einwohner über 150 im Mittel der
//!   Viertel, minus 0,5 je bekannter Tat der letzten 5 Tage.
//! - ab 60 Selbstverwaltung, 40–59 Spannungen (Waren nur im eigenen Viertel, mehr
//!   Taten), unter 40 steht die Ordnungsfrage an: nach 10 Tagen stimmt die Versammlung
//!   ab. Ja: Stadtrat und das System der häufigsten Richtung. Nein: frühestens nach
//!   20 Tagen wieder.
//! - unter 30 und eine Bande (Täter mit Gier ab 70) von mindestens 5 % der Erwachsenen:
//!   Machtergreifung, die Stadt wird Planwirtschaft mit festem Bürgermeister.
//!
//! Beide Ausgänge sind endgültig (Rückfrage R1). Quelle: Spezifikation „Anarchie,
//! Selbststeuerung, Schnelldurchlauf und Krieg“.

use super::disaster::Art;
use super::economy::System;
use super::model::*;
use super::politics::{Groesse, Richtung, Vorhaben, BUERGER_STICHPROBE, RICHTUNGEN};
use super::research::ZENTRUM;
use super::social::FREUND_AB;
use super::Simulation;
use crate::util::r1;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Ab diesem Zusammenhalt verwaltet sich die Stadt selbst.
pub const STABIL_AB: f64 = 60.0;
/// Darunter steht die Ordnungsfrage an.
pub const ORDNUNG_UNTER: f64 = 40.0;
/// Darunter ist eine Machtergreifung möglich.
pub const MACHT_UNTER: f64 = 30.0;
/// So viele Tage unter 40, bis die Versammlung abstimmt.
pub const ORDNUNG_NACH_TAGEN: u32 = 10;
/// Scheitert die Ordnungsfrage, kommt sie frühestens nach so vielen Tagen wieder.
pub const ORDNUNG_PAUSE_TAGE: i64 = 20;
/// Bande: Täter mit mindestens dieser Gier …
pub const BANDE_GIER: u8 = 70;
/// … ab diesem Anteil der Erwachsenen
pub const BANDE_ANTEIL: f64 = 0.05;
/// Viertel bis zu dieser Größe sprechen sich ohne Mühe ab.
pub const VIERTEL_GROSS: f64 = 150.0;
/// Abzug je 100 Einwohner über `VIERTEL_GROSS`
pub const ABSPRACHE_JE_100: f64 = 5.0;
/// Abzug je bekannter Tat (gilt 5 Tage)
pub const TAT_ABZUG: f64 = 0.5;
pub const TAT_TAGE: usize = 5;
/// Nachbarschaftswache: halbe Entdeckungswirkung einer voll besetzten Polizeiwache
pub const WACHE: f64 = 0.5;
/// Ausschluss aus dem Kollektiv nach einer aufgeklärten Tat (Tage)
pub const AUSSCHLUSS_TAGE: f64 = 10.0;
/// Glück während des Ausschlusses
pub const AUSSCHLUSS_GLUECK: f64 = 10.0;
/// Tageschance, dass Ausgeschlossene auswandern
pub const AUSSCHLUSS_AUSWANDERN: f64 = 0.1;
/// Tageschance, dass sehr Ehrgeizige (ab 80) auswandern
pub const EHRGEIZ_AUSWANDERN: f64 = 0.003;
/// Freiwillige im Forschungszentrum: Begabung ab diesem Wert (oder Interesse
/// Technik oder Bildung)
pub const FORSCHUNG_BEGABUNG: u8 = 60;
/// Gegenmaßnahmen bauen Freiwillige: Sie stehen erst so viele Tage nach dem
/// Beschluss der Versammlung (doppelte Dauer)
pub const GEGENMASSNAHME_TAGE: i64 = 2;
/// Chance, dass sich Freiwillige für einen Hausbau finden (Bauleistung niedrig und
/// schwankend)
pub const BAU_FREIWILLIGE: f64 = 0.5;
/// Anteil der Zuteilung bei Knappheit für Menschen ohne Freunde
pub const OHNE_FREUNDE: f64 = 0.7;

/// Phase der Anarchie.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lage {
    #[default]
    Selbstverwaltung,
    Spannungen,
    /// Zusammenhalt unter 40: die Ordnungsfrage steht an
    Ordnungsfrage,
}

impl Lage {
    pub fn name(self) -> &'static str {
        match self {
            Lage::Selbstverwaltung => "Selbstverwaltung",
            Lage::Spannungen => "Spannungen",
            Lage::Ordnungsfrage => "Ordnungsfrage",
        }
    }

    pub fn aus(z: f64) -> Lage {
        if z >= STABIL_AB {
            Lage::Selbstverwaltung
        } else if z >= ORDNUNG_UNTER {
            Lage::Spannungen
        } else {
            Lage::Ordnungsfrage
        }
    }
}

/// Stand der Anarchie (im Spielstand unter `wirtschaft.anarchie`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Anarchie {
    pub zusammenhalt: f64,
    pub lage: Lage,
    /// Tage in Folge unter 40
    pub unter_40_tage: u32,
    /// Tag, ab dem die Ordnungsfrage wieder gestellt werden darf
    pub naechste_frage: i64,
    /// letzte Ordnungsfrage: Tag, Ja, Nein
    #[serde(skip_serializing_if = "Option::is_none")]
    pub letzte_frage: Option<(i64, u32, u32)>,
    /// beschlossene Gegenmaßnahmen: Art und Tag, an dem sie stehen
    pub bau: Vec<(Art, i64)>,
}

impl Default for Anarchie {
    fn default() -> Self {
        Self::new()
    }
}

impl Anarchie {
    pub fn new() -> Self {
        Anarchie {
            zusammenhalt: STABIL_AB,
            lage: Lage::Selbstverwaltung,
            unter_40_tage: 0,
            naechste_frage: 0,
            letzte_frage: None,
            bau: Vec::new(),
        }
    }
}

/// System, das zur politischen Richtung passt (Ordnungsfrage gewonnen).
pub fn system_der_richtung(r: Richtung) -> System {
    match r {
        Richtung::Wohlstand => System::Kapitalismus,
        Richtung::Ordnung => System::Planwirtschaft,
        Richtung::Gemeinschaft => System::Kommunismus,
        Richtung::Umwelt => System::Grundeinkommen,
    }
}

impl Simulation {
    pub fn is_anarchy(&self) -> bool {
        self.economy.system == System::Anarchie
    }

    /// Phase der Anarchie (außerhalb der Anarchie Selbstverwaltung).
    pub fn anarchy_lage(&self) -> Lage {
        self.economy
            .anarchie
            .as_ref()
            .map_or(Lage::Selbstverwaltung, |a| a.lage)
    }

    /// Waren nur im eigenen Viertel teilen (ab Spannungen).
    pub fn shares_by_district(&self) -> bool {
        self.is_anarchy() && self.anarchy_lage() != Lage::Selbstverwaltung
    }

    pub fn has_friend(&self, rid: u32) -> bool {
        self.social
            .contacts(rid)
            .iter()
            .any(|(id, n)| *n >= FREUND_AB && self.residents.contains_key(id))
    }

    /// Darf diese Person freiwillig im Forschungszentrum arbeiten?
    pub fn volunteers_for_research(&self, r: &Resident) -> bool {
        let t = self.traits(r);
        t.begabung >= FORSCHUNG_BEGABUNG
            || t.interessen.iter().any(|i| {
                matches!(
                    INTERESSEN.get(usize::from(*i)),
                    Some(&"Technik" | &"Bildung")
                )
            })
    }

    /// Darf diese Person die Stelle annehmen? In der Anarchie besetzen nur Freiwillige
    /// mit Begabung ab 60 oder Interesse Technik oder Bildung das Forschungszentrum.
    pub fn may_take(&self, r: &Resident, b: &Building) -> bool {
        !(self.is_anarchy() && b.key == ZENTRUM) || self.volunteers_for_research(r)
    }

    /// Wird aus dem Kollektiv ausgeschlossen (nach einer aufgeklärten Tat)?
    pub fn excluded(&self, rid: u32) -> bool {
        self.crime
            .akte(rid)
            .is_some_and(|a| a.ausschluss_bis > self.sim_ms)
    }

    /// Glück in der Anarchie: Gesellige und wenig Ehrgeizige sind zufriedener, sehr
    /// Ehrgeizige unzufrieden.
    pub fn anarchy_happiness(&self, r: &Resident) -> f64 {
        let t = self.traits(r);
        let mut h = 0.0;
        if t.sozial >= 67 {
            h += 4.0;
        }
        if t.ehrgeiz >= 75 {
            h -= 6.0;
        } else if t.ehrgeiz < 34 {
            h += 2.0;
        }
        h
    }

    /// Mehr Taten in Spannungen (×1,2) und unter 40 (×1,4).
    pub fn anarchy_crime_factor(&self) -> f64 {
        if !self.is_anarchy() {
            return 1.0;
        }
        match self.anarchy_lage() {
            Lage::Selbstverwaltung => 1.0,
            Lage::Spannungen => 1.2,
            Lage::Ordnungsfrage => 1.4,
        }
    }

    /// Zusammenhalt heute (0–100).
    pub fn cohesion(&self) -> f64 {
        let (mut n, mut sozial, mut gier) = (0.0, 0.0, 0.0);
        for r in self.residents.values() {
            if self.phase(r) < Phase::Ausbildung {
                continue;
            }
            let t = self.traits(r);
            n += 1.0;
            sozial += f64::from(t.sozial.min(100));
            gier += f64::from(t.gier.min(100));
        }
        if n == 0.0 {
            return STABIL_AB;
        }
        let versorgung = self.economy.kennzahlen.versorgung.gesamt;
        let mut z = 0.4 * sozial / n + 0.3 * (100.0 - gier / n) + 0.3 * versorgung;
        // große Viertel: Absprache wird schwerer
        let mut je_viertel: BTreeMap<usize, f64> = BTreeMap::new();
        for b in self.buildings.values() {
            if b.kind == BuildingKind::Wohnen && !b.bewohner.is_empty() {
                *je_viertel.entry(b.d).or_default() += b.bewohner.len() as f64;
            }
        }
        if !je_viertel.is_empty() {
            let abzug: f64 = je_viertel
                .values()
                .map(|n| ABSPRACHE_JE_100 * (n - VIERTEL_GROSS).max(0.0) / 100.0)
                .sum();
            z -= abzug / je_viertel.len() as f64;
        }
        // bekannte Taten der letzten 5 Tage
        let taten: u32 = self
            .crime
            .tage
            .iter()
            .rev()
            .take(TAT_TAGE)
            .map(|c| c.bekannt)
            .sum();
        z -= TAT_ABZUG * f64::from(taten);
        z.clamp(0.0, 100.0)
    }

    fn adults_sample(&self) -> Vec<&Resident> {
        let adults: Vec<&Resident> = self
            .residents
            .values()
            .filter(|r| self.phase(r) >= Phase::Ausbildung)
            .collect();
        let schritt = (adults.len() / BUERGER_STICHPROBE).max(1);
        adults.into_iter().step_by(schritt).collect()
    }

    /// Ordnungsfrage in der Versammlung: Ja, wer Sicherheit will oder unzufrieden ist
    /// (Mittel aus Sicherheitswert und 100 − Glück) mehr als Gemeinschaft (Annahme).
    pub fn order_vote(&self) -> (u32, u32) {
        let (mut ja, mut nein) = (0, 0);
        for r in self.adults_sample() {
            let w = self.werte(r);
            let fuer = 0.5 * f64::from(w.sicherheit) + 0.5 * (100.0 - r.glueck);
            if fuer > f64::from(w.gemeinschaft) {
                ja += 1;
            } else {
                nein += 1;
            }
        }
        (ja, nein)
    }

    /// Häufigste politische Richtung der Erwachsenen.
    pub fn most_common_direction(&self) -> Richtung {
        let mut n = [0u32; 4];
        for r in self.adults_sample() {
            let i = RICHTUNGEN
                .iter()
                .position(|x| *x == self.werte(r).richtung())
                .unwrap_or(0);
            n[i] += 1;
        }
        let best = (0..4)
            .max_by_key(|i| (n[*i], std::cmp::Reverse(*i)))
            .unwrap_or(0);
        RICHTUNGEN[best]
    }

    /// Bande: Erwachsene mit Gier ab 70, die schon Taten begangen haben (gierigste zuerst).
    pub fn gang(&self) -> Vec<u32> {
        let mut g: Vec<(u32, u8)> = self
            .residents
            .values()
            .filter(|r| self.phase(r) >= Phase::Ausbildung)
            .filter(|r| self.crime.akte(r.id).is_some_and(|a| a.taten > 0))
            .map(|r| (r.id, self.traits(r).gier.min(100)))
            .filter(|(_, gier)| *gier >= BANDE_GIER)
            .collect();
        g.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        g.into_iter().map(|x| x.0).collect()
    }

    fn adult_count(&self) -> usize {
        self.residents
            .values()
            .filter(|r| self.phase(r) >= Phase::Ausbildung)
            .count()
    }

    /// Versammlung über eine Gegenmaßnahme (Nutzen wie beim Bürgerentscheid).
    fn assembly_approves(&self, art: Art) -> (u32, u32) {
        let lage = self.politics.lage.clone();
        let glaubt = |g: Groesse| lage.get(&g).copied().unwrap_or(0.0);
        let (mut ja, mut nein) = (0, 0);
        for r in self.adults_sample() {
            if self.utility(&self.werte(r), &glaubt, Vorhaben::Gegenmassnahme(art)) > 0.0 {
                ja += 1;
            } else {
                nein += 1;
            }
        }
        (ja, nein)
    }

    /// Tagesabschluss der Anarchie (nach der Politik).
    pub(crate) fn anarchy_day(&mut self) {
        if !self.is_anarchy() {
            return;
        }
        let tag = self.day_index();
        let z = self.cohesion();
        self.economy.kennzahlen.zusammenhalt = Some(r1(z));
        let a = self.economy.anarchie.get_or_insert_with(Anarchie::new);
        let vorher = a.lage;
        a.zusammenhalt = z;
        a.lage = Lage::aus(z);
        a.unter_40_tage = if z < ORDNUNG_UNTER {
            a.unter_40_tage + 1
        } else {
            0
        };
        let (lage, unter, naechste) = (a.lage, a.unter_40_tage, a.naechste_frage);
        if lage != vorher {
            let text = match lage {
                Lage::Selbstverwaltung => format!(
                    "Zusammenhalt {}: Die Viertel verwalten sich wieder selbst",
                    z.round()
                ),
                Lage::Spannungen => format!(
                    "Zusammenhalt {}: Spannungen, die Viertel teilen nur noch untereinander",
                    z.round()
                ),
                Lage::Ordnungsfrage => format!(
                    "Zusammenhalt {}: Rufe nach einer Ordnung werden laut",
                    z.round()
                ),
            };
            self.announce(Kat::Politik, text);
        }
        // Machtergreifung vor der Ordnungsfrage
        if z < MACHT_UNTER {
            let bande = self.gang();
            let adults = self.adult_count().max(1);
            if !bande.is_empty() && bande.len() as f64 >= BANDE_ANTEIL * adults as f64 {
                self.seize_power(&bande);
                return;
            }
        }
        if lage == Lage::Ordnungsfrage && unter >= ORDNUNG_NACH_TAGEN && tag >= naechste {
            self.hold_order_question();
            if !self.is_anarchy() {
                return;
            }
        }
        self.assembly_countermeasures(tag);
        self.excluded_leave();
    }

    /// Versammlung zur Ordnungsfrage; Ja führt in das System der häufigsten Richtung.
    pub(crate) fn hold_order_question(&mut self) {
        let tag = self.day_index();
        let (ja, nein) = self.order_vote();
        if let Some(a) = self.economy.anarchie.as_mut() {
            a.letzte_frage = Some((tag, ja, nein));
        }
        if ja > nein {
            let richtung = self.most_common_direction();
            let neu = system_der_richtung(richtung);
            self.announce(
                Kat::Politik,
                format!(
                    "Ordnungsfrage: Die Versammlung will eine Ordnung ({ja} zu {nein}). Häufigste Richtung ist {}, die Stadt wird {}",
                    richtung.name(),
                    neu.name()
                ),
            );
            self.leave_anarchy(neu, None);
        } else {
            if let Some(a) = self.economy.anarchie.as_mut() {
                a.naechste_frage = tag + ORDNUNG_PAUSE_TAGE;
            }
            self.announce(
                Kat::Politik,
                format!(
                    "Ordnungsfrage: Die Versammlung bleibt bei der Selbstverwaltung ({ja} zu {nein}); frühestens in {ORDNUNG_PAUSE_TAGE} Tagen wieder"
                ),
            );
        }
    }

    /// Machtergreifung: Die Bande übernimmt, ihr Anführer bleibt Bürgermeister.
    pub(crate) fn seize_power(&mut self, bande: &[u32]) {
        let Some(&chef) = bande.first() else {
            return;
        };
        let name = self
            .residents
            .get(&chef)
            .map(|r| format!("{} {}", r.vn, r.nn))
            .unwrap_or_default();
        self.announce(
            Kat::Politik,
            format!(
                "Machtergreifung: Eine Bande aus {} Tätern übernimmt die Stadt, {name} regiert als Bürgermeister. Die Stadt wird Planwirtschaft",
                bande.len()
            ),
        );
        self.leave_anarchy(System::Planwirtschaft, Some(bande));
    }

    /// Wechsel aus der Anarchie (endgültig): neues System, Steuern, Stadtrat.
    pub(crate) fn leave_anarchy(&mut self, neu: System, bande: Option<&[u32]>) {
        self.economy.system = neu;
        self.economy.anarchie = None;
        let warnungen = std::mem::take(&mut self.politics.warnungen);
        let lage = std::mem::take(&mut self.politics.lage);
        self.politics = super::politics::Politics::new(self.cfg.start_steuer);
        self.politics.warnungen = warnungen;
        self.politics.lage = lage;
        self.politics.naechste_wahl = self.day_index() + super::politics::WAHL_TAGE;
        match bande {
            Some(b) => {
                // Anführer und die Gierigsten der Bande besetzen den Rat
                let sitze = self.seats().max(1);
                for (i, id) in b.iter().take(sitze).enumerate() {
                    self.add_council_member(*id, 0, 60.0);
                    if i == 0 {
                        if let Some(m) = self.politics.rat.iter_mut().find(|m| m.id == *id) {
                            m.buergermeister = true;
                        }
                    }
                }
                // freie Sitze ernennt der Rat (Planwirtschaft behält den Bürgermeister)
                self.hold_election(true);
            }
            None => self.start_politics(),
        }
        self.refresh_factory_jobs();
    }

    /// Beschlossene Vorwarnungen: Versammlung stimmt ab, Freiwillige bauen 2 Tage.
    fn assembly_countermeasures(&mut self, tag: i64) {
        let offen = std::mem::take(&mut self.politics.warnungen);
        for art in offen {
            let geplant = self
                .economy
                .anarchie
                .as_ref()
                .is_some_and(|a| a.bau.iter().any(|(x, _)| *x == art));
            if geplant || !self.countermeasure_needed(art) {
                continue;
            }
            let (ja, nein) = self.assembly_approves(art);
            if ja > nein {
                if let Some(a) = self.economy.anarchie.as_mut() {
                    a.bau.push((art, tag + GEGENMASSNAHME_TAGE));
                }
                self.announce(
                    Kat::Katastrophe,
                    format!(
                        "Versammlung: Gegenmaßnahme gegen {} beschlossen ({ja} zu {nein}); Freiwillige bauen sie in {GEGENMASSNAHME_TAGE} Tagen",
                        art.name()
                    ),
                );
            } else {
                self.announce(
                    Kat::Katastrophe,
                    format!(
                        "Versammlung: keine Gegenmaßnahme gegen {} ({ja} zu {nein})",
                        art.name()
                    ),
                );
            }
        }
        let faellig: Vec<Art> = self
            .economy
            .anarchie
            .as_ref()
            .map(|a| {
                a.bau
                    .iter()
                    .filter(|(_, t)| *t <= tag)
                    .map(|(x, _)| *x)
                    .collect()
            })
            .unwrap_or_default();
        if let Some(a) = self.economy.anarchie.as_mut() {
            a.bau.retain(|(_, t)| *t > tag);
        }
        for art in faellig {
            self.build_countermeasure(art);
        }
    }

    /// Ausgeschlossene und sehr Ehrgeizige wandern eher aus.
    fn excluded_leave(&mut self) {
        let ids: Vec<(u32, bool, bool)> = self
            .residents
            .values()
            .filter(|r| self.phase(r) >= Phase::Ausbildung)
            .map(|r| (r.id, self.excluded(r.id), self.traits(r).ehrgeiz >= 80))
            .collect();
        let mut gehen = Vec::new();
        for (rid, aus, ehrgeiz) in ids {
            let p = if aus {
                AUSSCHLUSS_AUSWANDERN
            } else if ehrgeiz {
                EHRGEIZ_AUSWANDERN
            } else {
                continue;
            };
            if self.rng.chance(p) {
                gehen.push(rid);
            }
        }
        if !gehen.is_empty() {
            let k = gehen.len();
            self.emigrate(&gehen);
            self.push_news(
                Kat::Leben,
                format!("{k} Einwohner verlassen die Kollektive und wandern aus"),
            );
        }
    }

    /// Kurzstand für Ansicht und API.
    pub fn anarchy_view(&self) -> Option<serde_json::Value> {
        let a = self.economy.anarchie.as_ref()?;
        Some(serde_json::json!({
            "zusammenhalt": r1(a.zusammenhalt),
            "lage": a.lage.name(),
            "unter40Tage": a.unter_40_tage,
            "letzteFrage": a.letzte_frage,
            "wache": WACHE,
            "ausschlussTage": AUSSCHLUSS_TAGE,
            "naechsteFrageTag": a.naechste_frage + 1,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::testutil::{cfg, quiet_sim};

    /// Anarchie mit `n` Erwachsenen.
    fn city(n: usize) -> Simulation {
        let mut c = cfg(21);
        c.wirtschaft = System::Anarchie;
        let mut s = quiet_sim(c);
        s.create_with(|s| {
            for _ in 0..n {
                s.spawn_resident(0.0);
            }
        });
        s
    }

    fn set_all(s: &mut Simulation, sozial: u8, gier: u8) {
        for r in s.residents.values_mut() {
            if let Some(e) = r.eig.as_mut() {
                e.sozial = sozial;
                e.gier = gier;
            }
        }
    }

    mod lage_aus {
        use super::*;

        #[test]
        fn thresholds_follow_the_specification() {
            assert_eq!(Lage::aus(60.0), Lage::Selbstverwaltung);
            assert_eq!(Lage::aus(59.9), Lage::Spannungen);
            assert_eq!(Lage::aus(40.0), Lage::Spannungen);
            assert_eq!(Lage::aus(39.9), Lage::Ordnungsfrage);
        }

        #[test]
        fn names_are_german() {
            assert_eq!(Lage::Selbstverwaltung.name(), "Selbstverwaltung");
            assert_eq!(Lage::Ordnungsfrage.name(), "Ordnungsfrage");
        }
    }

    mod system_der_richtung {
        use super::*;

        #[test]
        fn each_direction_has_its_system() {
            assert_eq!(
                system_der_richtung(Richtung::Wohlstand),
                System::Kapitalismus
            );
            assert_eq!(
                system_der_richtung(Richtung::Ordnung),
                System::Planwirtschaft
            );
            assert_eq!(
                system_der_richtung(Richtung::Gemeinschaft),
                System::Kommunismus
            );
            assert_eq!(
                system_der_richtung(Richtung::Umwelt),
                System::Grundeinkommen
            );
        }

        #[test]
        fn anarchy_is_never_a_target() {
            for r in RICHTUNGEN {
                assert_ne!(system_der_richtung(r), System::Anarchie);
            }
        }
    }

    mod cohesion {
        use super::*;

        #[test]
        fn social_and_modest_people_hold_together() {
            let mut s = city(30);
            set_all(&mut s, 90, 10);
            let hoch = s.cohesion();
            set_all(&mut s, 10, 90);
            let tief = s.cohesion();
            assert!(hoch > 60.0, "{hoch}");
            assert!(tief < 40.0, "{tief}");
        }

        #[test]
        fn known_crimes_lower_it_for_five_days() {
            let mut s = city(30);
            set_all(&mut s, 70, 30);
            let vorher = s.cohesion();
            s.crime.tage.push(crate::sim::crime::CrimeDay {
                bekannt: 10,
                ..Default::default()
            });
            assert!((vorher - s.cohesion() - 5.0).abs() < 1e-9);
            for _ in 0..TAT_TAGE {
                s.crime.tage.push(Default::default());
            }
            assert!((s.cohesion() - vorher).abs() < 1e-9);
        }
    }

    mod anarchy_day {
        use super::*;

        #[test]
        fn has_no_council_and_no_police_station() {
            let mut s = city(120);
            assert!(s.politics.rat.is_empty());
            assert_eq!(s.seats(), 0);
            s.crime_day();
            s.politics_day();
            s.anarchy_day();
            assert!(s.politics.rat.is_empty());
            assert_eq!(s.count_key("polizei"), 0);
            assert!((s.police_coverage() - WACHE).abs() < 1e-9);
        }

        #[test]
        fn ten_days_below_forty_start_the_order_question() {
            let mut s = city(60);
            set_all(&mut s, 5, 95);
            for _ in 0..ORDNUNG_NACH_TAGEN - 1 {
                s.anarchy_day();
                assert!(s.economy.anarchie.as_ref().unwrap().letzte_frage.is_none());
            }
            assert_eq!(s.anarchy_lage(), Lage::Ordnungsfrage);
            s.anarchy_day();
            let a = s.economy.anarchie.clone();
            let gestellt = a.is_none_or(|a| a.letzte_frage.is_some());
            assert!(gestellt, "nach 10 Tagen stimmt die Versammlung ab");
            assert!(s.news.iter().any(|n| n.text.starts_with("Ordnungsfrage")));
        }

        #[test]
        fn a_yes_brings_a_council_and_the_system_of_the_direction() {
            let mut s = city(60);
            for r in s.residents.values_mut() {
                r.glueck = 10.0;
                if let Some(e) = r.eig.as_mut() {
                    e.werte = Some(crate::sim::politics::Werte::from_arr(
                        [0.9, 0.95, 0.1, 0.1, 0.1],
                        50,
                    ));
                }
            }
            s.hold_order_question();
            assert_eq!(s.economy.system, System::Planwirtschaft);
            assert!(s.economy.anarchie.is_none());
            assert!(!s.politics.rat.is_empty());
        }

        #[test]
        fn a_no_waits_twenty_days() {
            let mut s = city(60);
            for r in s.residents.values_mut() {
                r.glueck = 90.0;
                if let Some(e) = r.eig.as_mut() {
                    e.werte = Some(crate::sim::politics::Werte::from_arr(
                        [0.1, 0.1, 0.1, 0.95, 0.1],
                        50,
                    ));
                }
            }
            s.hold_order_question();
            assert!(s.is_anarchy());
            let a = s.economy.anarchie.as_ref().unwrap();
            assert_eq!(a.naechste_frage, s.day_index() + ORDNUNG_PAUSE_TAGE);
        }

        #[test]
        fn a_gang_seizes_power_and_keeps_its_mayor() {
            let mut s = city(60);
            set_all(&mut s, 5, 95);
            let ids: Vec<u32> = s.residents.keys().copied().take(5).collect();
            for id in &ids {
                s.crime.akten.entry(*id).or_default().taten = 2;
            }
            // bekannte Taten drücken den Zusammenhalt unter 30
            s.crime.tage.push(crate::sim::crime::CrimeDay {
                bekannt: 20,
                ..Default::default()
            });
            assert!(s.cohesion() < MACHT_UNTER, "{}", s.cohesion());
            s.anarchy_day();
            assert_eq!(s.economy.system, System::Planwirtschaft);
            let bm = s.politics.rat.iter().find(|m| m.buergermeister).unwrap().id;
            assert!(ids.contains(&bm));
            // regulär gewählt wird nicht neu: der Bürgermeister bleibt
            s.hold_election(true);
            let bm2 = s.politics.rat.iter().find(|m| m.buergermeister).unwrap().id;
            assert_eq!(bm, bm2);
        }

        #[test]
        fn a_small_gang_is_not_enough() {
            let mut s = city(60);
            set_all(&mut s, 5, 95);
            let id = *s.residents.keys().next().unwrap();
            s.crime.akten.entry(id).or_default().taten = 2;
            s.crime.tage.push(crate::sim::crime::CrimeDay {
                bekannt: 20,
                ..Default::default()
            });
            s.anarchy_day();
            assert!(s.is_anarchy(), "1 von 60 sind weniger als 5 %");
        }

        #[test]
        fn countermeasure_waits_for_the_assembly_and_two_days() {
            let mut s = city(60);
            crate::sim::testutil::learn(&mut s, &["M1"]);
            s.politics.lage.insert(Groesse::Kranke, 0.2);
            assert!(s.politics_decides(Art::Pandemie));
            let tag = s.day_index();
            s.assembly_countermeasures(tag);
            let a = s.economy.anarchie.clone().unwrap();
            assert_eq!(a.bau[0], (Art::Pandemie, tag + GEGENMASSNAHME_TAGE));
            assert_eq!(s.count_key("krankenhaus"), 0);
            s.assembly_countermeasures(tag + GEGENMASSNAHME_TAGE);
            assert_eq!(s.count_key("krankenhaus"), 1);
        }
    }

    mod may_take {
        use super::*;

        #[test]
        fn only_volunteers_staff_the_research_centre() {
            let mut s = city(10);
            let center = s.research_center().unwrap().clone();
            let mut r = s.residents.values().next().unwrap().clone();
            if let Some(e) = r.eig.as_mut() {
                e.begabung = 30;
                e.interessen = [2, KEIN_INTERESSE];
            }
            assert!(!s.may_take(&r, &center));
            if let Some(e) = r.eig.as_mut() {
                e.interessen = [3, KEIN_INTERESSE];
            }
            assert!(s.may_take(&r, &center));
            s.economy.system = System::Kommunismus;
            if let Some(e) = r.eig.as_mut() {
                e.interessen = [2, KEIN_INTERESSE];
            }
            assert!(s.may_take(&r, &center));
        }

        #[test]
        fn other_jobs_are_open_to_all() {
            let s = city(10);
            let farm = s
                .buildings
                .values()
                .find(|b| b.key == crate::sim::supply::FARM)
                .unwrap()
                .clone();
            let r = s.residents.values().next().unwrap().clone();
            assert!(s.may_take(&r, &farm));
        }
    }
}
