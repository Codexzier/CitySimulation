//! Selbststeuerung (Baustein B10): Die Stadt wählt ihre Forschung selbst.
//!
//! Wer wählt, steht je Stadt fest (`Forschungswahl`, beim Gründen eingestellt):
//! - `einwohner`: Jede Person ab Ausbildung stimmt für einen der 8 Zweige. Ihre
//!   Stimme folgt aus Beruf (Gewicht 2), Interessen (1) und einer Not der Stadt (3);
//!   der Bildungsweg gewichtet die Stimme (Studium ×2, Ausbildung ×1, noch ohne
//!   Abschluss ×0,5). Gezählt wird eine Stichprobe von höchstens 600 Stimmen, im
//!   Siegerzweig nimmt die Stadt die günstigste freie Stufe.
//! - `buergermeister`: Die Bürgermeisterin oder der Bürgermeister wählt nach der
//!   eigenen politischen Richtung; eine bekannte Not geht vor. Wer studiert hat, nimmt
//!   die Stufe, die die meisten weiteren Stufen öffnet, sonst die günstigste mit
//!   sofortiger Wirkung. Ohne Stadtrat wählen die Einwohner.
//! - `hand`: wie bisher über die Ansicht, nach `FORSCHUNG_AUTO_WAHL_TAGE` Tagen die
//!   günstigste Stufe. Nur im Normalbetrieb.
//!
//! Gewählt wird sofort, wenn keine Forschung läuft. Die Wahl kostet keinen Zufall.
//! Quelle: Spezifikation „Anarchie, Selbststeuerung, Schnelldurchlauf und Krieg“.

use super::disaster::{Art, Stufe};
use super::model::*;
use super::politics::{Groesse, Mitglied, Richtung, BUERGER_STICHPROBE};
use super::tech::{self, Stage, Zweig, ZWEIGE};
use super::Simulation;
use serde::{Deserialize, Serialize};

/// Gewicht des Berufs in der eigenen Stimme
pub const STIMME_BERUF: f64 = 2.0;
/// Gewicht je Interesse
pub const STIMME_INTERESSE: f64 = 1.0;
/// Gewicht einer Not der Stadt (geht bei Gleichstand vor)
pub const STIMME_NOT: f64 = 3.0;
/// Stimmgewicht nach Bildungsweg
pub const GEWICHT_STUDIUM: f64 = 2.0;
pub const GEWICHT_AUSBILDUNG: f64 = 1.0;
pub const GEWICHT_OHNE_ABSCHLUSS: f64 = 0.5;
/// „Viele Taten“: bekannte Taten je 1.000 Einwohner in 5 Tagen (wie „die
/// Kriminalität ist hoch“ im Rat)
pub const TATEN_VIELE: f64 = 15.0;
/// „Stau“: Anteil der Erwachsenen, die am letzten Tag im Stau standen
pub const STAU_ANTEIL: f64 = 0.25;

/// Wer die Forschung wählt (Feld `forschungswahl` der Stadtvorlage).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Forschungswahl {
    Einwohner,
    #[default]
    Buergermeister,
    Hand,
}

pub const FORSCHUNGSWAHLEN: [Forschungswahl; 3] = [
    Forschungswahl::Einwohner,
    Forschungswahl::Buergermeister,
    Forschungswahl::Hand,
];

impl Forschungswahl {
    pub fn key(self) -> &'static str {
        match self {
            Forschungswahl::Einwohner => "einwohner",
            Forschungswahl::Buergermeister => "buergermeister",
            Forschungswahl::Hand => "hand",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Forschungswahl::Einwohner => "Abstimmung der Einwohner",
            Forschungswahl::Buergermeister => "Bürgermeister",
            Forschungswahl::Hand => "von Hand",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "einwohner" => Some(Forschungswahl::Einwohner),
            "buergermeister" | "bürgermeister" => Some(Forschungswahl::Buergermeister),
            "hand" => Some(Forschungswahl::Hand),
            _ => None,
        }
    }

    /// `hand` gibt es nur im Normalbetrieb, nicht im Schnelldurchlauf (Rückfrage R5).
    pub fn pruefen(self, schnelldurchlauf: bool) -> Result<(), String> {
        if schnelldurchlauf && self == Forschungswahl::Hand {
            Err("Im Schnelldurchlauf wählen die Einwohner oder der Bürgermeister die Forschung, nicht die Hand".into())
        } else {
            Ok(())
        }
    }
}

