//! Politik (Baustein B7): Stadtrat, Wahlen, Wissen mit Fehlern, Anträge und Steuern.
//!
//! Ein Stadtrat (7 Sitze, bis 100 Einwohner 3) entscheidet über Steuern, Gesetze und
//! Gegenmaßnahmen. Ratsmitglieder kennen die Stadt nur aus ihren Quellen: Kennzahlen
//! vom Vortag mit einem Fehler von ±5 % bis ±30 % (Qualifikation und Besetzung des
//! Rathauses), Berater, Beschwerden, Freunde, ab Rundfunk Medien und ab Social Media
//! soziale Medien. Ihre Überzeugungen (Sparsamkeit, Sicherheit, Umwelt, Gemeinschaft,
//! Wachstum) gewichten dieses Bild. Jede Stimme hat einen Begründungssatz mit der
//! Information dahinter, daneben steht der echte Wert.
//!
//! Annahmen: Rat erst ab 20 Einwohnern; höchstens ein Antrag pro Tag; derselbe Antrag
//! frühestens nach 5 Tagen wieder; jeder Antrag hat 0,2 Punkte Widerstand gegen
//! Veränderung; Bilanz und Lernen nach 5 Tagen; Kredit bis 10 Tagesausgaben, danach
//! Kürzungen (Forschung, Kultur, Krankenhaus, je 5 % weniger Ausgaben).

use super::crime::{Delikt, Thema};
use super::disaster::{dez, Art, Stufe};
use super::economy::{streu, System};
use super::life::RATHAUS;
use super::model::*;
use super::social::FREUND_AB;
use super::tech::Ziel;
use super::Simulation;
use crate::config::DAY;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Sitze im Stadtrat
pub const SITZE: usize = 7;
/// Sitze in kleinen Städten (bis `KLEIN_BIS` Einwohner)
pub const SITZE_KLEIN: usize = 3;
pub const KLEIN_BIS: usize = 100;
/// Ab so vielen Einwohnern gibt es einen Stadtrat (Annahme)
pub const RAT_AB: usize = 20;
/// Wahlen alle 20 Tage (eine Jahreszeit)
pub const WAHL_TAGE: i64 = 20;
pub const STEUER_SCHRITT: f64 = 0.05;
pub const STEUER_MAX: f64 = 0.60;
/// Unternehmensteuer zum Start (Kapitalismus)
pub const UNTERNEHMEN_START: f64 = 0.15;
/// Unter dieser Beliebtheit wird ein Ratsmitglied abgewählt (P12)
pub const ABWAHL_UNTER: f64 = 20.0;
/// Bilanz eines Beschlusses nach so vielen Tagen
pub const LERNEN_TAGE: i64 = 5;
/// Kredit bis zu so vielen Tagesausgaben, danach Kürzungen (P3)
pub const KREDIT_TAGE: f64 = 10.0;
/// Derselbe Antrag frühestens nach so vielen Tagen wieder
pub const SPERRE_TAGE: i64 = 5;
/// Gegenmaßnahme nach Ablehnung frühestens nach so vielen Tagen wieder
pub const SPERRE_WARNUNG: i64 = 2;
/// Gespeicherte Anträge
pub const ANTRAEGE_MAX: usize = 60;
/// Ab diesem Nutzen stellt ein Ratsmitglied einen Antrag
pub const ANTRAG_AB: f64 = 0.5;
/// Widerstand gegen Veränderung
pub const STATUS_QUO: f64 = 0.2;
pub const STRAFMASS_MAX: u8 = 3;
pub const POLIZEI_EXTRA_MAX: u32 = 3;
pub const FEST_TAGE: f64 = 2.0;
pub const FEST_GLUECK: f64 = 4.0;
pub const FEST_KOSTEN_JE_EW: f64 = 2.0;
/// Nach einer Steuererhöhung sinkt das Glück so viele Tage (je nach Gier)
pub const STEUER_FRUST_TAGE: f64 = 3.0;
/// Bürgerentscheid: höchstens so viele Stimmen werden ausgezählt
pub const BUERGER_STICHPROBE: usize = 600;

// ======================================================================= Überzeugungen
/// Überzeugungen 0–100 und Sturheit (Rückfrage 16).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Werte {
    pub sparsamkeit: u8,
    pub sicherheit: u8,
    pub umwelt: u8,
    pub gemeinschaft: u8,
    pub wachstum: u8,
    pub sturheit: u8,
}

pub const WERTE_NAMEN: [&str; 5] = [
    "Sparsamkeit",
    "Sicherheit",
    "Umwelt",
    "Gemeinschaft",
    "Wachstum",
];

fn u8_of(v: f64) -> u8 {
    v.round().clamp(0.0, 100.0) as u8
}

impl Werte {
    /// Die fünf Werte als 0–1
    pub fn arr(&self) -> [f64; 5] {
        [
            self.sparsamkeit,
            self.sicherheit,
            self.umwelt,
            self.gemeinschaft,
            self.wachstum,
        ]
        .map(|v| f64::from(v) / 100.0)
    }

    pub fn from_arr(a: [f64; 5], sturheit: u8) -> Self {
        Werte {
            sparsamkeit: u8_of(a[0] * 100.0),
            sicherheit: u8_of(a[1] * 100.0),
            umwelt: u8_of(a[2] * 100.0),
            gemeinschaft: u8_of(a[3] * 100.0),
            wachstum: u8_of(a[4] * 100.0),
            sturheit,
        }
    }

    /// Abstand 0–100 (Wurzel der mittleren quadratischen Abweichung)
    pub fn distance(&self, o: &Werte) -> f64 {
        let (a, b) = (self.arr(), o.arr());
        (a.iter().zip(b).map(|(x, y)| (x - y).powi(2)).sum::<f64>() / 5.0).sqrt() * 100.0
    }

    /// Richtung, die am besten passt (Rückfrage 13)
    pub fn richtung(&self) -> Richtung {
        let a = self.arr();
        let scores = [(a[0] + a[1]) / 2.0, a[4], a[2], a[3]];
        let mut best = 0;
        for i in 1..4 {
            if scores[i] > scores[best] {
                best = i;
            }
        }
        RICHTUNGEN[best]
    }

    /// Ändert einen Wert um `delta` Punkte.
    pub fn shift(&mut self, i: usize, delta: f64) {
        let mut a = self.arr();
        a[i] = (a[i] + delta / 100.0).clamp(0.0, 1.0);
        *self = Werte::from_arr(a, self.sturheit);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Richtung {
    Ordnung,
    Wohlstand,
    Umwelt,
    Gemeinschaft,
}

pub const RICHTUNGEN: [Richtung; 4] = [
    Richtung::Ordnung,
    Richtung::Wohlstand,
    Richtung::Umwelt,
    Richtung::Gemeinschaft,
];

impl Richtung {
    pub fn name(self) -> &'static str {
        match self {
            Richtung::Ordnung => "Ordnung",
            Richtung::Wohlstand => "Wohlstand",
            Richtung::Umwelt => "Umwelt",
            Richtung::Gemeinschaft => "Gemeinschaft",
        }
    }
}

// ======================================================================= Wissen
/// Was die Ratsmitglieder über die Stadt wissen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Groesse {
    Kasse,
    Saldo,
    Kriminalitaet,
    Glueck,
    Arbeitslosigkeit,
    Luft,
    Vorrat,
    Strom,
    Kranke,
}

pub const GROESSEN: [Groesse; 9] = [
    Groesse::Kasse,
    Groesse::Saldo,
    Groesse::Kriminalitaet,
    Groesse::Glueck,
    Groesse::Arbeitslosigkeit,
    Groesse::Luft,
    Groesse::Vorrat,
    Groesse::Strom,
    Groesse::Kranke,
];

impl Groesse {
    pub fn name(self) -> &'static str {
        match self {
            Groesse::Kasse => "Kasse",
            Groesse::Saldo => "Saldo",
            Groesse::Kriminalitaet => "Kriminalität",
            Groesse::Glueck => "Zufriedenheit",
            Groesse::Arbeitslosigkeit => "Arbeitslosigkeit",
            Groesse::Luft => "Luftqualität",
            Groesse::Vorrat => "Nahrungsvorrat",
            Groesse::Strom => "Stromlast",
            Groesse::Kranke => "Kranke",
        }
    }

    /// +1: höher ist besser, −1: niedriger ist besser
    pub fn gut(self) -> f64 {
        match self {
            Groesse::Kasse | Groesse::Saldo | Groesse::Glueck | Groesse::Luft | Groesse::Vorrat => {
                1.0
            }
            _ => -1.0,
        }
    }

    /// Messwert lesbar
    pub fn text(self, v: f64) -> String {
        match self {
            Groesse::Kasse => format!("{}{} Taler", if v > 0.5 { "+" } else { "" }, tausender(v)),
            Groesse::Saldo => format!(
                "Saldo {}{} Taler am Tag",
                if v > 0.5 { "+" } else { "" },
                tausender(v)
            ),
            Groesse::Kriminalitaet => format!("{} Taten je 1.000 Einwohner in 5 Tagen", dez(v)),
            Groesse::Glueck => format!("Zufriedenheit {} von 100", v.round()),
            Groesse::Arbeitslosigkeit => format!("{} % arbeitslos", dez(v)),
            Groesse::Luft => format!("Luftqualität {} von 100", v.round()),
            Groesse::Vorrat => format!("Vorrat für {} Tage", dez(v)),
            Groesse::Strom => format!("{} % Stromlast", (v * 100.0).round()),
            Groesse::Kranke => format!("{} % krank im stärksten Viertel", dez(v * 100.0)),
        }
    }

    /// Was jemand aus dem Wert schließt (`ausgaben` = Tagesausgaben der Stadt)
    pub fn urteil(self, v: f64, ausgaben: f64) -> &'static str {
        match self {
            Groesse::Kasse if v < 0.0 => "die Kasse ist leer",
            Groesse::Kasse if v < 5.0 * ausgaben => "die Kasse ist knapp",
            Groesse::Kasse => "die Kasse ist voll",
            Groesse::Saldo if v < 0.0 => "die Stadt macht Verlust",
            Groesse::Saldo if v < 0.05 * ausgaben => "die Einnahmen decken knapp die Ausgaben",
            Groesse::Saldo => "die Stadt macht Überschuss",
            Groesse::Kriminalitaet if v > 15.0 => "die Kriminalität ist hoch",
            Groesse::Kriminalitaet if v > 6.0 => "es gibt einige Straftaten",
            Groesse::Kriminalitaet => "die Stadt ist sicher",
            Groesse::Glueck if v < 45.0 => "die Leute sind unzufrieden",
            Groesse::Glueck if v < 60.0 => "die Stimmung ist mittelmäßig",
            Groesse::Glueck => "die Leute sind zufrieden",
            Groesse::Arbeitslosigkeit if v > 12.0 => "viele sind arbeitslos",
            Groesse::Arbeitslosigkeit if v > 5.0 => "einige suchen Arbeit",
            Groesse::Arbeitslosigkeit => "fast alle haben Arbeit",
            Groesse::Luft if v < 40.0 => "die Luft ist schlecht",
            Groesse::Luft if v < 65.0 => "die Luft wird schlechter",
            Groesse::Luft => "die Luft ist gut",
            Groesse::Vorrat if v < 1.0 => "das Essen wird knapp",
            Groesse::Vorrat if v < 3.0 => "der Vorrat ist gering",
            Groesse::Vorrat => "der Vorrat reicht",
            Groesse::Strom if v >= 0.9 => "das Stromnetz ist überlastet",
            Groesse::Strom if v >= 0.8 => "das Stromnetz ist fast voll",
            Groesse::Strom => "es gibt genug Strom",
            Groesse::Kranke if v >= 0.05 => "viele sind krank",
            Groesse::Kranke if v >= 0.02 => "einige sind krank",
            Groesse::Kranke => "kaum jemand ist krank",
        }
    }

    /// Kleinste Größenordnung für den Fehler (damit kleine Werte nicht exakt bleiben)
    fn skala(self) -> f64 {
        match self {
            Groesse::Kasse | Groesse::Saldo => 1.0,
            Groesse::Kriminalitaet => 2.0,
            Groesse::Glueck | Groesse::Luft => 10.0,
            Groesse::Arbeitslosigkeit => 2.0,
            Groesse::Vorrat => 1.0,
            Groesse::Strom => 0.1,
            Groesse::Kranke => 0.01,
        }
    }

    /// Ab dieser Änderung zählt eine Bilanz als besser oder schlechter
    fn spuerbar(self, ausgaben: f64) -> f64 {
        match self {
            Groesse::Kasse => 0.5 * ausgaben.max(1.0),
            Groesse::Saldo => 0.1 * ausgaben.max(1.0),
            Groesse::Kriminalitaet | Groesse::Glueck => 1.0,
            Groesse::Arbeitslosigkeit => 0.5,
            Groesse::Luft => 2.0,
            Groesse::Vorrat => 0.3,
            Groesse::Strom => 0.02,
            Groesse::Kranke => 0.005,
        }
    }

    fn begrenzt(self, v: f64) -> f64 {
        match self {
            Groesse::Kasse | Groesse::Saldo => v,
            Groesse::Glueck | Groesse::Luft => v.clamp(0.0, 100.0),
            _ => v.max(0.0),
        }
    }
}

/// Handlungsdruck −1 (alles gut) bis 2 (sehr dringend), aus Sicht eines Werts.
pub fn druck(g: Groesse, v: f64, ausgaben: f64) -> f64 {
    let x = match g {
        Groesse::Kasse => (5.0 - v / ausgaben.max(1.0)) / 5.0,
        Groesse::Saldo => -5.0 * v / ausgaben.max(1.0),
        Groesse::Kriminalitaet => (v - 8.0) / 8.0,
        Groesse::Glueck => (60.0 - v) / 10.0,
        Groesse::Arbeitslosigkeit => (v - 8.0) / 8.0,
        Groesse::Luft => (60.0 - v) / 15.0,
        Groesse::Vorrat => 3.0 - v,
        Groesse::Strom => (v - 0.72) / 0.18,
        Groesse::Kranke => (v - 0.04) / 0.01,
    };
    x.clamp(-1.0, 2.0)
}

/// Ganze Zahl mit Tausenderpunkt und echtem Minus.
pub fn tausender(v: f64) -> String {
    let n = v.round() as i64;
    let s = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(c);
    }
    if n < 0 {
        format!("−{out}")
    } else {
        out
    }
}

/// Informationsquelle mit Glaubwürdigkeit (Rückfrage 15).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Quelle {
    Statistikamt,
    Berater,
    Beschwerden,
    Freunde,
    Medien,
    SozialeMedien,
}

