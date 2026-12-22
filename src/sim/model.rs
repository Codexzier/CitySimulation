//! Datentypen der Simulation: Einwohner, Gebäude, Wege und Ereignisse an den Browser.

use crate::sim::paths::TilePath;
use crate::util::{ser_num, ser_num_opt, ser_nums};
use serde::{Deserialize, Serialize};

pub const CAP: [usize; 4] = [0, 4, 10, 20]; // Bewohner je Stufe: Haus, Mehrfamilienhaus, Hochhaus
pub const LEVEL_NAME: [&str; 4] = ["", "Einfamilienhaus", "Mehrfamilienhaus", "Hochhaus"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Ort {
    Home,
    Work,
    Freizeit,
    Unterwegs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Schicht {
    Tag,
    Nacht,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TravelMode {
    Fuss,
    Auto,
    Bahn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BuildingKind {
    Wohnen,
    Industrie,
    /// Bauernhof, Lager, Stadtwerke und weitere Versorgungsbauten (ab M2)
    Versorgung,
    /// Forschungszentrum, Krankenhaus, Kultur und Sicherheit (ab M3)
    #[serde(rename = "oeffentlich")]
    Oeffentlich,
}

/// Lebensphase (Spezifikation Einwohner): Jugend in festen Tagen, Beruf bis 85 %
/// der eigenen Lebensdauer, danach Rente.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Phase {
    Kind,
    Schule,
    Ausbildung,
    Studium,
    Beruf,
    Rente,
}

impl Phase {
    /// Darf eine Stelle haben (Ausbildung im Betrieb oder Beruf).
    pub fn works(self) -> bool {
        matches!(self, Phase::Ausbildung | Phase::Beruf)
    }

    pub fn name(self) -> &'static str {
        match self {
            Phase::Kind => "Kind",
            Phase::Schule => "Schule",
            Phase::Ausbildung => "Ausbildung",
            Phase::Studium => "Studium",
            Phase::Beruf => "Berufsleben",
            Phase::Rente => "Ruhestand",
        }
    }
}

/// Familienstand; „in Beziehung“ und „verheiratet“ haben einen Partner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Familienstand {
    #[default]
    Ledig,
    Beziehung,
    Verheiratet,
    Getrennt,
    Verwitwet,
}

impl Familienstand {
    pub fn name(self) -> &'static str {
        match self {
            Familienstand::Ledig => "ledig",
            Familienstand::Beziehung => "in Beziehung",
            Familienstand::Verheiratet => "verheiratet",
            Familienstand::Getrennt => "getrennt",
            Familienstand::Verwitwet => "verwitwet",
        }
    }
}

/// Interessenkategorien (Spezifikation Einwohner, Frage 5)
pub const INTERESSEN: [&str; 5] = ["Technik", "Handwerk", "Musik", "Bildung", "Sport"];
/// kein zweites Interesse
pub const KEIN_INTERESSE: u8 = 255;

/// Feste Eigenschaften 0–100, bei Geburt aus dem Mittel der Eltern ± 10.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Traits {
    pub sozial: u8,
    pub beschaeftigung: u8,
    pub begabung: u8,
    pub fitness: u8,
    pub ehrgeiz: u8,
    pub familie: u8,
    /// 1–2 Interessen (Index in `INTERESSEN`, zweites ggf. `KEIN_INTERESSE`)
    pub interessen: [u8; 2],
    /// sucht eine Partnerin oder einen Partner des gleichen Geschlechts
    #[serde(default)]
    pub gleich: bool,
    /// Gesetzestreue 0–100 (ab B7; ältere Stände bekommen beim Laden einen Wert)
    #[serde(default = "moral_unset")]
    pub gesetzestreue: u8,
    /// Gier 0–100 (ab B7)
    #[serde(default = "moral_unset")]
    pub gier: u8,
    /// geerbte Überzeugungen (ab B7; sonst aus Eigenschaften abgeleitet)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub werte: Option<super::politics::Werte>,
}

/// Platzhalter für Gesetzestreue und Gier in Ständen vor B7
pub const MORAL_UNSET: u8 = 255;