/// Not der Stadt: zieht alle Stimmen in einen Zweig.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Not {
    Hunger,
    Pandemie,
    Stromausfall,
    Verschmutzung,
    Taten,
    Stau,
}

impl Not {
    pub fn zweig(self) -> Zweig {
        match self {
            Not::Hunger | Not::Stromausfall => Zweig::Versorgung,
            Not::Pandemie => Zweig::Medizin,
            Not::Verschmutzung => Zweig::Umwelt,
            Not::Taten => Zweig::Sicherheit,
            Not::Stau => Zweig::Verkehr,
        }
    }

    /// Begründung im Ereignislog
    pub fn text(self) -> &'static str {
        match self {
            Not::Hunger => "das Essen wird knapp",
            Not::Pandemie => "viele sind krank",
            Not::Stromausfall => "der Strom reicht nicht",
            Not::Verschmutzung => "die Luft ist schlecht",
            Not::Taten => "die Kriminalität ist hoch",
            Not::Stau => "die Straßen sind verstopft",
        }
    }

    fn art(self) -> Option<Art> {
        match self {
            Not::Hunger => Some(Art::Hungersnot),
            Not::Pandemie => Some(Art::Pandemie),
            Not::Stromausfall => Some(Art::Stromausfall),
            Not::Verschmutzung => Some(Art::Verschmutzung),
            Not::Taten | Not::Stau => None,
        }
    }
}

const NOETE: [Not; 6] = [
    Not::Hunger,
    Not::Pandemie,
    Not::Stromausfall,
    Not::Verschmutzung,
    Not::Taten,
    Not::Stau,
];

/// Zweig des Interesses (Index in `INTERESSEN`).
pub fn zweig_des_interesses(i: u8) -> Option<Zweig> {
    match INTERESSEN.get(usize::from(i)).copied() {
        Some("Technik") => Some(Zweig::Technik),
        Some("Handwerk") => Some(Zweig::Versorgung),
        Some("Musik") => Some(Zweig::Kunst),
        Some("Bildung") => Some(Zweig::Soziales),
        Some("Sport") => Some(Zweig::Medizin),
        _ => None,
    }
}

/// Zweig der Arbeitsstelle: Fabrik und Forschung → Technik, Gesundheit → Medizin,
/// Bildung und Verwaltung → Soziales, Bauernhof, Lager und Stadtwerke → Versorgung,
/// Kultur → Kunst. Annahmen für Stellen ohne Vorgabe: Polizei, Gericht und Feuerwehr
/// → Sicherheit, Sport → Medizin, Umwelt → Umwelt.
pub fn zweig_der_stelle(b: &Building) -> Option<Zweig> {
    if b.kind == BuildingKind::Industrie {
        return Some(Zweig::Technik);
    }
    match b.key.as_str() {
        "polizei" | "gericht" | "gefaengnis" | "feuerwache" => return Some(Zweig::Sicherheit),
        "bahnhof" | "busdepot" => return Some(Zweig::Verkehr),
        _ => {}
    }
    match b.branche.as_deref()? {
        "Forschung" => Some(Zweig::Technik),
        "Gesundheit" | "Sport" => Some(Zweig::Medizin),
        "Bildung" | "Verwaltung" => Some(Zweig::Soziales),
        "Landwirtschaft" | "Lager" | "Wasser" | "Energie" => Some(Zweig::Versorgung),
        "Kultur" => Some(Zweig::Kunst),
        "Justiz" | "Feuerwehr" => Some(Zweig::Sicherheit),
        "Umwelt" => Some(Zweig::Umwelt),
        "Verkehr" => Some(Zweig::Verkehr),
        _ => None,
    }
}

/// Bevorzugte Zweige einer politischen Richtung.
pub fn zweige_der_richtung(r: Richtung) -> &'static [Zweig] {
    match r {
        Richtung::Ordnung => &[Zweig::Sicherheit],
        Richtung::Wohlstand => &[Zweig::Technik, Zweig::Verkehr],
        Richtung::Umwelt => &[Zweig::Umwelt],
        Richtung::Gemeinschaft => &[Zweig::Soziales, Zweig::Medizin],
    }
}

/// Wirkt die Stufe sofort (Gebäude oder eine Wirkung, die schon angeschlossen ist)?
pub fn wirkt_sofort(st: &Stage) -> bool {
    st.gebaeude.is_some() || st.wirkung.iter().any(|(z, _)| z.wartet_auf().is_none())
}