impl Quelle {
    pub fn name(self) -> &'static str {
        match self {
            Quelle::Statistikamt => "Statistikamt",
            Quelle::Berater => "Berater",
            Quelle::Beschwerden => "Beschwerden",
            Quelle::Freunde => "Freunde",
            Quelle::Medien => "Medien",
            Quelle::SozialeMedien => "Soziale Medien",
        }
    }

    pub fn glaubwuerdigkeit(self) -> f64 {
        match self {
            Quelle::Statistikamt => 80.0,
            Quelle::Berater => 70.0,
            Quelle::Beschwerden => 40.0,
            Quelle::Freunde | Quelle::Medien => 50.0,
            Quelle::SozialeMedien => 30.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Info {
    pub wert: f64,
    pub quelle: Quelle,
    /// wann die Information ankam (sie beschreibt den Vortag)
    pub t: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Mitglied {
    pub id: u32,
    /// eigene Überzeugungen (ändern sich durch Erfahrung)
    pub werte: Werte,
    pub richtung: Richtung,
    #[serde(default)]
    pub buergermeister: bool,
    pub seit: f64,
    pub beliebtheit: f64,
    #[serde(default)]
    pub stimmen: u32,
    #[serde(default)]
    pub wissen: BTreeMap<Groesse, Info>,
    #[serde(default)]
    pub gedanke: String,
    /// muss zurücktreten (Bestechung aufgeflogen)
    #[serde(default)]
    pub ruecktritt: bool,
}

impl Mitglied {
    /// Geglaubter Wert; ohne eigene Information der Stand vom Vortag.
    pub fn glaubt(&self, g: Groesse, lage: &BTreeMap<Groesse, f64>) -> f64 {
        self.wissen
            .get(&g)
            .map(|i| i.wert)
            .or_else(|| lage.get(&g).copied())
            .unwrap_or(0.0)
    }
}

// ======================================================================= Anträge
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "art", content = "wert")]
pub enum Vorhaben {
    SteuerEinkommen(i8),
    SteuerUnternehmen(i8),
    Polizei,
    Strafmass(i8),
    Umweltauflage(bool),
    Gegenmassnahme(Art),
    Stadtfest,
}

impl Vorhaben {
    pub fn name(self) -> String {
        let punkte = |d: i8| {
            if d > 0 {
                format!("+{d} Punkte")
            } else {
                format!("−{} Punkte", -d)
            }
        };
        match self {
            Vorhaben::SteuerEinkommen(d) => format!("Einkommensteuer {}", punkte(d)),
            Vorhaben::SteuerUnternehmen(d) => format!("Unternehmensteuer {}", punkte(d)),
            Vorhaben::Polizei => "Polizei ausbauen".into(),
            Vorhaben::Strafmass(d) if d > 0 => "Strafen verschärfen".into(),
            Vorhaben::Strafmass(_) => "Strafen mildern".into(),
            Vorhaben::Umweltauflage(true) => "Umweltauflage für Fabriken einführen".into(),
            Vorhaben::Umweltauflage(false) => "Umweltauflage aufheben".into(),
            Vorhaben::Gegenmassnahme(a) => {
                let key = a.gegenmassnahme();
                let gebaeude = super::catalog::get(key).map_or(key, |t| t.name);
                format!("Gegen {}: {gebaeude} bauen", a.name())
            }
            Vorhaben::Stadtfest => "Stadtfest".into(),
        }
    }

    /// Gesetzesänderung: braucht zwei Drittel (P6)
    pub fn gesetz(self) -> bool {
        matches!(self, Vorhaben::Strafmass(_) | Vorhaben::Umweltauflage(_))
    }

    /// Große Frage: ab Hybrider Demokratie stimmen die Einwohner mit ab
    pub fn gross(self) -> bool {
        self.gesetz()
            || matches!(
                self,
                Vorhaben::SteuerEinkommen(_) | Vorhaben::SteuerUnternehmen(_)
            )
    }

    /// Die Größe, um die es geht
    pub fn groesse(self) -> Groesse {
        match self {
            Vorhaben::SteuerEinkommen(_) | Vorhaben::SteuerUnternehmen(_) => Groesse::Kasse,
            Vorhaben::Polizei | Vorhaben::Strafmass(_) => Groesse::Kriminalitaet,
            Vorhaben::Umweltauflage(_) => Groesse::Luft,
            Vorhaben::Gegenmassnahme(a) => art_groesse(a),
            Vorhaben::Stadtfest => Groesse::Glueck,
        }
    }

    /// Welcher Wert durch die Bilanz lernt (Index in `Werte::arr`)
    pub fn wert_index(self) -> usize {
        match self {
            Vorhaben::SteuerEinkommen(d) if d > 0 => 0,
            Vorhaben::SteuerUnternehmen(d) if d > 0 => 3,
            Vorhaben::SteuerEinkommen(_) | Vorhaben::SteuerUnternehmen(_) => 4,
            Vorhaben::Polizei | Vorhaben::Gegenmassnahme(_) => 1,
            Vorhaben::Strafmass(d) if d > 0 => 1,
            Vorhaben::Strafmass(_) | Vorhaben::Stadtfest => 3,
            Vorhaben::Umweltauflage(true) => 2,
            Vorhaben::Umweltauflage(false) => 4,
        }
    }

    /// Kurzer Grund hinter der Stimme
    fn motiv(self, ja: bool) -> &'static str {
        match (self, ja) {
            (Vorhaben::SteuerEinkommen(d), true) if d > 0 => {
                "Ohne mehr Einnahmen fehlt der Stadt Geld."
            }
            (Vorhaben::SteuerEinkommen(d), false) if d > 0 => {
                "Höhere Steuern bremsen das Wachstum."
            }
            (Vorhaben::SteuerEinkommen(_), true) => {
                "Niedrigere Steuern lassen den Leuten mehr Geld."
            }
            (Vorhaben::SteuerEinkommen(_), false) => "Die Stadt braucht die Einnahmen.",
            (Vorhaben::SteuerUnternehmen(d), true) if d > 0 => {
                "Die Betriebe sollen mehr beitragen."
            }
            (Vorhaben::SteuerUnternehmen(d), false) if d > 0 => {
                "Das schadet den Betrieben und den Arbeitsplätzen."
            }
            (Vorhaben::SteuerUnternehmen(_), true) => "Die Betriebe brauchen Luft zum Wachsen.",
            (Vorhaben::SteuerUnternehmen(_), false) => "Die Betriebe können das tragen.",
            (Vorhaben::Polizei, true) => "Mehr Polizei macht die Straßen sicherer.",
            (Vorhaben::Polizei, false) => "Eine weitere Wache ist zu teuer.",
            (Vorhaben::Strafmass(d), true) if d > 0 => "Härtere Strafen schrecken ab.",
            (Vorhaben::Strafmass(d), false) if d > 0 => "Härtere Strafen lösen die Ursachen nicht.",
            (Vorhaben::Strafmass(_), true) => "Die Strafen sind zu hart für die Lage.",
            (Vorhaben::Strafmass(_), false) => "Milde Strafen laden zu Taten ein.",
            (Vorhaben::Umweltauflage(true), true) => "Die Fabriken müssen sauberer werden.",
            (Vorhaben::Umweltauflage(true), false) => "Auflagen kosten Arbeit und Wachstum.",
            (Vorhaben::Umweltauflage(false), true) => "Die Auflage bremst die Fabriken unnötig.",
            (Vorhaben::Umweltauflage(false), false) => "Die Luft braucht den Schutz.",
            (Vorhaben::Gegenmassnahme(_), true) => "Wir müssen vorsorgen.",
            (Vorhaben::Gegenmassnahme(_), false) => "Das ist unnötig teuer.",
            (Vorhaben::Stadtfest, true) => "Ein Fest hebt die Stimmung.",
            (Vorhaben::Stadtfest, false) => "Dafür ist kein Geld da.",
        }
    }
}