fn moral_unset() -> u8 {
    MORAL_UNSET
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Emo {
    pub k: String,
    pub until: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaceKind {
    Gebaeude,
    Station,
    Park,
    Bummel,
}

#[derive(Debug, Clone)]
pub struct Place {
    pub kind: PlaceKind,
    /// Gebäude- oder Stations-ID
    pub id: u32,
    pub x: f64,
    pub z: f64,
    pub tile: Option<usize>,
    pub door: (f64, f64),
    pub besuch: bool,
}

#[derive(Debug, Clone)]
pub enum Leg {
    Walk {
        pts: Vec<f64>,
        dur: f64,
        len: f64,
    },
    Car {
        pts: Vec<f64>,
        dur: f64,
        tiles: TilePath,
        stau: bool,
        len: f64,
    },
    Wait {
        line: u32,
        i: usize,
        j: usize,
        x: f64,
        z: f64,
        rot: f64,
    },
    Ride {
        line: u32,
        i: usize,
        j: usize,
    },
    Idle {
        x: f64,
        z: f64,
        dur: f64,
        rot: f64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    Work,
    Home,
    Leisure,
}

#[derive(Debug, Clone)]
pub struct Trip {
    pub purpose: Purpose,
    pub legs: Vec<Leg>,
    /// aktueller Abschnitt, -1 vor dem ersten
    pub i: isize,
    pub to: Place,
    pub start: f64,
    pub mode: TravelMode,
    pub work_end: f64,
    pub stau: bool,
    pub veh: usize,
    pub dep: f64,
}

impl Trip {
    pub fn leg(&self) -> Option<&Leg> {
        if self.i < 0 {
            None
        } else {
            self.legs.get(self.i as usize)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Work,
    Home,
    Leisure,
    Leg,
    Plan,
}

#[derive(Debug, Clone, Copy)]
pub struct QItem {
    pub rid: u32,
    pub seq: u64,
    pub a: Action,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Resident {
    pub id: u32,
    pub vn: String,
    pub nn: String,
    pub w: bool,
    pub m: u32,
    pub car: u32,
    pub geb: f64,
    pub tod: f64,
    pub home: Option<u32>,
    pub job: Option<u32>,
    pub beruf: Option<String>,
    pub glueck: f64,
    pub partner: Option<u32>,
    pub ort: Ort,
    pub schicht: Schicht,
    pub start: f64,
    pub eco: f64,
    pub auto: bool,
    pub modus: Option<TravelMode>,
    pub pendel: f64,
    pub stau: f64,
    pub umzug: f64,
    pub trauer: f64,
    pub freizeit: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ausfluege: Option<u32>,
    pub emo: Option<Emo>,
    /// feste Eigenschaften (ab M3; ältere Stände bekommen beim Laden Zufallswerte)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eig: Option<Traits>,
    #[serde(default)]
    pub stand: Familienstand,
    /// seit wann das Paar besteht (Simulationszeit)
    #[serde(default)]
    pub paar_seit: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub eltern: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kinder: Vec<u32>,
    /// Zeitpunkt der letzten Geburt oder Adoption
    #[serde(default)]
    pub letztes_kind: f64,
    /// Studium statt Ausbildung
    #[serde(default)]
    pub studium: bool,
    /// Dauer von Ausbildung oder Studium in Tagen (0 = noch nicht festgelegt)
    #[serde(default)]
    pub bildung_tage: f64,
    /// Schule oder Universität
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schule: Option<u32>,
    /// Adoptionsantrag im Rathaus seit (0 = keiner)
    #[serde(default)]
    pub antrag: f64,
    /// Generation (Startbürger 1)
    #[serde(default)]
    pub gen: u16,
    /// eigenes Einkommen am letzten Tag (Taler, ab M4)
    #[serde(default)]
    pub einkommen: f32,
    /// Haushaltseinkommen je Kopf am letzten Tag (Taler)
    #[serde(default)]
    pub haushalt: f32,
    /// krank bis (Simulationszeit, 0 = gesund; ab B7)
    #[serde(default, skip_serializing_if = "is_zero")]
    pub krank_bis: f64,
    /// immun bis (nach Krankheit oder Impfung)
    #[serde(default, skip_serializing_if = "is_zero")]
    pub immun_bis: f64,
    #[serde(skip)]
    pub seq: u64,
    #[serde(skip)]
    pub trip: Option<Trip>,
    #[serde(skip)]
    pub place: Option<Place>,
    #[serde(skip)]
    pub at_work: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Building {
    pub id: u32,
    pub kind: BuildingKind,
    pub plot: usize,
    pub d: usize,
    pub level: u8,
    /// Schlüssel im Gebäudekatalog (`catalog::CATALOG`)
    #[serde(default)]
    pub key: String,
    /// Variante innerhalb des Schlüssels (wählt im Übergang das Kenney-Modell)
    #[serde(default)]
    pub variante: u8,
    /// Modellpfad alter Spielstände; wird beim Laden in Schlüssel und Variante übersetzt.
    #[serde(default, skip_serializing)]
    pub model: Option<String>,
    pub bewohner: Vec<u32>,
    pub arbeiter: Vec<u32>,
    pub jobs: u32,
    pub anwesend: u32,
    pub gebaut: f64,
    pub adresse: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub umgebaut: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branche: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// weitere Grundstücke großer Gebäude (Krankenhaus 2, Stadion 4)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra: Vec<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ClientBuilding {
    pub id: u32,
    pub k: &'static str,
    /// Katalogschlüssel; ohne Modell (`m` leer) zeichnet der Browser den Quader dazu.
    pub key: String,
    pub p: usize,
    pub l: u8,
    pub m: String,
    #[serde(serialize_with = "ser_num")]
    pub r: f64,
    /// weitere Grundstücke; der Browser stellt das Gebäude in die Mitte
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub px: Vec<usize>,
}

/// Sichtbare Figur im Browser: Weg (Gehen/Auto) oder Stehen (Warten/Park).
#[derive(Debug, Clone, Serialize)]
pub struct AgentMsg {
    pub id: u32,
    pub k: &'static str,
    pub m: u32,
    #[serde(serialize_with = "ser_nums")]
    pub p: Vec<f64>,
    #[serde(
        serialize_with = "ser_num_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub r: Option<f64>,
    #[serde(serialize_with = "ser_num")]
    pub t0: f64,
    #[serde(serialize_with = "ser_num")]
    pub d: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HourSample {
    #[serde(serialize_with = "ser_num")]
    pub t: f64,
    pub einwohner: usize,
    #[serde(serialize_with = "ser_num")]
    pub zufriedenheit: f64,
    #[serde(serialize_with = "ser_num")]
    pub luft: f64,
    #[serde(serialize_with = "ser_num")]
    pub emission: f64,
    pub arbeitslose: usize,
    pub unterwegs: usize,
    /// Nahrungsvorrat in Tagesbedarfen
    #[serde(default, serialize_with = "ser_num")]
    pub nahrung: f64,
    /// Strombedarf in % der Kraftwerksleistung
    #[serde(default, serialize_with = "ser_num")]
    pub strom: f64,
    /// Wasserbedarf in % der Leistung der Stadtwerke
    #[serde(default, serialize_with = "ser_num")]
    pub wasser: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DaySample {
    pub tag: i64,
    /// Kennzahlen der Wirtschaft (ab M4)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wirtschaft: Option<crate::sim::economy::Kennzahlen>,
    pub datum: String,
    pub jahr: i64,
    pub einwohner: usize,
    #[serde(serialize_with = "ser_num")]
    pub zufriedenheit: f64,
    #[serde(serialize_with = "ser_num")]
    pub luft: f64,
    #[serde(serialize_with = "ser_num")]
    pub emission_t: f64,
    #[serde(serialize_with = "ser_num")]
    pub arbeitslose: f64,
    pub zuzuege: u32,
    pub tode: u32,
    pub haeuser: usize,
    pub mehrfamilienhaeuser: usize,
    pub hochhaeuser: usize,
    pub fabriken: usize,
    #[serde(serialize_with = "ser_num")]
    pub bebauung: f64,
    pub tramlinien: usize,
    #[serde(serialize_with = "ser_num")]
    pub fuss: f64,
    #[serde(serialize_with = "ser_num")]
    pub auto: f64,
    #[serde(serialize_with = "ser_num")]
    pub bahn: f64,
    /// Nahrungsvorrat in Tagesbedarfen am Tagesende
    #[serde(default, serialize_with = "ser_num")]
    pub nahrung: f64,
    /// Tagesbilanz Nahrung (Erzeugung − Verbrauch)
    #[serde(default, serialize_with = "ser_num")]
    pub nahrung_bilanz: f64,
    /// ungedeckter Nahrungsbedarf des Tages
    #[serde(default, serialize_with = "ser_num")]
    pub nahrung_fehlend: f64,
    /// Strombedarf in % der Kraftwerksleistung am Tagesende
    #[serde(default, serialize_with = "ser_num")]
    pub strom: f64,
    #[serde(default)]
    pub bauern: usize,
    /// Einwohnerleben (ab M3)
    #[serde(default)]
    pub geburten: u32,
    #[serde(default)]
    pub auswanderer: u32,
    #[serde(default)]
    pub paare: usize,
    #[serde(default)]
    pub ehen: usize,
    /// Kinder, Schüler, Azubis und Studierende, Berufstätige, Rentner
    #[serde(default)]
    pub phasen: [usize; 5],
    /// Freunde je Einwohner im Mittel
    #[serde(default, serialize_with = "ser_num")]
    pub freunde: f64,
    /// Kranke am Tagesende (ab B7)
    #[serde(default)]
    pub kranke: usize,
    /// laufende Katastrophen am Tagesende
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub katastrophen: Vec<crate::sim::disaster::Art>,
    /// bekannte Taten (angezeigt oder entdeckt), aufgeklärt, Urteile (ab B7)
    #[serde(default)]
    pub taten: u32,
    #[serde(default)]
    pub aufgeklaert: u32,
    #[serde(default)]
    pub verurteilt: u32,
    #[serde(default)]
    pub proteste: u32,
    #[serde(default)]
    pub streiks: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct History {
    pub stunden: Vec<HourSample>,
    pub tage: Vec<DaySample>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DayAcc {
    pub emission_kg: f64,
    pub luft: f64,
    pub glueck: f64,
    pub samples: u32,
    pub fuss: f64,
    pub auto: f64,
    pub bahn: f64,
    pub arbeitslose: f64,
    #[serde(default)]
    pub tode: u32,
    #[serde(default)]
    pub zuzuege: u32,
    #[serde(default)]
    pub geburten: u32,
    #[serde(default)]
    pub auswanderer: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModeEma {
    pub fuss: f64,
    pub auto: f64,
    pub bahn: f64,
}

impl ModeEma {
    pub fn add(&mut self, m: TravelMode, v: f64) {
        match m {
            TravelMode::Fuss => self.fuss += v,
            TravelMode::Auto => self.auto += v,
            TravelMode::Bahn => self.bahn += v,
        }
    }
}

pub(crate) fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

/// Kategorie eines Eintrags im Ereignislog (B7).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Default)]
#[serde(rename_all = "lowercase")]
pub enum Kat {
    /// Bauen, Verkehr und alles ohne eigene Kategorie
    #[default]
    Stadt,
    Wirtschaft,
    Politik,
    Kriminalitaet,
    Katastrophe,
    Versorgung,
    Leben,
    Forschung,
}

impl Kat {
    pub const ALLE: [Kat; 8] = [
        Kat::Stadt,
        Kat::Wirtschaft,
        Kat::Politik,
        Kat::Kriminalitaet,
        Kat::Katastrophe,
        Kat::Versorgung,
        Kat::Leben,
        Kat::Forschung,
    ];

    /// Anzeigename
    pub fn name(self) -> &'static str {
        match self {
            Kat::Stadt => "Stadt",
            Kat::Wirtschaft => "Wirtschaft",
            Kat::Politik => "Politik",
            Kat::Kriminalitaet => "Kriminalität",
            Kat::Katastrophe => "Katastrophe",
            Kat::Versorgung => "Versorgung",
            Kat::Leben => "Leben",
            Kat::Forschung => "Forschung",
        }
    }

    /// Schlüssel wie im JSON (`kriminalitaet`, `leben` …)
    pub fn key(self) -> &'static str {
        match self {
            Kat::Stadt => "stadt",
            Kat::Wirtschaft => "wirtschaft",
            Kat::Politik => "politik",
            Kat::Kriminalitaet => "kriminalitaet",
            Kat::Katastrophe => "katastrophe",
            Kat::Versorgung => "versorgung",
            Kat::Leben => "leben",
            Kat::Forschung => "forschung",
        }
    }

    /// Kategorie aus ihrem Schlüssel
    pub fn parse(s: &str) -> Option<Kat> {
        Kat::ALLE.into_iter().find(|k| k.key() == s)
    }
}

/// Eintrag im Ereignislog: Zeit, Kategorie, Text, anklickbare Person oder Gebäude.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct News {
    pub t: f64,
    pub text: String,
    #[serde(default)]
    pub kat: Kat,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub person: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gebaeude: Option<u32>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Zuzug {
    pub aktiv: bool,
    pub grund: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Perf {
    pub cpu: f64,
    pub limit_einwohner: f64,
    pub gedrosselt: bool,
    /// tatsächlich erreichte Rate (Simulationsmillisekunden je echter Millisekunde)
    pub rate_ist: f64,
}

/// Ereignisse im Live-Datenstrom (`event: d`).
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "e")]
pub enum Event {
    #[serde(rename = "a")]
    Agent(AgentMsg),
    #[serde(rename = "h")]
    Hide { id: u32 },
    #[serde(rename = "m")]
    Emote {
        id: u32,
        k: &'static str,
        #[serde(serialize_with = "ser_num")]
        d: f64,
    },
    #[serde(rename = "bm")]
    BuildingEmote {
        id: u32,
        k: &'static str,
        #[serde(serialize_with = "ser_num")]
        d: f64,
    },
    #[serde(rename = "b")]
    Building { b: ClientBuilding },
    #[serde(rename = "bx")]
    Demolish { id: u32 },
    #[serde(rename = "roads")]
    Roads { roads: String },
    /// Die Karte ist gewachsen (B17b): Browser laden die Stadt neu
    #[serde(rename = "karte")]
    Karte { groesse: usize, bloecke: usize },
    #[serde(rename = "line")]
    Line {
        lines: serde_json::Value,
        stations: serde_json::Value,
        plots: Vec<usize>,
    },
    #[serde(rename = "news")]
    News { text: String, kat: Kat },
    /// Forschung gewählt oder abgeschlossen; trägt den neuen Stand
    #[serde(rename = "forschung")]
    Forschung {
        stand: crate::sim::research::ResearchSummary,
    },
    /// Die Stadt ist ausgestorben: Browser zeigen die Endauswertung
    #[serde(rename = "ende")]
    Ende {},
    /// Test-Tempo umgestellt: Browser rechnen mit der neuen Rate weiter
    #[serde(rename = "tempo")]
    Tempo { tempo: crate::sim::tempo::TempoView },
    /// Figuren aus (sehr hohes Test-Tempo) oder wieder an, dann mit allen laufenden Wegen
    #[serde(rename = "figuren")]
    Figuren { an: bool, agents: Vec<AgentMsg> },
    #[serde(rename = "hist")]
    Hist {
        #[serde(skip_serializing_if = "Option::is_none")]
        stunde: Option<HourSample>,
        #[serde(skip_serializing_if = "Option::is_none")]
        tag: Option<Box<DaySample>>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    mod event {
        use super::*;

        #[test]
        fn agent_event_has_tag_a_and_compact_numbers() {
            let ev = Event::Agent(AgentMsg {
                id: 3,
                k: "w",
                m: 2,
                p: vec![1.0, 2.5],
                r: None,
                t0: 1000.0,
                d: 500.0,
            });
            assert_eq!(
                serde_json::to_string(&ev).unwrap(),
                r#"{"e":"a","id":3,"k":"w","m":2,"p":[1,2.5],"t0":1000,"d":500}"#
            );
        }

        #[test]
        fn hist_event_skips_missing_parts() {
            let ev = Event::Hist {
                stunde: None,
                tag: None,
            };
            assert_eq!(serde_json::to_string(&ev).unwrap(), r#"{"e":"hist"}"#);
        }
    }

    mod kat {
        use super::*;

        #[test]
        fn parse_reads_every_key() {
            for k in Kat::ALLE {
                assert_eq!(Kat::parse(k.key()), Some(k));
                assert_eq!(serde_json::to_value(k).unwrap(), k.key());
            }
        }

        #[test]
        fn unknown_key_is_none() {
            assert_eq!(Kat::parse("krimi"), None);
            assert_eq!(Kat::Kriminalitaet.name(), "Kriminalität");
        }
    }

    mod resident {
        use super::*;

        #[test]
        fn resident_from_javascript_save_parses() {
            let raw = r#"{"id":1,"vn":"Jürgen","nn":"Hahn","w":false,"m":6,"car":3,"geb":-402913800.3922999,
                "tod":3285909387.3761597,"home":4,"job":1,"beruf":"Industriemechaniker","glueck":75.8,"partner":null,
                "ort":"work","schicht":"tag","start":6.009,"eco":0.129,"auto":true,"modus":"fuss","pendel":33.8,
                "stau":0,"umzug":0,"trauer":0,"freizeit":11,"emo":{"k":"singen","until":259144937.3}}"#;
            let r: Resident = serde_json::from_str(raw).unwrap();
            assert_eq!(r.ort, Ort::Work);
            assert_eq!(r.modus, Some(TravelMode::Fuss));
            assert_eq!(r.freizeit, 11);
            assert!(r.trip.is_none());
        }

        #[test]
        fn resident_save_omits_runtime_fields() {
            let raw = r#"{"id":2,"vn":"A","nn":"B","w":true,"m":1,"car":0,"geb":0,"tod":1,"home":null,"job":null,
                "beruf":null,"glueck":60,"partner":null,"ort":"home","schicht":"nacht","start":21,"eco":0.5,"auto":false,
                "modus":null,"pendel":0,"stau":0,"umzug":0,"trauer":0,"freizeit":-1,"emo":null}"#;
            let r: Resident = serde_json::from_str(raw).unwrap();
            let out = serde_json::to_string(&r).unwrap();
            assert!(!out.contains("seq") && !out.contains("trip") && !out.contains("ausfluege"));
            assert_eq!(r.schicht, Schicht::Nacht);
        }
    }
}