/// Ergebnis einer Abstimmung der Einwohner.
#[derive(Debug, Clone, PartialEq)]
pub struct Abstimmung {
    /// Stimmgewicht je Zweig (Reihenfolge wie `ZWEIGE`)
    pub gewicht: [f64; 8],
    /// gezählte Stimmen (Personen)
    pub stimmen: usize,
}

impl Abstimmung {
    /// Zweige nach Stimmgewicht, stärkster zuerst (bei Gleichstand Reihenfolge im Baum).
    pub fn rangfolge(&self) -> Vec<Zweig> {
        let mut z: Vec<(usize, f64)> = self.gewicht.iter().copied().enumerate().collect();
        z.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        z.into_iter()
            .filter(|(_, g)| *g > 0.0)
            .map(|(i, _)| ZWEIGE[i])
            .collect()
    }

    /// Anteil eines Zweigs in Prozent
    pub fn prozent(&self, z: Zweig) -> f64 {
        let sum: f64 = self.gewicht.iter().sum();
        let i = ZWEIGE.iter().position(|x| *x == z).unwrap_or(0);
        if sum > 0.0 {
            self.gewicht[i] / sum * 100.0
        } else {
            0.0
        }
    }
}

fn zweig_index(z: Zweig) -> usize {
    ZWEIGE.iter().position(|x| *x == z).unwrap_or(0)
}

impl Simulation {
    /// Beim Gründen eingestellte Art der Forschungswahl.
    pub fn forschungswahl(&self) -> Forschungswahl {
        self.research.wahl.unwrap_or(self.cfg.forschungswahl)
    }

    /// Wer jetzt wirklich wählt: in der Anarchie immer die Einwohner (B11), ohne
    /// Bürgermeister (kein Stadtrat, unter 20 Einwohnern) ebenfalls.
    pub fn wer_waehlt(&self) -> Forschungswahl {
        match self.forschungswahl() {
            _ if self.is_anarchy() => Forschungswahl::Einwohner,
            Forschungswahl::Hand => Forschungswahl::Hand,
            Forschungswahl::Buergermeister if self.mayor().is_some() => {
                Forschungswahl::Buergermeister
            }
            _ => Forschungswahl::Einwohner,
        }
    }

    pub fn mayor(&self) -> Option<&Mitglied> {
        self.politics
            .rat
            .iter()
            .find(|m| m.buergermeister && self.residents.contains_key(&m.id))
    }

    fn stood_in_jam(&self, r: &Resident) -> bool {
        r.stau != 0.0 && self.sim_ms - r.stau < self.cycle_ms
    }

    /// Echte Not der Stadt: laufende Warnung oder Katastrophe, viele Taten, Stau.
    pub fn city_needs(&self) -> Vec<Not> {
        let mut out: Vec<Not> = NOETE
            .iter()
            .copied()
            .filter(|n| {
                n.art()
                    .is_some_and(|a| self.disasters.stufe(a) != Stufe::Normal)
            })
            .collect();
        let taten = self
            .politics
            .lage
            .get(&Groesse::Kriminalitaet)
            .copied()
            .unwrap_or_else(|| self.measure_politics()[&Groesse::Kriminalitaet]);
        if taten > TATEN_VIELE {
            out.push(Not::Taten);
        }
        let (mut adults, mut jam) = (0usize, 0usize);
        for r in self.residents.values() {
            if self.phase(r) >= Phase::Ausbildung {
                adults += 1;
                if self.stood_in_jam(r) {
                    jam += 1;
                }
            }
        }
        if adults > 0 && jam as f64 / adults as f64 >= STAU_ANTEIL {
            out.push(Not::Stau);
        }
        out
    }