/// Messgröße einer Katastrophe
pub fn art_groesse(a: Art) -> Groesse {
    match a {
        Art::Hungersnot => Groesse::Vorrat,
        Art::Stromausfall => Groesse::Strom,
        Art::Verschmutzung => Groesse::Luft,
        Art::Pandemie => Groesse::Kranke,
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stimme {
    pub id: u32,
    pub name: String,
    pub ja: bool,
    pub grund: String,
    /// hat Geld angenommen (sichtbar erst, wenn es aufgeflogen ist)
    #[serde(default)]
    pub bestochen: bool,
    #[serde(default)]
    pub aufgeflogen: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Antrag {
    pub id: u32,
    pub t: f64,
    pub vorhaben: Vorhaben,
    pub anlass: String,
    pub von: u32,
    pub von_name: String,
    pub stimmen: Vec<Stimme>,
    pub ja: u32,
    pub nein: u32,
    pub angenommen: bool,
    /// Bürgerentscheid (ja, nein), ab Hybrider Demokratie
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub buerger: Option<(u32, u32)>,
    /// echter Wert der Größe beim Beschluss
    pub echt: f64,
    /// Tagesausgaben beim Beschluss (für die Lesbarkeit der Kasse)
    #[serde(default)]
    pub ausgaben: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bilanz: Option<String>,
}

/// Ergebnis der letzten Wahl
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Wahl {
    pub tag: i64,
    /// frei, Sozialbedürfnis oder Ernennung
    pub art: String,
    pub waehler: u32,
    /// (Person, Name, Richtung, Stimmen, gewählt)
    pub ergebnis: Vec<(u32, String, Richtung, u32, bool)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Politics {
    #[serde(default)]
    pub rat: Vec<Mitglied>,
    #[serde(default)]
    pub naechste_wahl: i64,
    #[serde(default)]
    pub wahlen: u32,
    #[serde(default)]
    pub steuer_einkommen: f64,
    #[serde(default)]
    pub steuer_unternehmen: f64,
    #[serde(default)]
    pub strafmass: u8,
    #[serde(default)]
    pub umweltauflage: bool,
    #[serde(default)]
    pub polizei_extra: u32,
    /// Kürzungsstufe 0–3 (Forschung, Kultur, Krankenhaus)
    #[serde(default)]
    pub kuerzung: u8,
    #[serde(default)]
    pub kuerzung_tag: i64,
    #[serde(default)]
    pub antraege: Vec<Antrag>,
    #[serde(default)]
    pub naechste_id: u32,
    /// echte Kennzahlen des Vortags (Grundlage des Wissens)
    #[serde(default)]
    pub lage: BTreeMap<Groesse, f64>,
    /// Vorwarnungen, über die der Rat noch entscheidet
    #[serde(default)]
    pub warnungen: Vec<Art>,
    #[serde(default)]
    pub fest_bis: f64,
    #[serde(default)]
    pub steuer_frust_bis: f64,
    /// Tag des zuletzt beantworteten Protests
    #[serde(default = "minus_eins")]
    pub protest_beantwortet: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub letzte_wahl: Option<Wahl>,
}

fn minus_eins() -> i64 {
    -1
}

impl Politics {
    pub fn new(start_steuer: f64) -> Self {
        Politics {
            steuer_einkommen: start_steuer.clamp(0.0, STEUER_MAX),
            steuer_unternehmen: UNTERNEHMEN_START,
            naechste_wahl: WAHL_TAGE,
            protest_beantwortet: -1,
            ..Politics::default()
        }
    }

    pub fn is_member(&self, rid: u32) -> bool {
        self.rat.iter().any(|m| m.id == rid)
    }

    pub fn member(&self, rid: u32) -> Option<&Mitglied> {
        self.rat.iter().find(|m| m.id == rid)
    }
}

/// Mehrheit (P6): einfache Mehrheit, Gesetzesänderungen zwei Drittel.
pub fn passes(ja: u32, stimmen: u32, gesetz: bool) -> bool {
    if gesetz {
        3 * ja >= 2 * stimmen && ja > 0
    } else {
        2 * ja > stimmen
    }
}

/// Satz auf 5-Punkte-Schritte runden und begrenzen
fn stufe(satz: f64) -> f64 {
    ((satz / STEUER_SCHRITT).round() * STEUER_SCHRITT).clamp(0.0, STEUER_MAX)
}

impl Simulation {
    // ------------------------------------------------------------------ Grundlagen
    /// Sitze im Rat bei der aktuellen Einwohnerzahl (0 = noch kein Rat)
    pub fn seats(&self) -> usize {
        let n = self.residents.len();
        // Anarchie: kein Stadtrat, große Fragen entscheidet die Versammlung (B11)
        if n < RAT_AB || self.economy.system == System::Anarchie {
            0
        } else if n <= KLEIN_BIS {
            SITZE_KLEIN
        } else {
            SITZE
        }
    }

    pub fn is_member(&self, rid: u32) -> bool {
        self.politics.is_member(rid)
    }

    /// Überzeugungen eines Einwohners: gespeichert (geerbt) oder aus Eigenschaften
    /// und einer festen Streuung je Person abgeleitet (verbraucht keinen Zufall).
    pub fn werte(&self, r: &Resident) -> Werte {
        if let Some(w) = r.eig.and_then(|e| e.werte) {
            return w;
        }
        let t = self.traits(r);
        let s = |k: u32| streu(r.id, 0x501 + k) * 100.0;
        let mix = |k: u32, eig: u8| 0.6 * s(k) + 0.4 * f64::from(eig.min(100));
        Werte {
            sparsamkeit: u8_of(mix(0, 100 - t.gier.min(100))),
            sicherheit: u8_of(mix(1, t.gesetzestreue.min(100))),
            umwelt: u8_of(s(2)),
            gemeinschaft: u8_of(mix(3, t.sozial)),
            wachstum: u8_of(mix(4, t.ehrgeiz)),
            sturheit: u8_of(s(5)),
        }
    }

    /// Vererbung der Überzeugungen: Mittel der Eltern ± 10, zu 25 % eigene Prägung
    /// (feste Streuung je Kind, kein Zufall).
    pub(crate) fn inherit_werte(&self, kind: &Resident, a: &Resident, b: &Resident) -> Werte {
        let (wa, wb) = (self.werte(a).arr(), self.werte(b).arr());
        let eigen = self.werte(&Resident {
            eig: kind.eig.map(|e| Traits { werte: None, ..e }),
            ..kind.clone()
        });
        let ea = eigen.arr();
        let mut out = [0.0; 5];
        for i in 0..5 {
            let k = i as u32;
            out[i] = if streu(kind.id, 0x510 + k) < super::life::PRAEGUNG {
                ea[i]
            } else {
                (wa[i] + wb[i]) / 2.0 + (streu(kind.id, 0x518 + k) - 0.5) * 0.2
            };
        }
        Werte::from_arr(out, eigen.sturheit)
    }

    pub fn has_taxes(&self) -> bool {
        matches!(
            self.economy.system,
            System::Kapitalismus | System::Grundeinkommen
        )
    }

    /// Einkommensteuer (nur Kapitalismus und Grundeinkommen)
    pub fn income_tax(&self) -> f64 {
        if self.has_taxes() {
            self.politics.steuer_einkommen
        } else {
            0.0
        }
    }

    /// Unternehmensteuer auf Gewinne (nur Kapitalismus)
    pub fn corporate_tax(&self) -> f64 {
        if self.economy.system == System::Kapitalismus {
            self.politics.steuer_unternehmen
        } else {
            0.0
        }
    }

    /// Glück aus Politik: Stadtfest, Steuererhöhung (nach Gier), Kürzung bei Kultur.
    pub fn politics_happiness(&self, r: &Resident) -> f64 {
        let mut g = 0.0;
        if self.politics.fest_bis > self.sim_ms {
            g += FEST_GLUECK;
        }
        if self.politics.steuer_frust_bis > self.sim_ms {
            g -= f64::from(self.traits(r).gier.min(100)) / 25.0;
        }
        if self.politics.kuerzung >= 2 {
            g -= 2.0;
        }
        g
    }

    /// Umweltauflage: Fabriken produzieren 5 % weniger …
    pub fn regulation_output_factor(&self) -> f64 {
        if self.politics.umweltauflage {
            0.95
        } else {
            1.0
        }
    }

    /// … und stoßen 20 % weniger aus.
    pub fn regulation_emission_factor(&self) -> f64 {
        if self.politics.umweltauflage {
            0.8
        } else {
            1.0
        }
    }

    /// Kürzung Stufe 1: Forschung halbiert
    pub fn cut_research_factor(&self) -> f64 {
        if self.politics.kuerzung >= 1 {
            0.5
        } else {
            1.0
        }
    }

    /// Kürzung Stufe 3: Krankenhäuser versorgen nur die Hälfte
    pub fn cut_health_factor(&self) -> f64 {
        if self.politics.kuerzung >= 3 {
            0.5
        } else {
            1.0
        }
    }

    /// Jede Kürzungsstufe spart 5 % der Ausgaben
    pub fn cut_spending_factor(&self) -> f64 {
        1.0 - 0.05 * f64::from(self.politics.kuerzung)
    }

    /// Schärfere Strafen schrecken stärker ab (5 Punkte je Stufe, ohne Gericht 2)
    pub fn penalty_deterrence(&self, gericht: bool) -> f64 {
        f64::from(self.politics.strafmass) * if gericht { 5.0 } else { 2.0 }
    }

    /// Obergrenze der Polizeiversorgung (zusätzliche Wachen nach Ratsbeschluss)
    pub fn police_cap(&self) -> f64 {
        1.0 + 0.25 * f64::from(self.politics.polizei_extra)
    }

    fn rathaus(&self) -> Option<u32> {
        self.buildings
            .values()
            .find(|b| b.key == RATHAUS)
            .map(|b| b.id)
    }

    fn person_name(&self, rid: u32) -> String {
        self.residents
            .get(&rid)
            .map_or_else(|| "Unbekannt".into(), |r| format!("{} {}", r.vn, r.nn))
    }

    pub(crate) fn home_district(&self, rid: u32) -> Option<usize> {
        self.residents
            .get(&rid)
            .and_then(|r| r.home)
            .and_then(|h| self.buildings.get(&h))
            .map(|b| b.d)
    }

    fn daily_spending(&self) -> f64 {
        self.economy.kennzahlen.ausgaben.max(1.0)
    }

    // ------------------------------------------------------------------ Messen
    /// Echte Werte aller Größen heute
    pub fn measure_politics(&self) -> BTreeMap<Groesse, f64> {
        let n = self.residents.len();
        let bekannt: u32 = self
            .crime
            .tage
            .iter()
            .rev()
            .take(5)
            .map(|c| c.bekannt)
            .sum();
        let glueck = if n > 0 {
            self.residents.values().map(|r| r.glueck).sum::<f64>() / n as f64
        } else {
            0.0
        };
        let mut m = BTreeMap::new();
        m.insert(Groesse::Kasse, self.economy.kasse);
        m.insert(Groesse::Saldo, self.economy.kennzahlen.saldo);
        m.insert(
            Groesse::Kriminalitaet,
            if n > 0 {
                f64::from(bekannt) / n as f64 * 1000.0
            } else {
                0.0
            },
        );
        m.insert(Groesse::Glueck, glueck);
        m.insert(
            Groesse::Arbeitslosigkeit,
            self.economy.kennzahlen.arbeitslosenquote,
        );
        m.insert(Groesse::Luft, self.air_quality().index);
        m.insert(Groesse::Vorrat, self.disaster_metric(Art::Hungersnot));
        m.insert(Groesse::Strom, self.supply.strom_last);
        m.insert(Groesse::Kranke, self.disaster_metric(Art::Pandemie));
        m
    }

    /// Fehler des Wissens ±5 % bis ±30 %: Qualifikation des Mitglieds und Besetzung
    /// des Rathauses (Rückfrage 14).
    pub fn knowledge_error(&self, rid: u32) -> f64 {
        let qual = self.residents.get(&rid).map_or(0.0, |r| {
            let t = self.traits(r);
            (f64::from(t.begabung) / 100.0 + if r.studium { 0.3 } else { 0.0 }).min(1.0)
        });
        let staff = self
            .rathaus()
            .and_then(|id| self.buildings.get(&id))
            .map_or(0.0, |b| {
                let n = b
                    .arbeiter
                    .iter()
                    .filter(|w| !self.politics.is_member(**w))
                    .count();
                (n as f64 / 8.0).min(1.0)
            });
        0.05 + 0.25 * (1.0 - (0.5 * qual + 0.5 * staff))
    }

    /// Verfügbare Quellen für eine Größe mit Gewicht (Glaubwürdigkeit)
    pub fn sources_for(&self, g: Groesse, rid: u32) -> Vec<(Quelle, f64)> {
        let mut out = vec![(
            Quelle::Statistikamt,
            Quelle::Statistikamt.glaubwuerdigkeit(),
        )];
        let berater = self
            .rathaus()
            .and_then(|id| self.buildings.get(&id))
            .is_some_and(|b| {
                b.arbeiter.iter().any(|w| {
                    !self.politics.is_member(*w) && self.residents.get(w).is_some_and(|r| r.studium)
                })
            });
        if berater {
            out.push((Quelle::Berater, Quelle::Berater.glaubwuerdigkeit()));
        }
        if matches!(
            g,
            Groesse::Kriminalitaet
                | Groesse::Glueck
                | Groesse::Arbeitslosigkeit
                | Groesse::Luft
                | Groesse::Kranke
        ) {
            out.push((Quelle::Beschwerden, Quelle::Beschwerden.glaubwuerdigkeit()));
        }
        if matches!(g, Groesse::Glueck | Groesse::Arbeitslosigkeit)
            && !self.friends_of(rid).is_empty()
        {
            out.push((Quelle::Freunde, Quelle::Freunde.glaubwuerdigkeit()));
        }
        if self.research.has("K5")
            && matches!(
                g,
                Groesse::Kriminalitaet
                    | Groesse::Kasse
                    | Groesse::Saldo
                    | Groesse::Luft
                    | Groesse::Kranke
            )
        {
            out.push((Quelle::Medien, Quelle::Medien.glaubwuerdigkeit()));
        }
        if self.effect(Ziel::SozialeMedien) > 0.0 {
            out.push((
                Quelle::SozialeMedien,
                Quelle::SozialeMedien.glaubwuerdigkeit(),
            ));
        }
        out
    }

    fn friends_of(&self, rid: u32) -> Vec<u32> {
        self.social
            .contacts(rid)
            .iter()
            .filter(|(_, n)| *n >= FREUND_AB)
            .map(|(id, _)| *id)
            .filter(|id| self.residents.contains_key(id))
            .collect()
    }

    /// Ein Wert, wie er über die Quelle ankommt.
    pub(crate) fn perceive(&mut self, g: Groesse, q: Quelle, rid: u32, fehler: f64) -> f64 {
        let wahr = self
            .politics
            .lage
            .get(&g)
            .copied()
            .unwrap_or_else(|| self.measure_politics()[&g]);
        let skala = if matches!(g, Groesse::Kasse | Groesse::Saldo) {
            wahr.abs().max(self.daily_spending())
        } else {
            wahr.abs().max(g.skala())
        };
        let u = self.rng.range(-1.0, 1.0);
        let v = match q {
            Quelle::Statistikamt => wahr + fehler * u * skala,
            Quelle::Berater => wahr + 0.6 * fehler * u * skala,
            Quelle::Beschwerden => match g {
                // Beschwerden übertreiben Kriminalität
                Groesse::Kriminalitaet => 1.3 * wahr + 0.25 * u * skala,
                Groesse::Glueck => self.district_happiness(rid).unwrap_or(wahr) + 0.1 * u * skala,
                _ => wahr + 0.25 * u * skala,
            },
            Quelle::Freunde => {
                let f = self.friends_of(rid);
                let k = f.len().max(1) as f64;
                match g {
                    Groesse::Glueck => {
                        f.iter().map(|id| self.residents[id].glueck).sum::<f64>() / k
                    }
                    Groesse::Arbeitslosigkeit => {
                        let suchend = f
                            .iter()
                            .filter(|id| {
                                let r = &self.residents[*id];
                                self.phase(r).works() && r.job.is_none()
                            })
                            .count();
                        suchend as f64 / k * 100.0
                    }
                    _ => wahr + 0.2 * u * skala,
                }
            }
            Quelle::Medien => {
                let verstaerkt = match g {
                    Groesse::Kriminalitaet => 1.5,
                    Groesse::Kranke => 1.2,
                    _ => 1.0,
                };
                verstaerkt * wahr + 0.15 * u * skala
            }
            Quelle::SozialeMedien => {
                if matches!(g, Groesse::Kasse | Groesse::Saldo) {
                    wahr + 0.5 * u * skala
                } else {
                    wahr * (1.0 + 0.5 * u)
                }
            }
        };
        g.begrenzt(v)
    }

    fn district_happiness(&self, rid: u32) -> Option<f64> {
        let d = self.home_district(rid)?;
        let (mut sum, mut k) = (0.0, 0usize);
        for r in self.residents.values() {
            if r.home.and_then(|h| self.buildings.get(&h)).map(|b| b.d) == Some(d) {
                sum += r.glueck;
                k += 1;
            }
        }
        (k > 0).then(|| sum / k as f64)
    }

    /// Jedes Mitglied frischt etwa 60 % seines Wissens auf.
    pub(crate) fn update_knowledge(&mut self, alles: bool) {
        let now = self.sim_ms;
        for i in 0..self.politics.rat.len() {
            let rid = self.politics.rat[i].id;
            let fehler = self.knowledge_error(rid);
            for g in GROESSEN {
                if !alles && !self.rng.chance(0.6) {
                    continue;
                }
                let quellen = self.sources_for(g, rid);
                let Some(q) = self.rng.weighted(&quellen) else {
                    continue;
                };
                let wert = self.perceive(g, q, rid, fehler);
                self.politics.rat[i].wissen.insert(
                    g,
                    Info {
                        wert,
                        quelle: q,
                        t: now,
                    },
                );
            }
        }
    }

    // ------------------------------------------------------------------ Rat und Wahlen
    /// Gründung: Steuersätze stehen schon, der erste Rat wird gewählt.
    pub(crate) fn start_politics(&mut self) {
        self.politics.lage = self.measure_politics();
        self.politics.naechste_wahl = self.day_index() + WAHL_TAGE;
        if self.seats() > 0 {
            self.hold_election(true);
        }
    }

    /// Wählbar: im Berufsleben mit mindestens einer Amtszeit bis zur Rente, nicht in
    /// Haft, ohne Vorstrafe.
    fn eligible(&self, r: &Resident) -> bool {
        self.phase(r) == Phase::Beruf
            && self.lifespan_days(r) * self.retire_share() - self.age_days(r) >= WAHL_TAGE as f64
            && !self.in_custody(r.id)
            && !self.has_record(r.id)
    }

    /// Kandidaten: Ehrgeizige und Gesellige, dazu die bisherigen Mitglieder.
    fn candidates(&self, n: usize) -> Vec<u32> {
        let salz = 0x520 + self.politics.wahlen;
        let mut pool: Vec<(u32, f64)> = self
            .residents
            .values()
            .filter(|r| self.eligible(r))
            .map(|r| {
                let t = self.traits(r);
                let bisher = if self.politics.is_member(r.id) {
                    1000.0
                } else {
                    0.0
                };
                // Kommunismus: Sozialbedürfnis zählt, sonst Ehrgeiz und Geselligkeit
                let eignung = if self.economy.system == System::Kommunismus {
                    f64::from(t.sozial)
                } else {
                    f64::from(t.ehrgeiz) + 0.5 * f64::from(t.sozial)
                };
                (r.id, bisher + eignung + 30.0 * streu(r.id, salz))
            })
            .collect();
        pool.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        pool.into_iter().take(n).map(|x| x.0).collect()
    }

    /// Wahl: `voll` = alle Sitze (regulär), sonst nur freie Sitze (Nachwahl).
    pub(crate) fn hold_election(&mut self, voll: bool) {
        let sitze = self.seats();
        if sitze == 0 {
            return;
        }
        let bleiben: Vec<u32> = if voll && self.economy.system != System::Planwirtschaft {
            Vec::new()
        } else {
            self.politics.rat.iter().map(|m| m.id).collect()
        };
        let frei = sitze.saturating_sub(bleiben.len());
        let sys = self.economy.system;
        let cands: Vec<u32> = self
            .candidates((3 * sitze).max(9))
            .into_iter()
            .filter(|c| !bleiben.contains(c))
            .collect();
        let tag = self.day_index();
        // Stimmen je Kandidat
        let mut stimmen: BTreeMap<u32, u32> = cands.iter().map(|c| (*c, 0)).collect();
        let mut waehler = 0u32;
        let art = match sys {
            System::Kapitalismus | System::Grundeinkommen => {
                let cw: Vec<(u32, Werte, Option<usize>)> = cands
                    .iter()
                    .filter_map(|c| self.residents.get(c))
                    .map(|r| (r.id, self.werte(r), self.home_district(r.id)))
                    .collect();
                for v in self.residents.values() {
                    if self.phase(v) < Phase::Ausbildung || cw.is_empty() {
                        continue;
                    }
                    waehler += 1;
                    let mut wv = self.werte(v);
                    // Not: wer leidet, sucht Gemeinschaft (P7)
                    if self.hardship(v) > 30.0 {
                        wv.shift(3, 20.0);
                    }
                    let dv = v.home.and_then(|h| self.buildings.get(&h)).map(|b| b.d);
                    let best = cw
                        .iter()
                        .map(|(id, w, d)| {
                            let mut s = wv.distance(w);
                            if *id == v.id {
                                s -= 100.0;
                            } else if self.social.get(v.id, *id) >= FREUND_AB {
                                s -= 15.0;
                            }
                            if d.is_some() && *d == dv {
                                s -= 5.0;
                            }
                            (*id, s)
                        })
                        .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
                    if let Some((id, _)) = best {
                        *stimmen.entry(id).or_default() += 1;
                    }
                }
                "frei"
            }
            System::Kommunismus | System::Anarchie => {
                // Einwohner mit hohem Sozialbedürfnis (Wirtschafts-Doc)
                for c in &cands {
                    if let Some(r) = self.residents.get(c) {
                        let s = f64::from(self.traits(r).sozial)
                            + 10.0 * streu(*c, 0x530 + self.politics.wahlen);
                        stimmen.insert(*c, s.round() as u32);
                    }
                }
                "Sozialbedürfnis"
            }
            System::Planwirtschaft => {
                // der Rat ernennt, wer dem Bürgermeister am nächsten steht
                let vorbild = self
                    .politics
                    .rat
                    .iter()
                    .find(|m| m.buergermeister)
                    .map(|m| m.werte);
                for c in &cands {
                    if let Some(r) = self.residents.get(c) {
                        let s = match vorbild {
                            Some(w) => 100.0 - w.distance(&self.werte(r)),
                            None => {
                                let t = self.traits(r);
                                (f64::from(t.begabung) + f64::from(t.ehrgeiz)) / 2.0
                            }
                        };
                        stimmen.insert(*c, s.max(0.0).round() as u32);
                    }
                }
                "Ernennung"
            }
        };
        let mut rangliste: Vec<(u32, u32)> = stimmen.iter().map(|(a, b)| (*a, *b)).collect();
        rangliste.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        let gewaehlt: Vec<(u32, u32)> = rangliste.iter().take(frei).copied().collect();
        // bisherige Mitglieder, die nicht bleiben, verlassen den Rat
        if voll && sys != System::Planwirtschaft {
            let alt: Vec<u32> = self.politics.rat.iter().map(|m| m.id).collect();
            for id in alt {
                if !gewaehlt.iter().any(|g| g.0 == id) {
                    self.leave_council(id);
                }
            }
            self.politics
                .rat
                .retain(|m| gewaehlt.iter().any(|g| g.0 == m.id));
        }
        let max_stimmen = gewaehlt.iter().map(|g| g.1).max().unwrap_or(1).max(1);
        for (id, s) in &gewaehlt {
            if let Some(m) = self.politics.rat.iter_mut().find(|m| m.id == *id) {
                m.stimmen = *s;
                continue;
            }
            let beliebt = if art == "frei" {
                30.0 + 50.0 * f64::from(*s) / f64::from(max_stimmen)
            } else {
                60.0
            };
            self.join_council(*id, *s, beliebt);
        }
        // Bürgermeister: meiste Stimmen (Planwirtschaft: bleibt im Amt)
        let bm_bleibt =
            sys == System::Planwirtschaft && self.politics.rat.iter().any(|m| m.buergermeister);
        if !bm_bleibt && (voll || !self.politics.rat.iter().any(|m| m.buergermeister)) {
            let neu = self
                .politics
                .rat
                .iter()
                .max_by(|a, b| a.stimmen.cmp(&b.stimmen).then(b.id.cmp(&a.id)))
                .map(|m| m.id);
            for m in &mut self.politics.rat {
                m.buergermeister = Some(m.id) == neu;
            }
        }
        self.refresh_council_jobs();
        self.politics.letzte_wahl = Some(Wahl {
            tag,
            art: art.into(),
            waehler,
            ergebnis: rangliste
                .iter()
                .take(12)
                .filter_map(|(id, s)| {
                    let r = self.residents.get(id)?;
                    Some((
                        *id,
                        format!("{} {}", r.vn, r.nn),
                        self.werte(r).richtung(),
                        *s,
                        gewaehlt.iter().any(|g| g.0 == *id),
                    ))
                })
                .collect(),
        });
        if voll {
            self.politics.wahlen += 1;
            self.politics.naechste_wahl = tag + WAHL_TAGE;
        }
        if gewaehlt.is_empty() {
            return;
        }
        // Meldung
        let mut je: BTreeMap<Richtung, u32> = BTreeMap::new();
        for m in &self.politics.rat {
            *je.entry(m.richtung).or_default() += 1;
        }
        let verteilung = je
            .iter()
            .map(|(r, n)| format!("{} {n}", r.name()))
            .collect::<Vec<_>>()
            .join(", ");
        let bm = self.politics.rat.iter().find(|m| m.buergermeister).cloned();
        let bm_text = bm.as_ref().map_or(String::new(), |m| {
            let w = self.residents.get(&m.id).is_some_and(|r| r.w);
            format!(
                ". {} ist {} ({})",
                self.person_name(m.id),
                if w {
                    "Bürgermeisterin"
                } else {
                    "Bürgermeister"
                },
                m.richtung.name()
            )
        });
        let text = if voll {
            let wie = match art {
                "frei" => format!("{waehler} Wähler"),
                "Sozialbedürfnis" => "nach Sozialbedürfnis".into(),
                _ => "ernannt".into(),
            };
            format!(
                "Wahl ({wie}): Stadtrat mit {} Sitzen ({verteilung}){bm_text}",
                self.politics.rat.len()
            )
        } else {
            let namen = gewaehlt
                .iter()
                .map(|(id, _)| self.person_name(*id))
                .collect::<Vec<_>>()
                .join(", ");
            format!("Nachwahl: {namen} rückt in den Stadtrat nach")
        };
        self.push_entry(Kat::Politik, text, bm.map(|m| m.id), self.rathaus());
    }

    /// Neues Ratsmitglied (auch nach einer Machtergreifung in der Anarchie).
    pub(crate) fn add_council_member(&mut self, rid: u32, stimmen: u32, beliebtheit: f64) {
        self.join_council(rid, stimmen, beliebtheit);
    }

    fn join_council(&mut self, rid: u32, stimmen: u32, beliebtheit: f64) {
        let Some(r) = self.residents.get(&rid) else {
            return;
        };
        let werte = self.werte(r);
        self.politics.rat.push(Mitglied {
            id: rid,
            werte,
            richtung: werte.richtung(),
            buergermeister: false,
            seit: self.sim_ms,
            beliebtheit,
            stimmen,
            wissen: BTreeMap::new(),
            gedanke: String::new(),
            ruecktritt: false,
        });
        if let Some(rh) = self.rathaus() {
            if self.residents.get(&rid).and_then(|r| r.job) != Some(rh) {
                let platz = 8 + self.politics.rat.len() as u32;
                if let Some(b) = self.buildings.get_mut(&rh) {
                    b.jobs = b.jobs.max(platz);
                }
                self.take_job(rid, rh);
            }
        }
        // Wissen von Anfang an (aus allen Quellen)
        let i = self.politics.rat.len() - 1;
        let fehler = self.knowledge_error(rid);
        for g in GROESSEN {
            let quellen = self.sources_for(g, rid);
            if let Some(q) = self.rng.weighted(&quellen) {
                let wert = self.perceive(g, q, rid, fehler);
                self.politics.rat[i].wissen.insert(
                    g,
                    Info {
                        wert,
                        quelle: q,
                        t: self.sim_ms,
                    },
                );
            }
        }
    }

    /// Ein Mitglied verlässt den Rat und gibt die Stelle im Rathaus auf.
    fn leave_council(&mut self, rid: u32) {
        self.politics.rat.retain(|m| m.id != rid);
        let rh = self.rathaus();
        if rh.is_some() && self.residents.get(&rid).and_then(|r| r.job) == rh {
            self.quit_job(rid);
            self.set_resident(rid, |r| r.beruf = None);
        }
    }

    /// Berufsbezeichnung im Rathaus
    fn refresh_council_jobs(&mut self) {
        let rat: Vec<(u32, bool)> = self
            .politics
            .rat
            .iter()
            .map(|m| (m.id, m.buergermeister))
            .collect();
        for (id, bm) in rat {
            self.set_resident(id, |r| {
                r.beruf = Some(
                    match (bm, r.w) {
                        (true, true) => "Bürgermeisterin",
                        (true, false) => "Bürgermeister",
                        (false, true) => "Ratsmitglied",
                        (false, false) => "Ratsmitglied",
                    }
                    .into(),
                );
            });
        }
    }

    /// Ausgeschiedene (Tod, Wegzug, Rente, Haft, Rücktritt, Abwahl) ersetzen.
    pub(crate) fn check_council(&mut self) {
        let raus: Vec<(u32, &'static str)> = self
            .politics
            .rat
            .iter()
            .filter_map(|m| {
                let Some(r) = self.residents.get(&m.id) else {
                    return Some((m.id, "ist nicht mehr in der Stadt"));
                };
                if m.ruecktritt {
                    Some((m.id, "tritt zurück"))
                } else if self.phase(r) != Phase::Beruf {
                    Some((m.id, "geht in den Ruhestand"))
                } else if self.in_custody(m.id) {
                    Some((m.id, "ist in Haft"))
                } else if m.beliebtheit < ABWAHL_UNTER {
                    Some((m.id, "wird wegen geringer Beliebtheit abgewählt"))
                } else {
                    None
                }
            })
            .collect();
        for (id, grund) in &raus {
            let name = self.person_name(*id);
            let lebt = self.residents.contains_key(id);
            self.leave_council(*id);
            if lebt {
                self.push_entry(
                    Kat::Politik,
                    format!("{name} {grund} und verlässt den Stadtrat"),
                    Some(*id),
                    None,
                );
            } else {
                self.push_news(
                    Kat::Politik,
                    format!("{name} {grund}, ein Sitz im Stadtrat ist frei"),
                );
            }
        }
        // Größe des Rats folgt der Einwohnerzahl
        let sitze = self.seats();
        while self.politics.rat.len() > sitze {
            let id = self
                .politics
                .rat
                .iter()
                .filter(|m| !m.buergermeister)
                .min_by(|a, b| a.beliebtheit.total_cmp(&b.beliebtheit))
                .map(|m| m.id);
            match id {
                Some(id) => self.leave_council(id),
                None => break,
            }
        }
        if self.politics.rat.len() < sitze {
            self.hold_election(false);
        }
    }

    /// Beliebtheit folgt der Zufriedenheit der Einwohner gleicher Richtung.
    pub(crate) fn update_popularity(&mut self) {
        let mut sum: BTreeMap<Richtung, (f64, u32)> = BTreeMap::new();
        for r in self.residents.values() {
            if self.phase(r) < Phase::Ausbildung {
                continue;
            }
            let e = sum.entry(self.werte(r).richtung()).or_default();
            e.0 += r.glueck;
            e.1 += 1;
        }
        for m in &mut self.politics.rat {
            if let Some((s, n)) = sum.get(&m.richtung).filter(|x| x.1 > 0) {
                let ziel = s / f64::from(*n);
                m.beliebtheit += 0.2 * (ziel - m.beliebtheit);
            }
        }
    }

    // ------------------------------------------------------------------ Haushalt
    /// Kredit bis 10 Tagesausgaben, danach Kürzungen (P3); höchstens alle 3 Tage
    /// eine Stufe.
    pub(crate) fn budget_day(&mut self) {
        let tag = self.day_index();
        if tag - self.politics.kuerzung_tag < 3 && self.politics.kuerzung_tag > 0 {
            return;
        }
        let kasse = self.economy.kasse;
        let grenze = -KREDIT_TAGE * self.daily_spending();
        const BEREICHE: [&str; 3] = ["Forschung", "Kultur", "Krankenhaus"];
        if kasse < grenze && self.politics.kuerzung < 3 {
            self.politics.kuerzung += 1;
            self.politics.kuerzung_tag = tag;
            let k = usize::from(self.politics.kuerzung - 1);
            self.push_entry(
                Kat::Politik,
                format!(
                    "Kredit ausgeschöpft ({}): Kürzung bei {}",
                    Groesse::Kasse.text(kasse),
                    BEREICHE[k]
                ),
                None,
                self.rathaus(),
            );
        } else if kasse > 0.0 && self.politics.kuerzung > 0 {
            let k = usize::from(self.politics.kuerzung - 1);
            self.politics.kuerzung -= 1;
            self.politics.kuerzung_tag = tag;
            self.push_news(
                Kat::Politik,
                format!(
                    "Die Kasse erholt sich: Kürzung bei {} aufgehoben",
                    BEREICHE[k]
                ),
            );
        }
    }

    // ------------------------------------------------------------------ Entscheiden
    /// Nutzen eines Vorhabens aus Sicht von Überzeugungen und geglaubter Lage.
    pub fn utility(&self, werte: &Werte, glaubt: &dyn Fn(Groesse) -> f64, v: Vorhaben) -> f64 {
        let a = self.daily_spending();
        let d = |g: Groesse| druck(g, glaubt(g), a);
        let [sp, si, um, ge, wa] = werte.arr();
        // Kasse in 5 Tagen, wenn der Saldo bleibt
        let kasse = glaubt(Groesse::Kasse) + 5.0 * glaubt(Groesse::Saldo);
        let (kd, cd, gd, ad, ld) = (
            druck(Groesse::Kasse, kasse, a),
            d(Groesse::Kriminalitaet),
            d(Groesse::Glueck),
            d(Groesse::Arbeitslosigkeit),
            d(Groesse::Luft),
        );
        let satz = self.politics.steuer_einkommen;
        let satz_u = self.politics.steuer_unternehmen;
        let u = match v {
            Vorhaben::SteuerEinkommen(x) => {
                let hoch = 1.2 * sp * kd + 0.3 * ge * kd.max(0.0)
                    - 1.2 * wa * (0.25 + satz)
                    - 0.3 * gd.max(0.0);
                if x > 0 {
                    hoch
                } else {
                    -hoch
                }
            }
            Vorhaben::SteuerUnternehmen(x) => {
                let hoch = 0.8 * sp * kd + 0.5 * ge - wa * (0.4 + 2.0 * satz_u) - 0.3 * ad.max(0.0);
                if x > 0 {
                    hoch
                } else {
                    -hoch
                }
            }
            Vorhaben::Polizei => 1.2 * si * cd - sp * (0.3 + 0.3 * kd.max(0.0)),
            Vorhaben::Strafmass(x) => {
                let hoch = si * (cd + 0.2) - 0.5 * ge;
                if x > 0 {
                    hoch
                } else {
                    -hoch
                }
            }
            Vorhaben::Umweltauflage(an) => {
                let hoch = 1.2 * um * (ld + 0.3) - 0.5 * wa - 0.3 * ad.max(0.0);
                if an {
                    hoch
                } else {
                    -hoch
                }
            }
            Vorhaben::Gegenmassnahme(art) => {
                (0.5 + si) * d(art_groesse(art)).max(0.0) - 0.5 * sp * kd.max(0.0)
            }
            Vorhaben::Stadtfest => ge * gd - sp * (0.3 + 0.3 * kd.max(0.0)),
        };
        u - STATUS_QUO
    }

    /// Mögliche Vorhaben aus eigener Überzeugung oder Kennzahlen (P5).
    fn options(&self) -> Vec<Vorhaben> {
        let p = &self.politics;
        let mut out = Vec::new();
        if self.has_taxes() {
            if p.steuer_einkommen < STEUER_MAX - 1e-9 {
                out.push(Vorhaben::SteuerEinkommen(5));
            }
            if p.steuer_einkommen > 1e-9 {
                out.push(Vorhaben::SteuerEinkommen(-5));
            }
        }
        if self.economy.system == System::Kapitalismus {
            if p.steuer_unternehmen < STEUER_MAX - 1e-9 {
                out.push(Vorhaben::SteuerUnternehmen(5));
            }
            if p.steuer_unternehmen > 1e-9 {
                out.push(Vorhaben::SteuerUnternehmen(-5));
            }
        }
        if p.polizei_extra < POLIZEI_EXTRA_MAX && self.residents.len() >= 50 {
            out.push(Vorhaben::Polizei);
        }
        if self.has_court() && p.strafmass < STRAFMASS_MAX {
            out.push(Vorhaben::Strafmass(1));
        }
        if p.strafmass > 0 {
            out.push(Vorhaben::Strafmass(-1));
        }
        out.push(Vorhaben::Umweltauflage(!p.umweltauflage));
        if p.fest_bis <= self.sim_ms {
            out.push(Vorhaben::Stadtfest);
        }
        out
    }

    /// Kam dasselbe Vorhaben in den letzten `tage` Tagen schon zur Abstimmung?
    fn recently(&self, v: Vorhaben, tage: i64) -> bool {
        let heute = self.day_index();
        self.politics
            .antraege
            .iter()
            .rev()
            .take_while(|a| heute - self.cal.day_index(a.t) < tage)
            .any(|a| a.vorhaben == v)
    }

    /// Gegenmaßnahme freigeschaltet und noch nötig?
    pub fn countermeasure_needed(&self, art: Art) -> bool {
        self.countermeasure_unlocked(art) && self.protection(art) < 1.0
    }

    /// Antrag des Tages: Pflicht nach Protest (P11), erkannte Vorwarnung, dann
    /// Kennzahlen und Überzeugungen (P5).
    pub(crate) fn propose(&mut self) -> Option<(Vorhaben, String, u32)> {
        if self.politics.rat.is_empty() {
            return None;
        }
        let tag = self.day_index();
        let lage = self.politics.lage.clone();
        let bm = self
            .politics
            .rat
            .iter()
            .find(|m| m.buergermeister)
            .unwrap_or(&self.politics.rat[0])
            .id;
        // 1. Protest: Antrag zum Thema ist Pflicht
        if let Some((thema, t)) = self.crime.protest {
            if tag - t <= 1 && self.politics.protest_beantwortet != t {
                self.politics.protest_beantwortet = t;
                let v = match thema {
                    Thema::Hunger if self.countermeasure_needed(Art::Hungersnot) => {
                        Some(Vorhaben::Gegenmassnahme(Art::Hungersnot))
                    }
                    Thema::Hunger => None,
                    Thema::Kriminalitaet => {
                        if self.politics.polizei_extra < POLIZEI_EXTRA_MAX {
                            Some(Vorhaben::Polizei)
                        } else if self.has_court() && self.politics.strafmass < STRAFMASS_MAX {
                            Some(Vorhaben::Strafmass(1))
                        } else {
                            None
                        }
                    }
                    Thema::Unzufriedenheit | Thema::Steuern
                        if self.has_taxes() && self.politics.steuer_einkommen > 1e-9 =>
                    {
                        Some(Vorhaben::SteuerEinkommen(-5))
                    }
                    Thema::Unzufriedenheit if self.politics.fest_bis <= self.sim_ms => {
                        Some(Vorhaben::Stadtfest)
                    }
                    Thema::Kasse
                        if self.has_taxes()
                            && self.politics.steuer_einkommen < STEUER_MAX - 1e-9 =>
                    {
                        Some(Vorhaben::SteuerEinkommen(5))
                    }
                    _ => None,
                };
                if let Some(v) = v {
                    return Some((
                        v,
                        format!("Pflichtantrag nach Protest wegen {}", thema.name()),
                        bm,
                    ));
                }
            }
        }
        // 2. Vorwarnungen: erkennt sie ein Mitglied?
        let warnungen = self.politics.warnungen.clone();
        for art in warnungen {
            if self.disasters.stufe(art) == Stufe::Normal || !self.countermeasure_needed(art) {
                self.politics.warnungen.retain(|a| *a != art);
                continue;
            }
            let v = Vorhaben::Gegenmassnahme(art);
            if self.recently(v, SPERRE_WARNUNG) {
                continue;
            }
            let g = art_groesse(art);
            let a = self.daily_spending();
            let erkannt = self
                .politics
                .rat
                .iter()
                .map(|m| (m.id, druck(g, m.glaubt(g, &lage), a)))
                .filter(|x| x.1 >= 1.0)
                .max_by(|x, y| x.1.total_cmp(&y.1));
            if let Some((von, _)) = erkannt {
                return Some((v, format!("Vorwarnung: {}", art.name()), von));
            }
        }
        // 3. Kennzahlen und Überzeugungen
        let mut best: Option<(f64, Vorhaben, u32)> = None;
        let opts: Vec<Vorhaben> = self
            .options()
            .into_iter()
            .filter(|v| !self.recently(*v, SPERRE_TAGE))
            .collect();
        for m in &self.politics.rat {
            let glaubt = |g: Groesse| m.glaubt(g, &lage);
            for v in &opts {
                let u = self.utility(&m.werte, &glaubt, *v);
                if u >= ANTRAG_AB && best.is_none_or(|b| u > b.0) {
                    best = Some((u, *v, m.id));
                }
            }
        }
        let (_, v, von) = best?;
        let m = self.politics.member(von)?;
        let g = v.groesse();
        let geglaubt = m.glaubt(g, &lage);
        let anlass = if druck(g, geglaubt, self.daily_spending()) >= 1.0 {
            format!("Kennzahl: {}", g.urteil(geglaubt, self.daily_spending()))
        } else {
            format!("Überzeugung ({})", m.richtung.name())
        };
        Some((v, anlass, von))
    }

    /// Begründungssatz mit der Information dahinter.
    fn reason(&self, m: &Mitglied, v: Vorhaben, ja: bool, gelogen: Option<f64>) -> String {
        let g = v.groesse();
        let a = self.daily_spending();
        let info = m.wissen.get(&g).copied().unwrap_or(Info {
            wert: m.glaubt(g, &self.politics.lage),
            quelle: Quelle::Statistikamt,
            t: self.sim_ms,
        });
        let wert = gelogen.unwrap_or(info.wert);
        let tage = ((self.sim_ms - info.t) / DAY).floor().max(0.0) as i64 + 1;
        let alter = if tage == 1 {
            "vor 1 Tag".to_string()
        } else {
            format!("vor {tage} Tagen")
        };
        let saldo = match (g, m.wissen.get(&Groesse::Saldo), gelogen) {
            (Groesse::Kasse, Some(i), None) => format!("; {}", Groesse::Saldo.text(i.wert)),
            _ => String::new(),
        };
        format!(
            "{}. Ich glaube, {} ({}, {alter}: {}{saldo}). {}",
            if ja { "Dafür" } else { "Dagegen" },
            g.urteil(wert, a),
            info.quelle.name(),
            g.text(wert),
            v.motiv(ja)
        )
    }

    /// Bestechung (Rückfrage 20, P8): Ein gieriger Besitzer bietet Geld gegen eine
    /// Stimme bei Steuererhöhung oder Umweltauflage.
    fn briber(&self, v: Vorhaben) -> Option<u32> {
        if !matches!(
            v,
            Vorhaben::SteuerEinkommen(5)
                | Vorhaben::SteuerUnternehmen(5)
                | Vorhaben::Umweltauflage(true)
        ) || !self.has_taxes()
        {
            return None;
        }
        self.residents
            .values()
            .filter(|r| {
                let gier = self.traits(r).gier;
                !self.politics.is_member(r.id) && (50..=100).contains(&gier)
            })
            .max_by(|a, b| a.einkommen.total_cmp(&b.einkommen).then(b.id.cmp(&a.id)))
            .filter(|r| r.einkommen > 0.0)
            .map(|r| r.id)
    }

    /// Abstimmung im Rat (P6), ab Hybrider Demokratie mit Bürgerentscheid.
    pub(crate) fn vote(&mut self, v: Vorhaben, anlass: String, von: u32) {
        let lage = self.politics.lage.clone();
        let wahr = self.measure_politics();
        let g = v.groesse();
        let briber = self.briber(v);
        let mut stimmen = Vec::new();
        let mut aufgeflogen = Vec::new();
        let rat = self.politics.rat.clone();
        for m in &rat {
            let glaubt = |x: Groesse| m.glaubt(x, &lage);
            let u = self.utility(&m.werte, &glaubt, v);
            let mut ja = u > 0.0 || m.id == von;
            let mut gelogen = None;
            let mut bestochen = false;
            if let (Some(b), true) = (briber, ja && m.id != von) {
                let t = self.residents.get(&m.id).map(|r| self.traits(r));
                if let Some(t) = t {
                    let (gier, treue) = (
                        f64::from(t.gier.min(100)),
                        f64::from(t.gesetzestreue.min(100)),
                    );
                    if gier >= 55.0
                        && gier > treue
                        && self.rng.chance(((gier - treue) / 60.0).min(0.8))
                    {
                        ja = false;
                        bestochen = true;
                        // gelogene Begründung: die Lage sei harmlos
                        gelogen = Some(match g {
                            Groesse::Kasse => self.daily_spending() * 20.0,
                            Groesse::Luft => 85.0,
                            _ => 0.0,
                        });
                        let entdeckt = 0.15
                            + 0.3 * self.police_coverage().min(1.0)
                            + if self.has_court() { 0.15 } else { 0.0 };
                        if self.rng.chance(entdeckt) {
                            aufgeflogen.push((m.id, b));
                        }
                    }
                }
            }
            let grund = self.reason(m, v, ja, gelogen);
            stimmen.push(Stimme {
                id: m.id,
                name: self.person_name(m.id),
                ja,
                grund,
                bestochen,
                aufgeflogen: aufgeflogen.iter().any(|x| x.0 == m.id),
            });
        }
        let ja = stimmen.iter().filter(|s| s.ja).count() as u32;
        let nein = stimmen.len() as u32 - ja;
        let n = ja + nein;
        let mut angenommen = passes(ja, n, v.gesetz());
        // Bürgerentscheid
        let mut buerger = None;
        if v.gross() && self.effect(Ziel::Abstimmung) > 0.0 {
            let glaubt = |x: Groesse| wahr.get(&x).copied().unwrap_or(0.0);
            let adults: Vec<Werte> = self
                .residents
                .values()
                .filter(|r| self.phase(r) >= Phase::Ausbildung)
                .map(|r| self.werte(r))
                .collect();
            let schritt = (adults.len() / BUERGER_STICHPROBE).max(1);
            let (mut bj, mut bn) = (0u32, 0u32);
            for w in adults.iter().step_by(schritt) {
                if self.utility(w, &glaubt, v) > 0.0 {
                    bj += 1;
                } else {
                    bn += 1;
                }
            }
            if bj + bn > 0 {
                angenommen = bj > bn;
                buerger = Some((bj, bn));
            }
        }
        self.politics.naechste_id += 1;
        let id = self.politics.naechste_id;
        let von_name = self.person_name(von);
        let grund_von = stimmen
            .iter()
            .find(|s| s.id == von)
            .map(|s| s.grund.clone())
            .unwrap_or_default();
        self.politics.antraege.push(Antrag {
            id,
            t: self.sim_ms,
            vorhaben: v,
            anlass,
            von,
            von_name: von_name.clone(),
            stimmen: stimmen.clone(),
            ja,
            nein,
            angenommen,
            buerger,
            echt: wahr[&g],
            ausgaben: self.daily_spending(),
            bilanz: None,
        });
        if self.politics.antraege.len() > ANTRAEGE_MAX {
            self.politics.antraege.remove(0);
        }
        let entscheid =
            buerger.map_or(String::new(), |(a, b)| format!(", Bürgerentscheid {a}:{b}"));
        let text = format!(
            "Stadtrat {} „{}“ ({ja}:{nein}{entscheid}). {von_name}: „{grund_von}“",
            if angenommen {
                "beschließt"
            } else {
                "lehnt ab:"
            },
            v.name()
        );
        self.push_entry(Kat::Politik, text, Some(von), self.rathaus());
        for s in &stimmen {
            let k = if s.ja == angenommen {
                "freuen"
            } else {
                "enttaeuscht"
            };
            self.show_emote(s.id, k, 6000.0);
        }
        if angenommen {
            let befuerworter: Vec<u32> = stimmen.iter().filter(|s| s.ja).map(|s| s.id).collect();
            self.apply(v, &befuerworter);
        }
        for (rid, b) in aufgeflogen {
            self.bribery_exposed(rid, b);
        }
    }

    /// Bestechung aufgeflogen: Rücktritt, Beliebtheit, Strafverfahren.
    fn bribery_exposed(&mut self, rid: u32, geber: u32) {
        let name = self.person_name(rid);
        let geber_name = self.person_name(geber);
        if let Some(m) = self.politics.rat.iter_mut().find(|m| m.id == rid) {
            m.ruecktritt = true;
            m.beliebtheit = (m.beliebtheit - 40.0).max(0.0);
        }
        self.push_entry(
            Kat::Politik,
            format!("Bestechung aufgeflogen: {name} hat Geld von {geber_name} angenommen, gelogen und tritt zurück"),
            Some(rid),
            None,
        );
        let d = self.home_district(rid).unwrap_or(0);
        self.crime.akten.entry(rid).or_default().taten += 1;
        self.crime.count(|c| {
            c.alle += 1;
            c.bekannt += 1;
            *c.je_art.entry(Delikt::Bestechung).or_default() += 1;
        });
        self.solve(rid, Delikt::Bestechung, d, false);
    }

    /// Beschluss umsetzen.
    pub(crate) fn apply(&mut self, v: Vorhaben, befuerworter: &[u32]) {
        let now = self.sim_ms;
        match v {
            Vorhaben::SteuerEinkommen(d) | Vorhaben::SteuerUnternehmen(d) => {
                let einkommen = matches!(v, Vorhaben::SteuerEinkommen(_));
                let satz = if einkommen {
                    &mut self.politics.steuer_einkommen
                } else {
                    &mut self.politics.steuer_unternehmen
                };
                *satz = stufe(*satz + f64::from(d) / 100.0);
                let neu = *satz;
                if d > 0 {
                    // P4: Glück sinkt nach Gier, Befürworter verlieren Beliebtheit
                    self.politics.steuer_frust_bis = now + STEUER_FRUST_TAGE * DAY;
                    for m in &mut self.politics.rat {
                        if befuerworter.contains(&m.id) {
                            m.beliebtheit -= 5.0;
                        }
                    }
                }
                self.push_news(
                    Kat::Politik,
                    format!(
                        "{} {} auf {} %",
                        if einkommen {
                            "Einkommensteuer"
                        } else {
                            "Unternehmensteuer"
                        },
                        if d > 0 { "steigt" } else { "sinkt" },
                        (neu * 100.0).round()
                    ),
                );
            }
            Vorhaben::Polizei => {
                self.politics.polizei_extra += 1;
                if let Some(bid) = self.build_public("polizei") {
                    self.push_entry(
                        Kat::Kriminalitaet,
                        "Neue Polizeiwache nach Ratsbeschluss".into(),
                        None,
                        Some(bid),
                    );
                }
            }
            Vorhaben::Strafmass(d) => {
                self.politics.strafmass = (i16::from(self.politics.strafmass) + i16::from(d))
                    .clamp(0, i16::from(STRAFMASS_MAX))
                    as u8;
            }
            Vorhaben::Umweltauflage(an) => self.politics.umweltauflage = an,
            Vorhaben::Gegenmassnahme(art) => {
                self.build_countermeasure(art);
                self.politics.warnungen.retain(|a| *a != art);
            }
            Vorhaben::Stadtfest => {
                self.politics.fest_bis = now + FEST_TAGE * DAY;
                self.economy.bau.kosten +=
                    FEST_KOSTEN_JE_EW * self.residents.len() as f64 * self.economy.preisniveau;
                if let Some(rh) = self.rathaus() {
                    self.building_emote(rh, "freuen", 8000.0);
                }
            }
        }
    }

    /// Bilanz nach 5 Tagen; je weniger stur, desto stärker lernt ein Mitglied.
    pub(crate) fn evaluate_decisions(&mut self) {
        let heute = self.day_index();
        let wahr = self.measure_politics();
        let a = self.daily_spending();
        // (Vorhaben, Stimmen je Mitglied, Urteil −1/0/+1)
        type Lernen = (Vorhaben, Vec<(u32, bool)>, f64);
        let mut lernen: Vec<Lernen> = Vec::new();
        let mut meldungen = Vec::new();
        for ant in &mut self.politics.antraege {
            if ant.bilanz.is_some()
                || !ant.angenommen
                || heute - self.cal.day_index(ant.t) < LERNEN_TAGE
            {
                continue;
            }
            let g = ant.vorhaben.groesse();
            let jetzt = wahr[&g];
            let diff = (jetzt - ant.echt) * g.gut();
            let urteil = if diff > g.spuerbar(a) {
                1.0
            } else if diff < -g.spuerbar(a) {
                -1.0
            } else {
                0.0
            };
            let text = format!(
                "Bilanz „{}“ nach {LERNEN_TAGE} Tagen: {} → {}, {}",
                ant.vorhaben.name(),
                g.text(ant.echt),
                g.text(jetzt),
                match urteil {
                    x if x > 0.0 => "besser",
                    x if x < 0.0 => "schlechter",
                    _ => "kaum verändert",
                }
            );
            ant.bilanz = Some(text.clone());
            meldungen.push(text);
            lernen.push((
                ant.vorhaben,
                ant.stimmen.iter().map(|s| (s.id, s.ja)).collect(),
                urteil,
            ));
        }
        for (v, stimmen, urteil) in lernen {
            if urteil == 0.0 {
                continue;
            }
            let i = v.wert_index();
            for m in &mut self.politics.rat {
                let Some((_, ja)) = stimmen.iter().find(|s| s.0 == m.id) else {
                    continue;
                };
                let staerke = 6.0 * (1.0 - f64::from(m.werte.sturheit) / 100.0);
                let delta = match (urteil > 0.0, *ja) {
                    (true, true) => staerke,
                    (true, false) => staerke / 2.0,
                    (false, true) => -staerke,
                    (false, false) => 0.0,
                };
                m.werte.shift(i, delta);
                m.richtung = m.werte.richtung();
            }
        }
        for text in meldungen {
            self.push_news(Kat::Politik, text);
        }
    }

    /// Gedankenblasen: Was beschäftigt die Ratsmitglieder?
    pub(crate) fn update_thoughts(&mut self) {
        let a = self.daily_spending();
        let lage = self.politics.lage.clone();
        let mut emotes = Vec::new();
        for m in &mut self.politics.rat {
            let w = m.werte.arr();
            let gewicht = |g: Groesse| match g {
                Groesse::Kasse | Groesse::Saldo => w[0],
                Groesse::Kriminalitaet => w[1],
                Groesse::Luft => w[2],
                Groesse::Glueck | Groesse::Arbeitslosigkeit => w[3].max(w[4]),
                _ => w[1],
            };
            let sorge = GROESSEN
                .iter()
                .map(|g| (*g, druck(*g, m.glaubt(*g, &lage), a) * gewicht(*g)))
                .max_by(|x, y| x.1.total_cmp(&y.1));
            m.gedanke = match sorge {
                Some((g, s)) if s >= 0.3 => {
                    let t = g.urteil(m.glaubt(g, &lage), a);
                    emotes.push(m.id);
                    let mut c = t.chars();
                    c.next()
                        .map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
                }
                _ => "Die Stadt ist auf gutem Weg".into(),
            };
        }
        for id in emotes {
            self.show_emote(id, "fragend", 5000.0);
        }
    }

    /// Tagesablauf der Politik (nach Wirtschaft, Katastrophen und Kriminalität).
    pub(crate) fn politics_day(&mut self) {
        if self.politics.rat.is_empty() && self.seats() == 0 {
            self.politics.lage = self.measure_politics();
            return;
        }
        if self.politics.lage.is_empty() {
            self.politics.lage = self.measure_politics();
        }
        self.check_council();
        if self.day_index() >= self.politics.naechste_wahl {
            self.hold_election(true);
        }
        self.update_knowledge(false);
        self.update_popularity();
        self.budget_day();
        self.evaluate_decisions();
        if let Some((v, anlass, von)) = self.propose() {
            self.vote(v, anlass, von);
        }
        self.update_thoughts();
        // Wissen von morgen beruht auf heute
        self.politics.lage = self.measure_politics();
    }

    /// Vorwarnung: Gibt es einen Rat, entscheidet er (und kann sie übersehen).
    pub(crate) fn politics_decides(&mut self, art: Art) -> bool {
        if !self.countermeasure_needed(art) {
            return false;
        }
        // Anarchie: die Versammlung entscheidet (anarchy_day)
        if self.politics.rat.is_empty() && self.economy.system != System::Anarchie {
            return false;
        }
        if !self.politics.warnungen.contains(&art) {
            self.politics.warnungen.push(art);
        }
        true
    }

    /// Protest wegen frischer Kürzung oder sehr hoher Steuern.
    pub(crate) fn pending_protest_topic(&self) -> Option<Thema> {
        let tag = self.day_index();
        if self.politics.kuerzung > 0 && tag - self.politics.kuerzung_tag <= 2 {
            Some(Thema::Kasse)
        } else if self.has_taxes() && self.politics.steuer_einkommen >= 0.4 {
            Some(Thema::Steuern)
        } else {
            None
        }
    }

    // ------------------------------------------------------------------ Anzeige
    /// Rathaus-Reiter „Politik“: Rat, Wissen mit echtem Wert, Anträge mit Stimmen.
    pub fn politics_view(&self) -> Value {
        let p = &self.politics;
        let a = self.daily_spending();
        let wahr = self.measure_politics();
        let now = self.sim_ms;
        let rat: Vec<Value> = p
            .rat
            .iter()
            .map(|m| {
                let r = self.residents.get(&m.id);
                let wissen: Vec<Value> = GROESSEN
                    .iter()
                    .filter_map(|g| {
                        let i = m.wissen.get(g)?;
                        Some(json!({
                            "groesse": g, "name": g.name(),
                            "text": g.text(i.wert), "urteil": g.urteil(i.wert, a),
                            "quelle": i.quelle.name(), "glaubwuerdigkeit": i.quelle.glaubwuerdigkeit(),
                            "alterTage": ((now - i.t) / DAY).floor().max(0.0) as i64 + 1,
                            "echt": g.text(wahr[g]),
                        }))
                    })
                    .collect();
                json!({
                    "id": m.id,
                    "name": self.person_name(m.id),
                    "rolle": if m.buergermeister {
                        if r.is_some_and(|r| r.w) { "Bürgermeisterin" } else { "Bürgermeister" }
                    } else { "Ratsmitglied" },
                    "richtung": m.richtung.name(),
                    "beliebtheit": m.beliebtheit.round(),
                    "stimmen": m.stimmen,
                    "seitTag": self.cal.day_index(m.seit) + 1,
                    "werte": WERTE_NAMEN.iter().zip(m.werte.arr()).map(|(n, v)| json!({"name": n, "wert": (v * 100.0).round()})).collect::<Vec<_>>(),
                    "sturheit": m.werte.sturheit,
                    "fehlerProzent": (self.knowledge_error(m.id) * 100.0).round(),
                    "gedanke": m.gedanke,
                    "wissen": wissen,
                })
            })
            .collect();
        let antraege: Vec<Value> = p
            .antraege
            .iter()
            .rev()
            .take(25)
            .map(|x| {
                let g = x.vorhaben.groesse();
                let h = self.cal.hod(x.t);
                json!({
                    "id": x.id,
                    "tag": self.cal.day_index(x.t) + 1,
                    "uhr": format!("{:02}:{:02}", h.floor() as i64, (h.fract() * 60.0).floor() as i64),
                    "vorhaben": x.vorhaben.name(),
                    "gesetz": x.vorhaben.gesetz(),
                    "anlass": x.anlass,
                    "von": x.von, "vonName": x.von_name,
                    "angenommen": x.angenommen, "ja": x.ja, "nein": x.nein,
                    "mehrheit": if x.vorhaben.gesetz() { "zwei Drittel" } else { "einfache Mehrheit" },
                    "buerger": x.buerger.map(|(j, n)| json!({"ja": j, "nein": n})),
                    "echt": g.text(x.echt),
                    "bilanz": x.bilanz,
                    "stimmen": x.stimmen.iter().map(|s| json!({
                        "id": s.id, "name": s.name, "ja": s.ja, "grund": s.grund,
                        "bestochen": s.bestochen && s.aufgeflogen,
                    })).collect::<Vec<_>>(),
                })
            })
            .collect();
        let mut richtungen: BTreeMap<&str, u32> =
            RICHTUNGEN.iter().map(|r| (r.name(), 0)).collect();
        for r in self.residents.values() {
            if self.phase(r) >= Phase::Ausbildung {
                *richtungen
                    .entry(self.werte(r).richtung().name())
                    .or_default() += 1;
            }
        }
        const KUERZUNG: [&str; 4] = [
            "keine",
            "Forschung",
            "Forschung, Kultur",
            "Forschung, Kultur, Krankenhaus",
        ];
        json!({
            "aktiv": !p.rat.is_empty(),
            "sitze": self.seats(),
            "abEinwohner": RAT_AB,
            "rat": rat,
            "naechsteWahl": p.naechste_wahl + 1,
            "wahlen": p.wahlen,
            "letzteWahl": p.letzte_wahl.as_ref().map(|w| json!({
                "tag": w.tag + 1, "art": w.art, "waehler": w.waehler,
                "ergebnis": w.ergebnis.iter().map(|(id, n, r, s, g)| json!({"id": id, "name": n, "richtung": r.name(), "stimmen": s, "gewaehlt": g})).collect::<Vec<_>>(),
            })),
            "steuern": if self.has_taxes() { json!({
                "einkommen": (p.steuer_einkommen * 100.0).round(),
                "unternehmen": if self.economy.system == System::Kapitalismus { Some((p.steuer_unternehmen * 100.0).round()) } else { None },
            }) } else { Value::Null },
            "gesetze": {
                "strafmass": p.strafmass,
                "umweltauflage": p.umweltauflage,
                "polizeiExtra": p.polizei_extra,
            },
            "kuerzung": { "stufe": p.kuerzung, "bereiche": KUERZUNG[usize::from(p.kuerzung.min(3))] },
            "kasse": Groesse::Kasse.text(self.economy.kasse),
            "kreditGrenze": Groesse::Kasse.text(-KREDIT_TAGE * a),
            "warnungen": p.warnungen.iter().map(|w| w.name()).collect::<Vec<_>>(),
            "buergerentscheid": self.effect(Ziel::Abstimmung) > 0.0,
            "quellen": {
                "medien": self.research.has("K5"),
                "sozialeMedien": self.effect(Ziel::SozialeMedien) > 0.0,
            },
            "richtungen": richtungen,
            "antraege": antraege,
            "anarchie": self.anarchy_view(),
        })
    }

    /// Kurzfassung für Statistik und Export
    pub fn politics_summary(&self) -> Value {
        let p = &self.politics;
        let bm = p.rat.iter().find(|m| m.buergermeister);
        json!({
            "sitze": p.rat.len(),
            "buergermeister": bm.map(|m| self.person_name(m.id)),
            "richtung": bm.map(|m| m.richtung.name()),
            "steuerEinkommen": if self.has_taxes() { Some((p.steuer_einkommen * 100.0).round()) } else { None },
            "steuerUnternehmen": if self.economy.system == System::Kapitalismus { Some((p.steuer_unternehmen * 100.0).round()) } else { None },
            "strafmass": p.strafmass,
            "umweltauflage": p.umweltauflage,
            "kuerzung": p.kuerzung,
            "naechsteWahl": p.naechste_wahl + 1,
            "antraege": p.naechste_id,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::testutil::{cfg, learn, quiet_sim, sim};

    /// Stadt mit `n` jungen Erwachsenen im gewählten System
    fn town(seed: u32, n: usize, sys: System) -> Simulation {
        let mut c = cfg(seed);
        c.wirtschaft = sys;
        let mut s = quiet_sim(c);
        s.create_with(|s| {
            for _ in 0..n {
                s.spawn_resident(0.0);
            }
        });
        s
    }

    fn werte_all(v: u8) -> Werte {
        Werte {
            sparsamkeit: v,
            sicherheit: v,
            umwelt: v,
            gemeinschaft: v,
            wachstum: v,
            sturheit: 0,
        }
    }

    /// Alle Mitglieder glauben denselben Wert (Statistikamt, heute)
    fn believe(s: &mut Simulation, g: Groesse, wert: f64) {
        let t = s.sim_ms;
        for m in &mut s.politics.rat {
            m.wissen.insert(
                g,
                Info {
                    wert,
                    quelle: Quelle::Statistikamt,
                    t,
                },
            );
        }
    }

    fn set_werte(s: &mut Simulation, w: Werte) {
        for m in &mut s.politics.rat {
            m.werte = w;
            m.richtung = w.richtung();
        }
    }

    mod werte_richtung {
        use super::*;

        #[test]
        fn environment_lovers_lean_to_environment() {
            let w = Werte {
                umwelt: 90,
                ..werte_all(30)
            };
            assert_eq!(w.richtung(), Richtung::Umwelt);
        }

        #[test]
        fn safety_and_thrift_mean_order() {
            let w = Werte {
                sicherheit: 90,
                sparsamkeit: 80,
                ..werte_all(40)
            };
            assert_eq!(w.richtung(), Richtung::Ordnung);
        }
    }

    mod werte_distance {
        use super::*;

        #[test]
        fn equal_values_have_no_distance() {
            assert_eq!(werte_all(40).distance(&werte_all(40)), 0.0);
        }

        #[test]
        fn opposite_values_are_a_hundred_apart() {
            assert!((werte_all(0).distance(&werte_all(100)) - 100.0).abs() < 1e-9);
        }
    }

    mod werte_shift {
        use super::*;

        #[test]
        fn shifts_one_value_only() {
            let mut w = werte_all(50);
            w.shift(2, 10.0);
            assert_eq!(w.umwelt, 60);
            assert_eq!(w.sparsamkeit, 50);
        }

        #[test]
        fn stays_within_bounds() {
            let mut w = werte_all(95);
            w.shift(0, 20.0);
            assert_eq!(w.sparsamkeit, 100);
            w.shift(0, -150.0);
            assert_eq!(w.sparsamkeit, 0);
        }
    }

    mod druck_fn {
        use super::*;

        #[test]
        fn empty_cash_is_urgent_and_full_cash_is_not() {
            assert!(druck(Groesse::Kasse, -1000.0, 1000.0) > 1.0);
            assert_eq!(druck(Groesse::Kasse, 50_000.0, 1000.0), -1.0);
        }

        #[test]
        fn crime_and_air_turn_urgent_past_their_marks() {
            assert!(druck(Groesse::Kriminalitaet, 20.0, 1.0) >= 1.0);
            assert!(druck(Groesse::Kriminalitaet, 2.0, 1.0) < 0.0);
            assert!(druck(Groesse::Luft, 40.0, 1.0) > 1.0);
            assert!(druck(Groesse::Luft, 90.0, 1.0) < 0.0);
        }
    }

    mod tausender_fn {
        use super::*;

        #[test]
        fn groups_thousands_with_dots() {
            assert_eq!(tausender(1_234_567.0), "1.234.567");
            assert_eq!(tausender(999.0), "999");
        }

        #[test]
        fn uses_a_real_minus() {
            assert_eq!(tausender(-2000.0), "−2.000");
            assert_eq!(tausender(0.2), "0");
        }
    }

    mod passes_fn {
        use super::*;

        #[test]
        fn simple_majority_needs_more_than_half() {
            assert!(passes(4, 7, false));
            assert!(!passes(3, 7, false));
            assert!(!passes(2, 4, false));
        }

        #[test]
        fn laws_need_two_thirds() {
            assert!(!passes(4, 7, true));
            assert!(passes(5, 7, true));
            assert!(passes(2, 3, true));
        }
    }

    mod werte {
        use super::*;

        #[test]
        fn derived_values_are_stable_and_need_no_randomness() {
            let s = sim(3);
            let r = s.residents.values().next().unwrap().clone();
            let before = s.rng.clone();
            assert_eq!(s.werte(&r), s.werte(&r));
            assert_eq!(s.rng, before);
        }

        #[test]
        fn stored_values_win() {
            let s = sim(3);
            let mut r = s.residents.values().next().unwrap().clone();
            let w = werte_all(77);
            r.eig.as_mut().unwrap().werte = Some(w);
            assert_eq!(s.werte(&r), w);
        }
    }

    mod inherit_werte {
        use super::*;

        #[test]
        fn children_take_after_their_parents() {
            let s = sim(4);
            let ids: Vec<u32> = s.residents.keys().copied().collect();
            let mut a = s.residents[&ids[0]].clone();
            let mut b = s.residents[&ids[1]].clone();
            a.eig.as_mut().unwrap().werte = Some(werte_all(100));
            b.eig.as_mut().unwrap().werte = Some(werte_all(100));
            let mut hoch = 0;
            for k in 0..50 {
                let mut kind = s.residents[&ids[2]].clone();
                kind.id = 1000 + k;
                if s.inherit_werte(&kind, &a, &b).sparsamkeit >= 85 {
                    hoch += 1;
                }
            }
            assert!(hoch >= 30, "nur {hoch} von 50 ähneln den Eltern");
        }

        #[test]
        fn births_store_the_inherited_values() {
            let mut s = sim(5);
            let ids: Vec<u32> = s.residents.keys().copied().collect();
            let kid = s.birth(ids[0], ids[1]).unwrap();
            assert!(s.residents[&kid].eig.unwrap().werte.is_some());
        }
    }

    mod seats {
        use super::*;

        #[test]
        fn villages_have_no_council() {
            assert_eq!(sim(1).seats(), 0);
            assert!(sim(1).politics.rat.is_empty());
        }

        #[test]
        fn small_towns_have_three_seats() {
            let s = town(2, 30, System::Kapitalismus);
            assert_eq!(s.seats(), SITZE_KLEIN);
            assert_eq!(s.politics.rat.len(), SITZE_KLEIN);
        }
    }

    mod hold_election {
        use super::*;

        #[test]
        fn free_vote_elects_a_mayor_who_works_in_the_town_hall() {
            let s = town(6, 30, System::Kapitalismus);
            let wahl = s.politics.letzte_wahl.clone().unwrap();
            assert_eq!(wahl.art, "frei");
            assert!(wahl.waehler >= 30);
            assert_eq!(
                s.politics.rat.iter().filter(|m| m.buergermeister).count(),
                1
            );
            let rh = s.rathaus().unwrap();
            for m in &s.politics.rat {
                let r = &s.residents[&m.id];
                assert_eq!(r.job, Some(rh));
                assert!(r
                    .beruf
                    .as_deref()
                    .unwrap()
                    .starts_with(if m.buergermeister {
                        "Bürgermeister"
                    } else {
                        "Ratsmitglied"
                    }));
            }
        }

        #[test]
        fn communism_picks_the_most_social_people() {
            let s = town(7, 30, System::Kommunismus);
            assert_eq!(
                s.politics.letzte_wahl.as_ref().unwrap().art,
                "Sozialbedürfnis"
            );
            let mittel = |ids: Vec<u32>| {
                ids.iter()
                    .map(|id| f64::from(s.traits(&s.residents[id]).sozial))
                    .sum::<f64>()
                    / ids.len() as f64
            };
            let rat = mittel(s.politics.rat.iter().map(|m| m.id).collect());
            let alle = mittel(s.residents.keys().copied().collect());
            assert!(rat > alle + 10.0, "Rat {rat}, alle {alle}");
        }

        #[test]
        fn planned_economy_keeps_appointed_members() {
            let mut s = town(8, 30, System::Planwirtschaft);
            assert_eq!(s.politics.letzte_wahl.as_ref().unwrap().art, "Ernennung");
            let vorher: Vec<u32> = s.politics.rat.iter().map(|m| m.id).collect();
            s.hold_election(true);
            let nachher: Vec<u32> = s.politics.rat.iter().map(|m| m.id).collect();
            assert_eq!(vorher, nachher);
            assert_eq!(s.politics.wahlen, 2);
        }
    }

    mod check_council {
        use super::*;

        #[test]
        fn death_brings_a_by_election() {
            let mut s = town(9, 30, System::Kapitalismus);
            let tot = s.politics.rat[0].id;
            s.remove_resident(tot, true);
            s.check_council();
            assert_eq!(s.politics.rat.len(), SITZE_KLEIN);
            assert!(!s.is_member(tot));
            assert!(s.news.iter().any(|n| n.text.starts_with("Nachwahl")));
        }

        #[test]
        fn unpopular_members_are_voted_out() {
            let mut s = town(10, 30, System::Kapitalismus);
            let id = s.politics.rat[1].id;
            s.politics.rat[1].beliebtheit = 10.0;
            s.check_council();
            assert!(!s.is_member(id));
            assert_eq!(s.politics.rat.len(), SITZE_KLEIN);
            assert!(s.news.iter().any(|n| n.text.contains("abgewählt")));
            assert_eq!(s.residents[&id].job, None);
        }
    }

    mod knowledge_error {
        use super::*;

        #[test]
        fn empty_town_hall_and_low_skills_mean_large_errors() {
            let mut s = town(11, 30, System::Kapitalismus);
            let id = s.politics.rat[0].id;
            let rh = s.rathaus().unwrap();
            let rat: Vec<u32> = s.politics.rat.iter().map(|m| m.id).collect();
            s.buildings.get_mut(&rh).unwrap().arbeiter = rat;
            s.set_resident(id, |r| {
                r.studium = false;
                r.eig.as_mut().unwrap().begabung = 0;
            });
            assert!((s.knowledge_error(id) - 0.30).abs() < 1e-9);
        }

        #[test]
        fn full_staff_and_studies_mean_small_errors() {
            let mut s = town(12, 30, System::Kapitalismus);
            let id = s.politics.rat[0].id;
            let rh = s.rathaus().unwrap();
            s.buildings
                .get_mut(&rh)
                .unwrap()
                .arbeiter
                .extend(9000..9008);
            s.set_resident(id, |r| {
                r.studium = true;
                r.eig.as_mut().unwrap().begabung = 90;
            });
            assert!((s.knowledge_error(id) - 0.05).abs() < 1e-9);
        }
    }

    mod sources_for {
        use super::*;

        #[test]
        fn statistics_office_is_always_there() {
            let s = town(13, 30, System::Kapitalismus);
            let id = s.politics.rat[0].id;
            let q = s.sources_for(Groesse::Kasse, id);
            assert_eq!(q[0].0, Quelle::Statistikamt);
            assert!(!q.iter().any(|x| x.0 == Quelle::Medien));
            assert!(s
                .sources_for(Groesse::Kriminalitaet, id)
                .iter()
                .any(|x| x.0 == Quelle::Beschwerden));
        }

        #[test]
        fn broadcasting_and_social_media_add_sources() {
            let mut s = town(14, 30, System::Kapitalismus);
            learn(&mut s, &["K5", "S7"]);
            let id = s.politics.rat[0].id;
            let q: Vec<Quelle> = s
                .sources_for(Groesse::Kriminalitaet, id)
                .into_iter()
                .map(|x| x.0)
                .collect();
            assert!(q.contains(&Quelle::Medien));
            assert!(q.contains(&Quelle::SozialeMedien));
        }
    }

    mod perceive {
        use super::*;

        #[test]
        fn statistics_without_error_is_exact() {
            let mut s = town(15, 30, System::Kapitalismus);
            s.politics.lage.insert(Groesse::Glueck, 63.0);
            let id = s.politics.rat[0].id;
            assert_eq!(
                s.perceive(Groesse::Glueck, Quelle::Statistikamt, id, 0.0),
                63.0
            );
        }

        #[test]
        fn media_exaggerate_crime_and_rumours_scatter() {
            let mut s = town(16, 30, System::Kapitalismus);
            s.politics.lage.insert(Groesse::Kriminalitaet, 20.0);
            let id = s.politics.rat[0].id;
            for _ in 0..20 {
                let m = s.perceive(Groesse::Kriminalitaet, Quelle::Medien, id, 0.1);
                assert!((27.0..=33.0).contains(&m), "{m}");
                let g = s.perceive(Groesse::Kriminalitaet, Quelle::SozialeMedien, id, 0.1);
                assert!((10.0..=30.0).contains(&g), "{g}");
            }
        }
    }

    mod update_knowledge {
        use super::*;

        #[test]
        fn everything_is_known_after_a_full_update() {
            let mut s = town(17, 30, System::Kapitalismus);
            for m in &mut s.politics.rat {
                m.wissen.clear();
            }
            s.update_knowledge(true);
            for m in &s.politics.rat {
                assert_eq!(m.wissen.len(), GROESSEN.len());
            }
        }

        #[test]
        fn beliefs_stay_close_to_the_truth() {
            let mut s = town(18, 30, System::Kapitalismus);
            s.politics.lage.insert(Groesse::Luft, 80.0);
            s.update_knowledge(true);
            for m in &s.politics.rat {
                let v = m.wissen[&Groesse::Luft].wert;
                assert!((50.0..=100.0).contains(&v), "{v}");
            }
        }
    }

    mod update_popularity {
        use super::*;

        #[test]
        fn happy_voters_raise_popularity() {
            let mut s = town(19, 30, System::Kapitalismus);
            for r in s.residents.values_mut() {
                r.glueck = 95.0;
            }
            let vorher = s.politics.rat[0].beliebtheit;
            s.update_popularity();
            assert!(s.politics.rat[0].beliebtheit > vorher || vorher >= 95.0);
        }

        #[test]
        fn unhappy_voters_lower_it() {
            let mut s = town(20, 30, System::Kapitalismus);
            for r in s.residents.values_mut() {
                r.glueck = 5.0;
            }
            let vorher = s.politics.rat[0].beliebtheit;
            s.update_popularity();
            assert!(s.politics.rat[0].beliebtheit < vorher);
        }
    }

    mod budget_day {
        use super::*;

        #[test]
        fn exhausted_credit_brings_cuts() {
            let mut s = town(21, 30, System::Kapitalismus);
            s.economy.kennzahlen.ausgaben = 1000.0;
            s.economy.kasse = -20_000.0;
            s.budget_day();
            assert_eq!(s.politics.kuerzung, 1);
            assert_eq!(s.cut_research_factor(), 0.5);
            assert!(s
                .news
                .iter()
                .any(|n| n.text.contains("Kürzung bei Forschung")));
        }

        #[test]
        fn recovered_cash_lifts_the_cut_but_not_at_once() {
            let mut s = town(22, 30, System::Kapitalismus);
            s.politics.kuerzung = 1;
            s.politics.kuerzung_tag = 5;
            s.economy.kasse = 5000.0;
            s.sim_ms = 6.0 * DAY;
            s.budget_day();
            assert_eq!(s.politics.kuerzung, 1);
            s.sim_ms = 9.0 * DAY;
            s.budget_day();
            assert_eq!(s.politics.kuerzung, 0);
        }
    }

    mod utility {
        use super::*;

        #[test]
        fn thrifty_members_want_taxes_when_cash_runs_out() {
            let mut s = town(23, 30, System::Kapitalismus);
            s.economy.kennzahlen.ausgaben = 1000.0;
            let sparsam = Werte {
                sparsamkeit: 90,
                wachstum: 10,
                ..werte_all(50)
            };
            let leer = |g: Groesse| match g {
                Groesse::Kasse => -5000.0,
                Groesse::Saldo => -500.0,
                _ => 0.0,
            };
            assert!(s.utility(&sparsam, &leer, Vorhaben::SteuerEinkommen(5)) > ANTRAG_AB);
            s.politics.steuer_einkommen = 0.3;
            let voll = |g: Groesse| if g == Groesse::Kasse { 50_000.0 } else { 0.0 };
            let wachstum = Werte {
                sparsamkeit: 20,
                wachstum: 90,
                ..werte_all(50)
            };
            assert!(s.utility(&wachstum, &voll, Vorhaben::SteuerEinkommen(5)) < 0.0);
            assert!(s.utility(&wachstum, &voll, Vorhaben::SteuerEinkommen(-5)) > ANTRAG_AB);
        }

        #[test]
        fn countermeasures_depend_on_the_believed_threat() {
            let s = town(24, 30, System::Kapitalismus);
            let w = werte_all(50);
            let knapp = |g: Groesse| match g {
                Groesse::Vorrat => 0.5,
                Groesse::Kasse => 1e6,
                _ => 0.0,
            };
            let genug = |g: Groesse| match g {
                Groesse::Vorrat => 8.0,
                Groesse::Kasse => 1e6,
                _ => 0.0,
            };
            let v = Vorhaben::Gegenmassnahme(Art::Hungersnot);
            assert!(s.utility(&w, &knapp, v) > 0.0);
            assert!(s.utility(&w, &genug, v) < 0.0);
        }
    }

    mod propose {
        use super::*;

        #[test]
        fn protest_makes_a_motion_mandatory() {
            let mut s = town(25, 30, System::Kapitalismus);
            s.crime.protest = Some((Thema::Kriminalitaet, s.day_index()));
            let (v, anlass, von) = s.propose().unwrap();
            assert_eq!(v, Vorhaben::Polizei);
            assert!(anlass.contains("Protest"));
            assert!(s.politics.member(von).unwrap().buergermeister);
            // derselbe Protest gilt als beantwortet
            assert_ne!(s.propose().map(|x| x.1).unwrap_or_default(), anlass);
        }

        #[test]
        fn warning_is_noticed_only_if_someone_believes_it() {
            let mut s = town(26, 30, System::Kapitalismus);
            s.disasters.lagen.insert(
                Art::Hungersnot,
                crate::sim::disaster::Lage {
                    stufe: Stufe::Vorwarnung,
                    ..Default::default()
                },
            );
            // genug Lager fehlen, damit die Gegenmaßnahme nötig ist
            assert!(s.countermeasure_needed(Art::Hungersnot) || s.food_stores() == 0);
            s.politics.warnungen.push(Art::Hungersnot);
            set_werte(&mut s, werte_all(50));
            believe(&mut s, Groesse::Vorrat, 9.0);
            let v = s.propose().map(|x| x.0);
            assert_ne!(v, Some(Vorhaben::Gegenmassnahme(Art::Hungersnot)));
            if s.countermeasure_needed(Art::Hungersnot) {
                believe(&mut s, Groesse::Vorrat, 0.5);
                let (v, anlass, _) = s.propose().unwrap();
                assert_eq!(v, Vorhaben::Gegenmassnahme(Art::Hungersnot));
                assert!(anlass.contains("Vorwarnung"));
            }
        }
    }

    mod vote {
        use super::*;

        #[test]
        fn united_council_passes_a_law() {
            let mut s = town(27, 30, System::Kapitalismus);
            set_werte(
                &mut s,
                Werte {
                    umwelt: 100,
                    wachstum: 0,
                    ..werte_all(50)
                },
            );
            believe(&mut s, Groesse::Luft, 30.0);
            let von = s.politics.rat[0].id;
            s.vote(Vorhaben::Umweltauflage(true), "Test".into(), von);
            let a = s.politics.antraege.last().unwrap();
            assert!(a.angenommen);
            assert_eq!(a.ja, SITZE_KLEIN as u32);
            assert!(s.politics.umweltauflage);
            assert_eq!(s.regulation_emission_factor(), 0.8);
            assert!(a.stimmen.iter().all(|x| x.grund.contains("Luft")));
        }

        #[test]
        fn opponents_reject_with_their_reason() {
            let mut s = town(28, 30, System::Kapitalismus);
            set_werte(
                &mut s,
                Werte {
                    gemeinschaft: 0,
                    sparsamkeit: 100,
                    ..werte_all(50)
                },
            );
            believe(&mut s, Groesse::Glueck, 70.0);
            believe(&mut s, Groesse::Kasse, -100.0);
            let von = s.politics.rat[0].id;
            s.vote(Vorhaben::Stadtfest, "Test".into(), von);
            let a = s.politics.antraege.last().unwrap();
            assert!(!a.angenommen);
            assert_eq!(a.ja, 1);
            let gegen = a.stimmen.iter().find(|x| !x.ja).unwrap();
            assert!(gegen
                .grund
                .starts_with("Dagegen. Ich glaube, die Leute sind zufrieden"));
            assert!(s.politics.fest_bis <= s.sim_ms);
        }

        #[test]
        fn greedy_members_take_bribes_and_lie() {
            let mut s = town(29, 30, System::Kapitalismus);
            for m in s.politics.rat.iter().map(|m| m.id).collect::<Vec<_>>() {
                s.set_resident(m, |r| {
                    let e = r.eig.as_mut().unwrap();
                    e.gier = 100;
                    e.gesetzestreue = 30;
                });
            }
            let reich = s
                .residents
                .keys()
                .copied()
                .find(|id| !s.is_member(*id))
                .unwrap();
            s.set_resident(reich, |r| {
                r.einkommen = 5000.0;
                r.eig.as_mut().unwrap().gier = 90;
            });
            s.economy.kennzahlen.ausgaben = 1000.0;
            set_werte(
                &mut s,
                Werte {
                    sparsamkeit: 100,
                    wachstum: 0,
                    ..werte_all(50)
                },
            );
            believe(&mut s, Groesse::Kasse, -8000.0);
            let von = s.politics.rat[0].id;
            let mut bestochen = 0;
            for _ in 0..10 {
                s.vote(Vorhaben::SteuerEinkommen(5), "Test".into(), von);
                let a = s.politics.antraege.last().unwrap();
                for x in a.stimmen.iter().filter(|x| x.bestochen) {
                    assert!(!x.ja);
                    assert!(x.grund.contains("die Kasse ist voll"));
                    bestochen += 1;
                }
                for m in &mut s.politics.rat {
                    m.ruecktritt = false;
                }
            }
            assert!(bestochen > 0);
        }
    }

    mod apply {
        use super::*;

        #[test]
        fn tax_raise_angers_greedy_people_and_costs_supporters() {
            let mut s = town(30, 30, System::Kapitalismus);
            let id = s.politics.rat[0].id;
            let b = s.politics.rat[0].beliebtheit;
            s.apply(Vorhaben::SteuerEinkommen(5), &[id]);
            assert!((s.income_tax() - 0.15).abs() < 1e-9);
            assert_eq!(s.politics.rat[0].beliebtheit, b - 5.0);
            let r = s
                .residents
                .values()
                .find(|r| s.traits(r).gier > 50)
                .unwrap()
                .clone();
            assert!(s.politics_happiness(&r) < 0.0);
        }

        #[test]
        fn more_police_builds_a_station() {
            let mut s = town(31, 30, System::Kapitalismus);
            let vorher = s.count_key("polizei");
            s.apply(Vorhaben::Polizei, &[]);
            assert_eq!(s.politics.polizei_extra, 1);
            assert_eq!(s.count_key("polizei"), vorher + 1);
            assert_eq!(s.police_cap(), 1.25);
        }

        #[test]
        fn taxes_stay_within_steps_and_limits() {
            let mut s = town(32, 30, System::Grundeinkommen);
            s.politics.steuer_einkommen = 0.58;
            s.apply(Vorhaben::SteuerEinkommen(5), &[]);
            assert!((s.income_tax() - STEUER_MAX).abs() < 1e-9);
            s.politics.steuer_einkommen = 0.02;
            s.apply(Vorhaben::SteuerEinkommen(-5), &[]);
            assert_eq!(s.income_tax(), 0.0);
        }
    }

    mod evaluate_decisions {
        use super::*;

        fn decided(s: &mut Simulation) {
            let von = s.politics.rat[0].id;
            set_werte(
                s,
                Werte {
                    gemeinschaft: 100,
                    sparsamkeit: 0,
                    ..werte_all(50)
                },
            );
            believe(s, Groesse::Glueck, 30.0);
            s.vote(Vorhaben::Stadtfest, "Test".into(), von);
            s.politics.antraege.last_mut().unwrap().echt = 40.0;
        }

        #[test]
        fn waits_five_days() {
            let mut s = town(33, 30, System::Kapitalismus);
            decided(&mut s);
            s.sim_ms += 3.0 * DAY;
            s.evaluate_decisions();
            assert!(s.politics.antraege.last().unwrap().bilanz.is_none());
        }

        #[test]
        fn success_strengthens_the_supporters_values() {
            let mut s = town(34, 30, System::Kapitalismus);
            decided(&mut s);
            for r in s.residents.values_mut() {
                r.glueck = 80.0;
            }
            for m in &mut s.politics.rat {
                m.werte.gemeinschaft = 50;
            }
            s.sim_ms += 5.0 * DAY;
            s.evaluate_decisions();
            let a = s.politics.antraege.last().unwrap();
            assert!(a.bilanz.as_deref().unwrap().ends_with("besser"));
            assert_eq!(s.politics.rat[0].werte.gemeinschaft, 56);
        }
    }

    mod politics_decides {
        use super::*;

        #[test]
        fn without_council_the_town_builds_at_once() {
            let mut s = sim(35);
            assert!(!s.politics_decides(Art::Hungersnot));
        }

        #[test]
        fn council_takes_over_needed_countermeasures() {
            let mut s = town(36, 30, System::Kapitalismus);
            if s.countermeasure_needed(Art::Hungersnot) {
                assert!(s.politics_decides(Art::Hungersnot));
                assert_eq!(s.politics.warnungen, vec![Art::Hungersnot]);
            }
            // ohne Forschung kein Reservekraftwerk: nichts zu entscheiden
            assert!(!s.politics_decides(Art::Stromausfall));
        }
    }

    mod pending_protest_topic {
        use super::*;

        #[test]
        fn fresh_cuts_and_high_taxes_bring_protest() {
            let mut s = town(37, 30, System::Kapitalismus);
            s.politics.kuerzung = 1;
            s.politics.kuerzung_tag = s.day_index();
            assert_eq!(s.pending_protest_topic(), Some(Thema::Kasse));
            s.politics.kuerzung = 0;
            s.politics.steuer_einkommen = 0.45;
            assert_eq!(s.pending_protest_topic(), Some(Thema::Steuern));
        }

        #[test]
        fn calm_politics_no_protest() {
            let s = town(38, 30, System::Planwirtschaft);
            assert_eq!(s.pending_protest_topic(), None);
        }
    }

    mod politics_happiness {
        use super::*;

        #[test]
        fn town_festival_cheers_everybody_up() {
            let mut s = town(39, 30, System::Kapitalismus);
            s.politics.fest_bis = s.sim_ms + DAY;
            let r = s.residents.values().next().unwrap().clone();
            assert!(s.politics_happiness(&r) >= FEST_GLUECK - 4.0);
        }

        #[test]
        fn nothing_happens_without_politics() {
            let s = sim(40);
            let r = s.residents.values().next().unwrap().clone();
            assert_eq!(s.politics_happiness(&r), 0.0);
        }
    }

    mod politics_view {
        use super::*;

        #[test]
        fn shows_members_with_beliefs_and_the_truth() {
            let s = town(41, 30, System::Kapitalismus);
            let v = s.politics_view();
            assert_eq!(v["aktiv"], true);
            assert_eq!(v["rat"].as_array().unwrap().len(), SITZE_KLEIN);
            let w = &v["rat"][0]["wissen"][0];
            assert!(w["quelle"].is_string());
            assert!(w["echt"].is_string());
            assert_eq!(v["steuern"]["einkommen"], 10.0);
        }

        #[test]
        fn lists_motions_newest_first_and_hides_secret_bribes() {
            let mut s = town(42, 30, System::Kapitalismus);
            let von = s.politics.rat[0].id;
            s.vote(Vorhaben::Stadtfest, "A".into(), von);
            s.vote(Vorhaben::Polizei, "B".into(), von);
            s.politics.antraege[1].stimmen[0].bestochen = true;
            let v = s.politics_view();
            assert_eq!(v["antraege"][0]["anlass"], "B");
            assert_eq!(v["antraege"][0]["stimmen"][0]["bestochen"], false);
            assert_eq!(v["antraege"][1]["anlass"], "A");
        }
    }

    mod politics_day {
        use super::*;

        #[test]
        fn regular_election_every_season() {
            let mut s = town(43, 30, System::Kapitalismus);
            s.politics.naechste_wahl = s.day_index();
            s.politics_day();
            assert_eq!(s.politics.wahlen, 2);
            assert_eq!(s.politics.naechste_wahl, s.day_index() + WAHL_TAGE);
            assert!(!s.politics.lage.is_empty());
        }

        #[test]
        fn village_without_council_only_measures() {
            let mut s = sim(44);
            s.politics_day();
            assert!(s.politics.rat.is_empty());
            assert!(s.politics.antraege.is_empty());
        }

        #[test]
        fn council_survives_a_save() {
            let mut s = town(45, 30, System::Kapitalismus);
            let von = s.politics.rat[0].id;
            s.vote(Vorhaben::Stadtfest, "Test".into(), von);
            s.politics.steuer_einkommen = 0.25;
            let json = serde_json::to_string(&s.serialize()).unwrap();
            let back: crate::sim::state::SavedState = serde_json::from_str(&json).unwrap();
            let mut c = cfg(45);
            c.wirtschaft = System::Kapitalismus;
            let mut t = quiet_sim(c);
            t.init(Some(back));
            let ids = |p: &Politics| p.rat.iter().map(|m| m.id).collect::<Vec<_>>();
            assert_eq!(ids(&t.politics), ids(&s.politics));
            assert_eq!(
                t.politics.antraege[0].stimmen,
                s.politics.antraege[0].stimmen
            );
            assert_eq!(t.politics.letzte_wahl, s.politics.letzte_wahl);
            assert_eq!(t.income_tax(), 0.25);
        }
    }
}