    /// Not, die das Ratsmitglied kennt: ausgerufene Warnungen und Katastrophen sowie
    /// das eigene Wissen (mit Fehler) über Vorrat, Kranke, Strom, Luft und Taten;
    /// Stau nur, wenn es selbst darin stand.
    fn known_needs(&self, m: &Mitglied) -> Vec<Not> {
        let lage = &self.politics.lage;
        let glaubt = |g: Groesse| m.glaubt(g, lage);
        NOETE
            .iter()
            .copied()
            .filter(|n| {
                let offiziell = n
                    .art()
                    .is_some_and(|a| self.disasters.stufe(a) != Stufe::Normal);
                offiziell
                    || match n {
                        Not::Hunger => {
                            lage.contains_key(&Groesse::Vorrat) && glaubt(Groesse::Vorrat) < 1.0
                        }
                        Not::Pandemie => glaubt(Groesse::Kranke) >= 0.05,
                        Not::Stromausfall => glaubt(Groesse::Strom) >= 0.9,
                        Not::Verschmutzung => {
                            lage.contains_key(&Groesse::Luft) && glaubt(Groesse::Luft) < 40.0
                        }
                        Not::Taten => glaubt(Groesse::Kriminalitaet) > TATEN_VIELE,
                        Not::Stau => self
                            .residents
                            .get(&m.id)
                            .is_some_and(|r| self.stood_in_jam(r)),
                    }
            })
            .collect()
    }

    /// Stimmgewicht nach Bildungsweg: Studium ×2, Ausbildung ×1, noch in Ausbildung
    /// oder Studium (ohne Abschluss) ×0,5.
    pub fn vote_weight(&self, r: &Resident) -> f64 {
        match self.phase(r) {
            Phase::Ausbildung | Phase::Studium => GEWICHT_OHNE_ABSCHLUSS,
            _ if r.studium => GEWICHT_STUDIUM,
            _ => GEWICHT_AUSBILDUNG,
        }
    }

    /// Zweig, für den eine Person stimmt: der stärkste aus Beruf, Interessen und Not.
    pub fn resident_vote(&self, r: &Resident, noete: &[Not]) -> Option<Zweig> {
        let mut punkte = [0.0f64; 8];
        if let Some(z) = r
            .job
            .and_then(|j| self.buildings.get(&j))
            .and_then(zweig_der_stelle)
        {
            punkte[zweig_index(z)] += STIMME_BERUF;
        }
        for i in self.traits(r).interessen {
            if let Some(z) = zweig_des_interesses(i) {
                punkte[zweig_index(z)] += STIMME_INTERESSE;
            }
        }
        for n in noete {
            // eine Not geht bei Gleichstand vor
            punkte[zweig_index(n.zweig())] += STIMME_NOT + 0.01;
        }
        punkte
            .iter()
            .enumerate()
            .filter(|(_, p)| **p > 0.0)
            .max_by(|a, b| a.1.total_cmp(b.1).then(b.0.cmp(&a.0)))
            .map(|(i, _)| ZWEIGE[i])
    }

    /// Abstimmung über den nächsten Zweig (Stichprobe von höchstens 600 Erwachsenen).
    pub fn research_vote(&self) -> Abstimmung {
        let noete = self.city_needs();
        let adults: Vec<&Resident> = self
            .residents
            .values()
            .filter(|r| self.phase(r) >= Phase::Ausbildung)
            .collect();
        let schritt = (adults.len() / BUERGER_STICHPROBE).max(1);
        let mut gewicht = [0.0; 8];
        let mut stimmen = 0;
        for r in adults.iter().step_by(schritt) {
            if let Some(z) = self.resident_vote(r, &noete) {
                gewicht[zweig_index(z)] += self.vote_weight(r);
                stimmen += 1;
            }
        }
        Abstimmung { gewicht, stimmen }
    }

    fn available_in(&self, zweige: &[Zweig]) -> Vec<&'static Stage> {
        let done = self.research.done();
        tech::available(&done)
            .into_iter()
            .filter(|s| zweige.contains(&s.zweig))
            .collect()
    }

    fn cheapest_of<'a>(&self, stufen: impl Iterator<Item = &'a Stage>) -> Option<&'a Stage> {
        stufen.min_by(|a, b| self.research_cost(a).total_cmp(&self.research_cost(b)))
    }

    /// Wahl der Einwohner: Stufe und Begründung.
    pub fn residents_pick(&self) -> Option<(String, String)> {
        let a = self.research_vote();
        let mut rang = a.rangfolge();
        // Zweige ohne Stimmen kommen danach, damit immer etwas gewählt wird
        rang.extend(
            ZWEIGE
                .iter()
                .filter(|z| !rang.contains(z))
                .copied()
                .collect::<Vec<_>>(),
        );
        for z in rang {
            if let Some(st) = self.cheapest_of(self.available_in(&[z]).into_iter()) {
                let noete = self.city_needs();
                let anlass = noete
                    .iter()
                    .find(|n| n.zweig() == z)
                    .map(|n| format!(", denn {}", n.text()))
                    .unwrap_or_default();
                let text = format!(
                    "Die Einwohner stimmen ab ({} Stimmen): {} % für {}{}. Gewählt: {}",
                    a.stimmen,
                    a.prozent(z).round(),
                    z.name(),
                    anlass,
                    tech::label(st.id)
                );
                return Some((st.id.to_string(), text));
            }
        }
        None
    }

    /// Wahl der Bürgermeisterin oder des Bürgermeisters: Stufe und Begründung.
    pub fn mayor_pick(&self) -> Option<(String, String)> {
        let m = self.mayor()?;
        let r = self.residents.get(&m.id)?;
        let (titel, ihr) = if r.w {
            ("Bürgermeisterin", "ihr")
        } else {
            ("Bürgermeister", "ihm")
        };
        let name = format!("{titel} {} {}", r.vn, r.nn);
        let studiert = r.studium && self.phase(r) >= Phase::Beruf;
        let pick = |stufen: Vec<&'static Stage>| -> Option<&'static Stage> {
            if studiert {
                stufen.into_iter().min_by(|a, b| {
                    tech::oeffnet(b.id)
                        .cmp(&tech::oeffnet(a.id))
                        .then(self.research_cost(a).total_cmp(&self.research_cost(b)))
                })
            } else {
                let sofort: Vec<&Stage> =
                    stufen.iter().copied().filter(|s| wirkt_sofort(s)).collect();
                if sofort.is_empty() {
                    self.cheapest_of(stufen.into_iter())
                } else {
                    self.cheapest_of(sofort.into_iter())
                }
            }
        };
        let plan = |st: &Stage| {
            if studiert {
                format!(
                    "; mit Studium plant {} langfristig (öffnet {} weitere Stufen)",
                    if r.w { "sie" } else { "er" },
                    tech::oeffnet(st.id)
                )
            } else {
                "; mit Ausbildung zählt die sofortige Wirkung".to_string()
            }
        };
        // eine bekannte Not geht vor
        for n in self.known_needs(m) {
            if let Some(st) = pick(self.available_in(&[n.zweig()])) {
                let text = format!(
                    "{name} wählt {}: {}{}",
                    tech::label(st.id),
                    n.text(),
                    plan(st)
                );
                return Some((st.id.to_string(), text));
            }
        }
        let richtung = m.werte.richtung();
        if let Some(st) = pick(self.available_in(zweige_der_richtung(richtung))) {
            let text = format!(
                "{name} wählt {}: {} ist {ihr} wichtig{}",
                tech::label(st.id),
                richtung.name(),
                plan(st)
            );
            return Some((st.id.to_string(), text));
        }
        let st = pick(self.available_in(&ZWEIGE))?;
        let text = format!(
            "{name} wählt {}: in {} ist gerade nichts frei oder noch gesperrt{}",
            tech::label(st.id),
            zweige_der_richtung(richtung)
                .iter()
                .map(|z| z.name())
                .collect::<Vec<_>>()
                .join(" und "),
            plan(st)
        );
        Some((st.id.to_string(), text))
    }

    /// Die Stadt wählt selbst (Einwohner oder Bürgermeister). Liefert `true`, wenn
    /// eine Stufe gewählt wurde.
    pub(crate) fn choose_research_itself(&mut self) -> bool {
        let pick = match self.wer_waehlt() {
            Forschungswahl::Hand => return false,
            Forschungswahl::Buergermeister => self.mayor_pick().or_else(|| self.residents_pick()),
            Forschungswahl::Einwohner => self.residents_pick(),
        };
        let Some((id, text)) = pick else {
            return false;
        };
        self.research.begruendung = Some(text.clone());
        self.select_with_reason(&id, text).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::politics::Werte;
    use crate::sim::testutil::{cfg, quiet_sim, sim};

    /// Stadt mit `n` Erwachsenen, alle mit Ausbildung und ohne Interessen.
    fn plain(n: usize, wahl: Forschungswahl) -> Simulation {
        let mut c = cfg(11);
        c.forschungswahl = wahl;
        let mut s = quiet_sim(c);
        s.create_with(|s| {
            for _ in 0..n {
                s.spawn_resident(0.0);
            }
        });
        for r in s.residents.values_mut() {
            r.studium = false;
            if let Some(e) = r.eig.as_mut() {
                e.interessen = [KEIN_INTERESSE, KEIN_INTERESSE];
            }
        }
        s
    }

    fn employ_all_at(s: &mut Simulation, key: &str) -> u32 {
        let bid = s
            .buildings
            .values()
            .find(|b| b.key == key)
            .map(|b| b.id)
            .expect("Gebäude");
        s.buildings.get_mut(&bid).unwrap().jobs = 10_000;
        for rid in s.residents.keys().copied().collect::<Vec<_>>() {
            let old = s.residents[&rid].job;
            if let Some(o) = old.and_then(|o| s.buildings.get_mut(&o)) {
                o.arbeiter.retain(|w| *w != rid);
            }
            s.residents.get_mut(&rid).unwrap().job = None;
            s.take_job(rid, bid);
        }
        bid
    }

    fn make_mayor(s: &mut Simulation, richtung: Richtung, studium: bool) -> u32 {
        let rid = *s.residents.keys().next().unwrap();
        s.residents.get_mut(&rid).unwrap().studium = studium;
        let werte = match richtung {
            Richtung::Umwelt => Werte::from_arr([0.1, 0.1, 0.95, 0.1, 0.1], 50),
            Richtung::Ordnung => Werte::from_arr([0.95, 0.95, 0.1, 0.1, 0.1], 50),
            Richtung::Gemeinschaft => Werte::from_arr([0.1, 0.1, 0.1, 0.95, 0.1], 50),
            Richtung::Wohlstand => Werte::from_arr([0.1, 0.1, 0.1, 0.1, 0.95], 50),
        };
        assert_eq!(werte.richtung(), richtung);
        for m in &mut s.politics.rat {
            m.buergermeister = false;
        }
        s.politics.rat.retain(|m| m.id != rid);
        s.politics.rat.push(Mitglied {
            id: rid,
            werte,
            richtung,
            buergermeister: true,
            seit: 0.0,
            beliebtheit: 50.0,
            stimmen: 0,
            wissen: Default::default(),
            gedanke: String::new(),
            ruecktritt: false,
        });
        rid
    }

    mod forschungswahl {
        use super::*;

        #[test]
        fn parse_reads_all_three_keys() {
            for w in FORSCHUNGSWAHLEN {
                assert_eq!(Forschungswahl::parse(w.key()), Some(w));
            }
            assert_eq!(
                Forschungswahl::parse("Bürgermeister"),
                Some(Forschungswahl::Buergermeister)
            );
            assert_eq!(Forschungswahl::parse("los"), None);
        }

        #[test]
        fn hand_is_refused_in_fast_mode() {
            assert!(Forschungswahl::Hand.pruefen(true).is_err());
            assert!(Forschungswahl::Hand.pruefen(false).is_ok());
            assert!(Forschungswahl::Einwohner.pruefen(true).is_ok());
            assert!(Forschungswahl::Buergermeister.pruefen(true).is_ok());
        }

        #[test]
        fn default_is_the_mayor() {
            assert_eq!(Forschungswahl::default(), Forschungswahl::Buergermeister);
        }
    }

    mod wer_waehlt {
        use super::*;

        #[test]
        fn residents_choose_without_a_council() {
            let mut s = plain(8, Forschungswahl::Buergermeister);
            s.politics.rat.clear();
            assert_eq!(s.wer_waehlt(), Forschungswahl::Einwohner);
            make_mayor(&mut s, Richtung::Umwelt, false);
            assert_eq!(s.wer_waehlt(), Forschungswahl::Buergermeister);
        }

        #[test]
        fn anarchy_always_lets_the_residents_choose() {
            let mut s = plain(8, Forschungswahl::Hand);
            s.economy.system = crate::sim::economy::System::Anarchie;
            assert_eq!(s.wer_waehlt(), Forschungswahl::Einwohner);
            s.research.wahl = Some(Forschungswahl::Buergermeister);
            make_mayor(&mut s, Richtung::Umwelt, false);
            assert_eq!(s.wer_waehlt(), Forschungswahl::Einwohner);
        }

        #[test]
        fn hand_stays_hand() {
            let mut s = plain(8, Forschungswahl::Hand);
            make_mayor(&mut s, Richtung::Umwelt, false);
            assert_eq!(s.wer_waehlt(), Forschungswahl::Hand);
        }
    }

    mod resident_vote {
        use super::*;

        #[test]
        fn job_counts_double_against_one_interest() {
            let mut s = plain(3, Forschungswahl::Einwohner);
            employ_all_at(&mut s, "bauernhof");
            let rid = *s.residents.keys().next().unwrap();
            s.residents
                .get_mut(&rid)
                .unwrap()
                .eig
                .as_mut()
                .unwrap()
                .interessen = [2, KEIN_INTERESSE];
            let r = s.residents[&rid].clone();
            assert_eq!(s.resident_vote(&r, &[]), Some(Zweig::Versorgung));
        }

        #[test]
        fn need_beats_job_and_interest() {
            let mut s = plain(3, Forschungswahl::Einwohner);
            employ_all_at(&mut s, "bauernhof");
            let rid = *s.residents.keys().next().unwrap();
            s.residents
                .get_mut(&rid)
                .unwrap()
                .eig
                .as_mut()
                .unwrap()
                .interessen = [1, KEIN_INTERESSE];
            let r = s.residents[&rid].clone();
            // Beruf Versorgung (2) + Handwerk → Versorgung (1) = 3 gegen Not Pandemie (3): Not gewinnt
            assert_eq!(s.resident_vote(&r, &[Not::Pandemie]), Some(Zweig::Medizin));
        }

        #[test]
        fn nobody_without_job_interest_or_need_votes() {
            let s = plain(3, Forschungswahl::Einwohner);
            let mut r = s.residents.values().next().unwrap().clone();
            r.job = None;
            assert_eq!(s.resident_vote(&r, &[]), None);
        }
    }

    mod vote_weight {
        use super::*;

        #[test]
        fn study_counts_double_and_training_once() {
            let mut s = plain(2, Forschungswahl::Einwohner);
            let ids: Vec<u32> = s.residents.keys().copied().collect();
            s.residents.get_mut(&ids[0]).unwrap().studium = true;
            assert_eq!(s.vote_weight(&s.residents[&ids[0]]), GEWICHT_STUDIUM);
            assert_eq!(s.vote_weight(&s.residents[&ids[1]]), GEWICHT_AUSBILDUNG);
        }

        #[test]
        fn still_learning_counts_half() {
            let s = plain(2, Forschungswahl::Einwohner);
            let mut r = s.residents.values().next().unwrap().clone();
            // kurz vor dem Berufsstart: noch in Ausbildung
            r.studium = false;
            let start = s.career_start_days(&r);
            s.set_age(&mut r, start - 0.1);
            assert_eq!(s.phase(&r), Phase::Ausbildung);
            assert_eq!(s.vote_weight(&r), GEWICHT_OHNE_ABSCHLUSS);
        }
    }

    mod residents_pick {
        use super::*;

        #[test]
        fn a_city_of_farmers_votes_for_supply() {
            let mut s = plain(12, Forschungswahl::Einwohner);
            employ_all_at(&mut s, "bauernhof");
            let (id, text) = s.residents_pick().unwrap();
            assert_eq!(tech::get(&id).unwrap().zweig, Zweig::Versorgung);
            assert!(text.contains("100 % für Versorgung"), "{text}");
        }

        #[test]
        fn a_famine_turns_the_vote_to_supply() {
            let mut s = plain(12, Forschungswahl::Einwohner);
            employ_all_at(&mut s, ZENTRUM_KEY);
            let (id, _) = s.residents_pick().unwrap();
            assert_eq!(tech::get(&id).unwrap().zweig, Zweig::Technik);
            s.disasters.lagen.entry(Art::Hungersnot).or_default().stufe = Stufe::Vorwarnung;
            let (id, text) = s.residents_pick().unwrap();
            assert_eq!(tech::get(&id).unwrap().zweig, Zweig::Versorgung);
            assert!(text.contains("das Essen wird knapp"), "{text}");
        }

        #[test]
        fn takes_the_cheapest_free_stage_of_the_winning_branch() {
            let mut s = plain(12, Forschungswahl::Einwohner);
            employ_all_at(&mut s, "bauernhof");
            let (id, _) = s.residents_pick().unwrap();
            let best = s
                .available_in(&[Zweig::Versorgung])
                .into_iter()
                .map(|st| s.research_cost(st))
                .fold(f64::MAX, f64::min);
            assert_eq!(s.research_cost(tech::get(&id).unwrap()), best);
        }
    }

    const ZENTRUM_KEY: &str = super::super::research::ZENTRUM;

    mod mayor_pick {
        use super::*;

        #[test]
        fn studied_environmental_mayor_opens_the_most_stages() {
            let mut s = plain(12, Forschungswahl::Buergermeister);
            // Umwelt 1 braucht Medizin 1
            crate::sim::testutil::learn(&mut s, &["M1"]);
            make_mayor(&mut s, Richtung::Umwelt, true);
            let (id, text) = s.mayor_pick().unwrap();
            let st = tech::get(&id).unwrap();
            assert_eq!(st.zweig, Zweig::Umwelt);
            let most = s
                .available_in(&[Zweig::Umwelt])
                .into_iter()
                .map(|x| tech::oeffnet(x.id))
                .max()
                .unwrap();
            assert_eq!(tech::oeffnet(&id), most);
            assert!(
                text.contains("Umwelt ist") && text.contains("langfristig"),
                "{text}"
            );
        }

        #[test]
        fn trained_mayor_takes_the_cheapest_stage_with_immediate_effect() {
            let mut s = plain(12, Forschungswahl::Buergermeister);
            make_mayor(&mut s, Richtung::Ordnung, false);
            let (id, text) = s.mayor_pick().unwrap();
            let st = tech::get(&id).unwrap();
            assert_eq!(st.zweig, Zweig::Sicherheit);
            assert!(wirkt_sofort(st));
            assert!(text.contains("sofortige Wirkung"), "{text}");
        }

        #[test]
        fn falls_back_to_any_branch_when_its_own_is_locked() {
            let mut s = plain(12, Forschungswahl::Buergermeister);
            make_mayor(&mut s, Richtung::Umwelt, true);
            let (id, text) = s.mayor_pick().unwrap();
            assert_ne!(tech::get(&id).unwrap().zweig, Zweig::Umwelt);
            assert!(text.contains("in Umwelt ist gerade nichts frei"), "{text}");
        }

        #[test]
        fn a_known_need_comes_first() {
            let mut s = plain(12, Forschungswahl::Buergermeister);
            make_mayor(&mut s, Richtung::Wohlstand, false);
            s.disasters.lagen.entry(Art::Pandemie).or_default().stufe = Stufe::Ausbruch;
            let (id, text) = s.mayor_pick().unwrap();
            assert_eq!(tech::get(&id).unwrap().zweig, Zweig::Medizin);
            assert!(text.contains("viele sind krank"), "{text}");
        }
    }

    mod choose_research_itself {
        use super::*;

        #[test]
        fn chooses_on_the_first_day_and_logs_the_reason() {
            let mut s = plain(12, Forschungswahl::Einwohner);
            employ_all_at(&mut s, "bauernhof");
            s.research_day();
            let aktiv = s.research.aktiv.clone().unwrap();
            assert_eq!(tech::get(&aktiv).unwrap().zweig, Zweig::Versorgung);
            assert!(s
                .news
                .iter()
                .any(|n| n.kat == Kat::Forschung && n.text.contains("Die Einwohner stimmen ab")));
            assert!(s.research.begruendung.is_some());
        }

        #[test]
        fn chooses_again_right_after_a_finished_stage() {
            let mut s = plain(12, Forschungswahl::Einwohner);
            employ_all_at(&mut s, "bauernhof");
            s.research_day();
            let erst = s.research.aktiv.clone().unwrap();
            s.research.vorrat = 0.0;
            s.research.punkte = s.research_cost(tech::get(&erst).unwrap());
            s.buildings.values_mut().for_each(|b| {
                if b.key == ZENTRUM_KEY {
                    b.arbeiter.clear();
                }
            });
            s.research_day();
            assert!(s.research.has(&erst));
            assert!(s.research.aktiv.is_some());
            assert_ne!(s.research.aktiv.as_deref(), Some(erst.as_str()));
        }

        #[test]
        fn hand_waits_as_before() {
            let mut s = plain(12, Forschungswahl::Hand);
            s.research_day();
            assert!(s.research.aktiv.is_none());
            assert!(!s.choose_research_itself());
        }

        #[test]
        fn manual_choice_is_refused_when_the_city_decides() {
            let mut s = sim(3);
            s.research.wahl = Some(Forschungswahl::Einwohner);
            let id = s.cheapest_research().unwrap();
            assert!(s.select_by_hand(&id).is_err());
            s.research.wahl = Some(Forschungswahl::Hand);
            assert!(s.select_by_hand(&id).is_ok());
        }
    }
}
