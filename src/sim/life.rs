//! Einwohnerleben (Baustein B5): Eigenschaften, Lebensdauer, Lebensphasen,
//! Startbevölkerung in Haushalten, Schule und Universität, Partnerschaft, Ehe,
//! Geburten, Adoption, Auszug, Auswanderung und Aussterben.
//!
//! Quelle: Spezifikation „Einwohner mit sozialem Leben“. Die Jugend läuft in festen
//! Tagen (Kind 6, Schule 10, Ausbildung 4–5 oder Studium 6–8), Beruf bis 85 % der
//! eigenen Lebensdauer, danach Rente. Lebensdauer 60–100 Tage aus der Fitness.

use super::model::*;
use super::names::{NACHNAMEN, VORNAMEN_M, VORNAMEN_W};
use super::tech::Ziel;
use super::Simulation;
use crate::config::DAY;
use crate::util::r1;
use serde::{Deserialize, Serialize};

/// Kindheit und Schule in Tagen (vor einer Kürzung bei kurzer Lebensdauer)
pub const KIND_TAGE: f64 = 6.0;
pub const SCHULE_ENDE: f64 = 16.0;
/// Rente ab diesem Anteil der Lebensdauer
pub const RENTE_AB: f64 = 0.85;
/// fruchtbar bis zu diesem Anteil der Lebensdauer
pub const FRUCHTBAR_BIS: f64 = 0.65;
pub const SCHUELER_JE_SCHULE: usize = 250;
/// so viele geeignete Schüler, dann wird die Universität gebaut
pub const UNI_AB: usize = 30;
pub const GEBURT_CHANCE: f64 = 0.25;
/// Anteil eigener Prägung je Eigenschaft bei der Vererbung
pub const PRAEGUNG: f64 = 0.25;
/// Gesetzestreue liegt zwischen diesem Wert und 100
pub const TREUE_MIN: f64 = 30.0;
/// Gier liegt zwischen 0 und diesem Wert
pub const GIER_MAX: f64 = 90.0;
pub const GEBURT_ABSTAND_TAGE: f64 = 2.0;
pub const EHE_NACH_TAGEN: f64 = 3.0;
/// Paare ziehen nach einem Tag zusammen (Nähe ab 60)
pub const ZUSAMMEN_NACH_TAGEN: f64 = 1.0;
pub const ADOPTION_WARTEN_TAGE: f64 = 2.0;
/// Tage mit mehr Toden als Geburten bis zur Warnung
pub const WARNUNG_TAGE: u32 = 3;
/// Chance je Tag, eine volle Stadt (keine Wohnung, kein Bauplatz) zu verlassen
pub const AUSWANDERN_VOLL: f64 = 0.2;
pub const SCHULE: &str = "schule";
pub const UNI: &str = "universitaet";
pub const RATHAUS: &str = "rathaus";

/// Ein ausgewanderter Einwohner, der auf die Folgestadt wartet (siehe `migration`).
/// Zeiten in der Simulationszeit der Herkunftsstadt.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Reisender {
    pub vn: String,
    pub nn: String,
    pub w: bool,
    pub geb: f64,
    pub tod: f64,
    pub eig: Option<Traits>,
    /// Nummer in der Herkunftsstadt (für Partner und Eltern)
    #[serde(default)]
    pub id: u32,
    /// Haushalt: wer zusammen ausgewandert ist, zieht zusammen ein
    #[serde(default)]
    pub gruppe: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub partner: Option<u32>,
    #[serde(default)]
    pub stand: Familienstand,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub eltern: Vec<u32>,
    #[serde(default)]
    pub gen: u16,
}

/// Bestwerte für die Endauswertung.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(default)]
pub struct Rekord {
    pub name: String,
    pub wert: f64,
}

/// Zustand des Einwohnerlebens (Feld `leben` im Spielstand).
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Life {
    pub reisende: Vec<Reisender>,
    /// Tage in Folge mit weniger Geburten als Toden
    pub minus_tage: u32,
    /// Zeitpunkt des Aussterbens
    pub ausgestorben: Option<f64>,
    pub hoechstzahl: usize,
    /// Zeitpunkt der höchsten Einwohnerzahl
    pub hoechst_t: f64,
    pub geburten_gesamt: u32,
    pub tode_gesamt: u32,
    pub auswanderer_gesamt: u32,
    pub aeltester: Rekord,
    pub laengste_ehe: Rekord,
    pub groesste_familie: Rekord,
    pub generationen: u16,
}

fn clamp_u8(v: f64) -> u8 {
    v.round().clamp(0.0, 100.0) as u8
}

impl Simulation {
    // ======================================================================= Eigenschaften
    pub(crate) fn random_traits(&mut self) -> Traits {
        let mut v = || self.rng.range(0.0, 100.0);
        let t = [v(), v(), v(), v(), v(), v()];
        let i1 = self.rng.int(0, INTERESSEN.len() as i64 - 1) as u8;
        let i2 = if self.rng.chance(0.5) {
            self.rng.int(0, INTERESSEN.len() as i64 - 1) as u8
        } else {
            KEIN_INTERESSE
        };
        let gleich = self.rng.chance(0.07);
        let (gesetzestreue, gier) = self.random_moral();
        Traits {
            sozial: clamp_u8(t[0]),
            beschaeftigung: clamp_u8(t[1]),
            begabung: clamp_u8(t[2]),
            fitness: clamp_u8(t[3]),
            ehrgeiz: clamp_u8(t[4]),
            familie: clamp_u8(t[5]),
            interessen: [i1, if i2 == i1 { KEIN_INTERESSE } else { i2 }],
            gleich,
            gesetzestreue,
            gier,
            werte: None,
        }
    }

    /// Gesetzestreue 30–100 und Gier 0–90 (Annahme B7: die meisten halten sich an
    /// Regeln, wenige sind sehr gierig).
    pub(crate) fn random_moral(&mut self) -> (u8, u8) {
        let treue = clamp_u8(TREUE_MIN + self.rng.next() * (100.0 - TREUE_MIN));
        let gier = clamp_u8(self.rng.next() * GIER_MAX);
        (treue, gier)
    }

    /// Vererbung: Mittel der Eltern ± 10; je ein Interesse von einem Elternteil.
    /// Jede Eigenschaft ist zu 25 % eine eigene Prägung (neuer Zufallswert), sonst
    /// würden sich nach wenigen Generationen alle um 50 sammeln.
    pub(crate) fn inherit_traits(&mut self, a: &Traits, b: &Traits) -> Traits {
        let mut mix = |x: u8, y: u8| {
            if self.rng.chance(PRAEGUNG) {
                clamp_u8(self.rng.range(0.0, 100.0))
            } else {
                clamp_u8((f64::from(x) + f64::from(y)) / 2.0 + self.rng.range(-10.0, 10.0))
            }
        };
        let moral = |x: u8, y: u8| {
            if x == MORAL_UNSET || y == MORAL_UNSET {
                MORAL_UNSET
            } else {
                x.midpoint(y)
            }
        };
        let (treue_neu, gier_neu) = (
            moral(a.gesetzestreue, b.gesetzestreue),
            moral(a.gier, b.gier),
        );
        let t = Traits {
            sozial: mix(a.sozial, b.sozial),
            beschaeftigung: mix(a.beschaeftigung, b.beschaeftigung),
            begabung: mix(a.begabung, b.begabung),
            fitness: mix(a.fitness, b.fitness),
            ehrgeiz: mix(a.ehrgeiz, b.ehrgeiz),
            familie: mix(a.familie, b.familie),
            interessen: [a.interessen[0], b.interessen[0]],
            gleich: self.rng.chance(0.07),
            gesetzestreue: MORAL_UNSET,
            gier: MORAL_UNSET,
            werte: None,
        };
        // Gesetzestreue und Gier: Mittel der Eltern ± 10, zu 25 % eigene Prägung
        let (eigen_treue, eigen_gier) = self.random_moral();
        let t = Traits {
            gesetzestreue: if treue_neu == MORAL_UNSET || self.rng.chance(PRAEGUNG) {
                eigen_treue
            } else {
                clamp_u8(f64::from(treue_neu) + self.rng.range(-10.0, 10.0)).max(TREUE_MIN as u8)
            },
            gier: if gier_neu == MORAL_UNSET || self.rng.chance(PRAEGUNG) {
                eigen_gier
            } else {
                clamp_u8(f64::from(gier_neu) + self.rng.range(-10.0, 10.0))
            },
            ..t
        };
        if t.interessen[0] == t.interessen[1] {
            Traits {
                interessen: [t.interessen[0], KEIN_INTERESSE],
                ..t
            }
        } else {
            t
        }
    }

    pub fn traits(&self, r: &Resident) -> Traits {
        r.eig.unwrap_or(Traits {
            sozial: 50,
            beschaeftigung: 50,
            begabung: 50,
            fitness: 50,
            ehrgeiz: 50,
            familie: 50,
            interessen: [0, KEIN_INTERESSE],
            gleich: false,
            gesetzestreue: 70,
            gier: 40,
            werte: None,
        })
    }

    // ======================================================================= Lebensdauer
    /// Lebensdauer in Tagen: min + (max − min) × (Fitness/100 × 0,5 + Zufall × 0,5),
    /// mit Forschung länger (Lebensdauer %, Mindestlebensdauer %), höchstens doppelt
    /// so lang wie die Höchstdauer (Standard 200 Tage).
    pub(crate) fn draw_lifespan_days(&mut self, fitness: u8) -> f64 {
        let lo = self.cfg.lebensdauer_min_ms / DAY * (1.0 + self.effect(Ziel::Mindestlebensdauer));
        let hi = (self.cfg.lebensdauer_max_ms / DAY).max(lo);
        let base = lo + (hi - lo) * (f64::from(fitness) / 100.0 * 0.5 + self.rng.next() * 0.5);
        (base * (1.0 + self.effect(Ziel::Lebensdauer))).min(2.0 * self.cfg.lebensdauer_max_ms / DAY)
    }

    pub fn lifespan_days(&self, r: &Resident) -> f64 {
        (r.tod - r.geb) / DAY
    }

    /// Kürzung der Jugend: liegt die Mindestlebensdauer (oder die eigene) unter 40
    /// Tagen, schrumpfen Kindheit, Schule und Ausbildung anteilig.
    pub fn youth_scale(&self, r: &Resident) -> f64 {
        let min = (self.cfg.lebensdauer_min_ms / DAY).min(self.lifespan_days(r));
        (min / 40.0).clamp(0.001, 1.0)
    }

    fn bildung_tage(r: &Resident) -> f64 {
        if r.bildung_tage > 0.0 {
            r.bildung_tage
        } else {
            4.5
        }
    }

    /// Alter in Tagen, ab dem der Beruf beginnt.
    pub fn career_start_days(&self, r: &Resident) -> f64 {
        (SCHULE_ENDE + Self::bildung_tage(r)) * self.youth_scale(r)
    }

    /// Anteil der Lebensdauer, ab dem die Rente beginnt (CT/MRT und Anti-Aging später).
    pub fn retire_share(&self) -> f64 {
        (RENTE_AB + self.effect(Ziel::Ruhestand)).min(0.95)
    }

    pub fn phase(&self, r: &Resident) -> Phase {
        self.phase_at(r, self.age_days(r))
    }

    /// Lebensphase bei einem anderen Alter (Tage), etwa für die Planung.
    pub fn phase_at(&self, r: &Resident, age: f64) -> Phase {
        let k = self.youth_scale(r);
        if age < KIND_TAGE * k {
            Phase::Kind
        } else if age < SCHULE_ENDE * k {
            Phase::Schule
        } else if age < self.career_start_days(r) {
            if r.studium {
                Phase::Studium
            } else {
                Phase::Ausbildung
            }
        } else if age < self.lifespan_days(r) * self.retire_share() {
            Phase::Beruf
        } else {
            Phase::Rente
        }
    }

    /// Im fruchtbaren Alter: vom Berufsstart bis 60 % der Lebensdauer.
    pub fn fertile(&self, r: &Resident) -> bool {
        let age = self.age_days(r);
        age >= self.career_start_days(r) && age <= self.lifespan_days(r) * FRUCHTBAR_BIS
    }

    /// Kinderwunsch aus dem Familienwunsch des Paars: unter 15 keins, bis 35 1–2,
    /// bis 60 2–3, bis 85 3–4, darüber 4–5 (fest je Paar über die Ids).
    pub fn wanted_children(familie: f64, seed: u32) -> usize {
        let pick = |a: usize| a + (seed % 2) as usize;
        if familie < 15.0 {
            0
        } else if familie <= 35.0 {
            pick(1)
        } else if familie <= 60.0 {
            pick(2)
        } else if familie <= 85.0 {
            pick(3)
        } else {
            pick(4)
        }
    }

    /// Kinderwunsch eines Paars: glückliche Paare (Mittel ab 75) wünschen sich ein
    /// Kind mehr, unglückliche (unter 40) eins weniger; höchstens 5.
    pub fn couple_wish(&self, a: &Resident, b: &Resident) -> usize {
        let familie = (f64::from(self.traits(a).familie) + f64::from(self.traits(b).familie)) / 2.0;
        let base = Self::wanted_children(familie, a.id ^ b.id);
        let glueck = (a.glueck + b.glueck) / 2.0;
        let wish = if glueck >= 75.0 {
            base + 1
        } else if glueck < 40.0 {
            base.saturating_sub(1)
        } else {
            base
        };
        wish.min(5)
    }

    // ======================================================================= Einwohner bauen
    /// Neuer Einwohner (neugeboren, noch ohne Wohnung); `set_age` macht ihn älter.
    pub(crate) fn make_resident(
        &mut self,
        female: bool,
        eig: Traits,
        nn: Option<String>,
    ) -> Resident {
        let id = self.next_rid;
        self.next_rid += 1;
        let vn = self
            .rng
            .pick(if female {
                &VORNAMEN_W[..]
            } else {
                &VORNAMEN_M[..]
            })
            .to_string();
        let nn = nn.unwrap_or_else(|| self.rng.pick(&NACHNAMEN).to_string());
        let m = if female {
            self.rng.int(0, 5)
        } else {
            self.rng.int(6, 11)
        } as u32;
        let car = if self.rng.chance(0.06) {
            6
        } else {
            self.rng.int(0, 5) as u32
        };
        let ld = self.draw_lifespan_days(eig.fitness);
        let schicht = if self.rng.chance(0.12) {
            Schicht::Nacht
        } else {
            Schicht::Tag
        };
        let start = if schicht == Schicht::Tag {
            self.rng.range(5.8, 8.2)
        } else {
            self.rng.range(20.8, 21.6)
        };
        let glueck = 62.0 + self.rng.range(-8.0, 8.0);
        let eco = self.rng.next();
        let auto = self.rng.chance(0.85);
        let bildung = self.rng.range(4.0, 5.0);
        Resident {
            id,
            vn,
            nn,
            w: female,
            m,
            car,
            geb: self.sim_ms,
            tod: self.sim_ms + ld * DAY,
            home: None,
            job: None,
            beruf: None,
            glueck,
            partner: None,
            ort: Ort::Home,
            schicht,
            start,
            eco,
            auto,
            modus: None,
            pendel: 0.0,
            stau: 0.0,
            umzug: 0.0,
            trauer: 0.0,
            freizeit: -1,
            ausfluege: None,
            emo: None,
            eig: Some(eig),
            stand: Familienstand::Ledig,
            paar_seit: 0.0,
            eltern: Vec::new(),
            kinder: Vec::new(),
            letztes_kind: 0.0,
            studium: false,
            bildung_tage: bildung,
            schule: None,
            antrag: 0.0,
            gen: 1,
            einkommen: 0.0,
            haushalt: 0.0,
            krank_bis: 0.0,
            immun_bis: 0.0,
            seq: 0,
            trip: None,
            place: None,
            at_work: false,
        }
    }

    /// Verschiebt Geburt und Tod gemeinsam, so dass der Einwohner `age_days` alt ist.
    pub(crate) fn set_age(&self, r: &mut Resident, age_days: f64) {
        let ld = r.tod - r.geb;
        r.geb = self.sim_ms - age_days * DAY;
        r.tod = r.geb + ld;
    }

    /// Ausbildung oder Studium: Begabung ≥ 65 und Ehrgeiz ≥ 50 studieren, wenn es eine
    /// Universität gibt (bei Startbürgern immer möglich).
    pub(crate) fn decide_education(&mut self, r: &mut Resident, uni: bool) {
        let t = self.traits(r);
        r.studium = uni && t.begabung >= 65 && t.ehrgeiz >= 50;
        r.bildung_tage = if r.studium {
            self.rng.range(6.0, 8.0)
        } else {
            self.rng.range(4.0, 5.0)
        };
    }

    /// Fügt einen fertigen Einwohner in eine Wohnung ein und plant seinen Tag.
    pub(crate) fn add_resident(&mut self, mut r: Resident, home: u32) -> u32 {
        let id = r.id;
        r.home = Some(home);
        if let Some(b) = self.buildings.get_mut(&home) {
            if !b.bewohner.contains(&id) {
                b.bewohner.push(id);
            }
        }
        self.life.generationen = self.life.generationen.max(r.gen);
        self.residents.insert(id, r);
        if self.phase_of(id).is_some_and(Phase::works) {
            self.find_job(id);
        }
        let at = self.sim_ms + self.rng.range(0.0, 20_000.0);
        self.plan_from_home(id, Some(at));
        id
    }

    // ======================================================================= Start
    /// Startbevölkerung in Haushalten (Familien 30 %, Paare 20 %, Singles 30 %,
    /// Rentner 20 % der Haushalte), Alter gleichmäßig über die Lebensphasen.
    pub(crate) fn populate_start(&mut self, n: usize) {
        let mut guard = 0;
        while self.residents.len() < n && guard < n * 4 {
            guard += 1;
            let room = n - self.residents.len();
            let roll = self.rng.next();
            let members = if room == 1 {
                vec![self.start_single()]
            } else if roll < 0.3 && room >= 3 {
                self.start_family(room)
            } else if roll < 0.5 {
                self.start_couple(None)
            } else if roll < 0.8 {
                vec![self.start_single()]
            } else {
                self.start_retirees(room)
            };
            let Some(home) = self.find_home(members.len(), None, true) else {
                break;
            };
            for r in members {
                self.add_resident(r, home);
            }
        }
        self.seed_friendships();
    }

    fn adult(
        &mut self,
        female: bool,
        eig: Option<Traits>,
        nn: Option<String>,
        lo: f64,
        hi: f64,
    ) -> Resident {
        let eig = eig.unwrap_or_else(|| self.random_traits());
        let mut r = self.make_resident(female, eig, nn);
        self.decide_education(&mut r, true);
        let ld = self.lifespan_days(&r);
        let start = self.career_start_days(&r);
        let age = self.rng.range(
            start + lo * (ld * RENTE_AB - start),
            start + hi * (ld * RENTE_AB - start),
        );
        self.set_age(&mut r, age);
        r
    }

    fn start_single(&mut self) -> Resident {
        // auch Auszubildende: Alter ab Schulende
        let eig = self.random_traits();
        let female = self.rng.chance(0.5);
        let mut r = self.make_resident(female, eig, None);
        self.decide_education(&mut r, true);
        let k = self.youth_scale(&r);
        let ld = self.lifespan_days(&r);
        let age = self.rng.range(SCHULE_ENDE * k, ld * RENTE_AB);
        self.set_age(&mut r, age);
        r
    }

    /// Paar im Berufsalter; `fertile` = beide im fruchtbaren Alter (für Familien).
    fn start_couple(&mut self, kids_max_age: Option<f64>) -> Vec<Resident> {
        let wf = self.rng.chance(0.5);
        let mut a_eig = self.random_traits();
        a_eig.gleich = false;
        let (lo, hi) = if kids_max_age.is_some() {
            (0.0, 0.45)
        } else {
            (0.0, 1.0)
        };
        let mut a = self.adult(wf, Some(a_eig), None, lo, hi);
        let mut b_eig = self.random_traits();
        b_eig.gleich = false;
        let mut b = self.adult(!wf, Some(b_eig), Some(a.nn.clone()), lo, hi);
        // Altersabstand höchstens 15 Tage
        let age_a = self.age_days(&a);
        let age_b = self.age_days(&b).clamp(age_a - 15.0, age_a + 15.0);
        let start_b = self.career_start_days(&b);
        self.set_age(&mut b, age_b.max(start_b));
        let married = kids_max_age.is_some() || self.rng.chance(0.5);
        // zusammen seit höchstens dem Berufsstart des Jüngeren
        let max_seit = (self.age_days(&a) - self.career_start_days(&a))
            .min(self.age_days(&b) - self.career_start_days(&b))
            .max(0.0);
        let seit = self.sim_ms - self.rng.range(1.0, 8.0).min(max_seit) * DAY;
        let (ida, idb) = (a.id, b.id);
        for (x, y) in [(&mut a, idb), (&mut b, ida)] {
            x.partner = Some(y);
            x.stand = if married {
                Familienstand::Verheiratet
            } else {
                Familienstand::Beziehung
            };
            x.paar_seit = seit;
        }
        vec![a, b]
    }

    fn start_family(&mut self, room: usize) -> Vec<Resident> {
        let mut out = self.start_couple(Some(16.0));
        let kids = (self.rng.int(1, 3) as usize)
            .min(room.saturating_sub(2))
            .max(1);
        let (a, b) = (out[0].clone(), out[1].clone());
        let max_age = (self.age_days(&a).min(self.age_days(&b)) - self.career_start_days(&a))
            .clamp(0.0, SCHULE_ENDE);
        let ea = self.traits(&a);
        let eb = self.traits(&b);
        for _ in 0..kids {
            let eig = self.inherit_traits(&ea, &eb);
            let female = self.rng.chance(0.5);
            let mut c = self.make_resident(female, eig, Some(a.nn.clone()));
            let age = self.rng.range(0.0, max_age.max(0.5));
            self.set_age(&mut c, age);
            c.eltern = vec![a.id, b.id];
            c.gen = 2;
            let w = self.inherit_werte(&c, &a, &b);
            if let Some(e) = c.eig.as_mut() {
                e.werte = Some(w);
            }
            out[0].kinder.push(c.id);
            out[1].kinder.push(c.id);
            let geb = c.geb;
            for p in out.iter_mut().take(2) {
                p.letztes_kind = if p.letztes_kind == 0.0 {
                    geb
                } else {
                    p.letztes_kind.max(geb)
                };
            }
            out.push(c);
        }
        out
    }

    fn start_retirees(&mut self, room: usize) -> Vec<Resident> {
        let n = if self.rng.chance(0.5) && room >= 2 {
            2
        } else {
            1
        };
        let wf = self.rng.chance(0.5);
        let mut out = Vec::new();
        for i in 0..n {
            let mut eig = self.random_traits();
            eig.gleich = false;
            let nn = out.first().map(|r: &Resident| r.nn.clone());
            let mut r = self.make_resident(if i == 0 { wf } else { !wf }, eig, nn);
            self.decide_education(&mut r, true);
            let ld = self.lifespan_days(&r);
            let age = self.rng.range(ld * RENTE_AB, ld * 0.97);
            self.set_age(&mut r, age);
            out.push(r);
        }
        if out.len() == 2 {
            let (a, b) = (out[0].id, out[1].id);
            let max_seit = out
                .iter()
                .map(|r| self.age_days(r) - self.career_start_days(r))
                .fold(f64::INFINITY, f64::min)
                .max(0.0);
            let seit = self.sim_ms - self.rng.range(5.0, 30.0).min(max_seit) * DAY;
            for (r, p) in out.iter_mut().zip([b, a]) {
                r.partner = Some(p);
                r.stand = Familienstand::Verheiratet;
                r.paar_seit = seit;
            }
        }
        out
    }

    // ======================================================================= Wohnen der Haushalte
    /// Wohnung für `n` Personen; ohne `allow_build` nur in bestehenden Gebäuden.
    pub(crate) fn find_home(
        &mut self,
        n: usize,
        prefer: Option<usize>,
        allow_build: bool,
    ) -> Option<u32> {
        self.housing_for(n, prefer, allow_build, None)
    }

    /// Haushalt eines Einwohners: er selbst, Partner im selben Haus und Kinder vor
    /// dem Berufsstart im selben Haus.
    pub fn household(&self, rid: u32) -> Vec<u32> {
        let Some(r) = self.residents.get(&rid) else {
            return Vec::new();
        };
        let mut out = vec![rid];
        if let Some(p) = r.partner.and_then(|p| self.residents.get(&p)) {
            if p.home == r.home {
                out.push(p.id);
            }
        }
        let parents = out.clone();
        for pid in parents {
            for k in &self.residents[&pid].kinder {
                if let Some(c) = self.residents.get(k) {
                    if c.home == r.home && self.phase(c) < Phase::Beruf && !out.contains(k) {
                        out.push(*k);
                    }
                }
            }
        }
        out
    }

    /// Zieht die Personen gemeinsam in die Wohnung `home` um.
    pub(crate) fn move_into(&mut self, ids: &[u32], home: u32) {
        let now = self.sim_ms;
        for id in ids {
            let old = self.residents.get(id).and_then(|r| r.home);
            if old == Some(home) {
                continue;
            }
            if let Some(b) = old.and_then(|h| self.buildings.get_mut(&h)) {
                b.bewohner.retain(|x| x != id);
            }
            if let Some(b) = self.buildings.get_mut(&home) {
                b.bewohner.push(*id);
            }
            self.set_resident(*id, |r| {
                r.home = Some(home);
                r.umzug = now;
            });
        }
    }

    fn at_limit(&self) -> bool {
        self.residents.len() as f64 >= self.perf.limit_einwohner
    }

    // ======================================================================= Schule und Universität
    pub fn pupils(&self) -> usize {
        self.residents
            .values()
            .filter(|r| self.phase(r) == Phase::Schule)
            .count()
    }

    /// Schulen (je 250 Schüler eine), Universität (ab 30 geeigneten Schülern) und
    /// Rathaus bauen; Stellen für Lehrkräfte anpassen.
    pub(crate) fn plan_education(&mut self) {
        let mut pupils = 0usize;
        let mut students = 0usize;
        let mut qualified = 0usize;
        for r in self.residents.values() {
            match self.phase(r) {
                Phase::Schule => {
                    pupils += 1;
                    let t = self.traits(r);
                    if t.begabung >= 65 && t.ehrgeiz >= 50 {
                        qualified += 1;
                    }
                }
                Phase::Studium => students += 1,
                _ => {}
            }
        }
        if self.count_key(RATHAUS) == 0 && !self.residents.is_empty() {
            self.build_public(RATHAUS);
        }
        let schools = pupils.div_ceil(SCHUELER_JE_SCHULE);
        while self.count_key(SCHULE) < schools {
            if self.build_public(SCHULE).is_none() {
                break;
            }
            self.announce(Kat::Stadt, "Eine neue Schule hat eröffnet".into());
        }
        if self.count_key(UNI) == 0 && qualified >= UNI_AB && self.build_public(UNI).is_some() {
            self.announce(Kat::Stadt, "Die Universität hat eröffnet".into());
        }
        // Stellen: 1 Lehrkraft je 20 Schüler, 1 Dozent je 15 Studierende, Rathaus 8
        // plus die Sitze im Stadtrat
        let rat = self.politics.rat.len();
        let ids: Vec<(u32, String)> = self
            .buildings
            .values()
            .filter(|b| [SCHULE, UNI, RATHAUS].contains(&b.key.as_str()))
            .map(|b| (b.id, b.key.clone()))
            .collect();
        for (id, key) in ids {
            let n = self
                .residents
                .values()
                .filter(|r| r.schule == Some(id))
                .count();
            let jobs = match key.as_str() {
                SCHULE => (n.div_ceil(20)).max(2),
                UNI => (n.div_ceil(15)).max(3),
                _ => 8 + rat,
            } as u32;
            if let Some(b) = self.buildings.get_mut(&id) {
                b.jobs = jobs;
            }
        }
        let _ = students;
    }

    /// Schule bzw. Universität zuweisen, Ausbildung oder Studium festlegen.
    pub(crate) fn assign_education(&mut self, rid: u32) {
        let Some(r) = self.residents.get(&rid) else {
            return;
        };
        let phase = self.phase(r);
        let target = match phase {
            Phase::Schule => SCHULE,
            Phase::Studium => UNI,
            _ => {
                if r.schule.is_some() {
                    self.set_resident(rid, |r| r.schule = None);
                }
                return;
            }
        };
        let cur = r
            .schule
            .and_then(|s| self.buildings.get(&s))
            .map(|b| b.key.as_str());
        if cur == Some(target) {
            return;
        }
        let best = self
            .buildings
            .values()
            .filter(|b| b.key == target)
            .map(|b| {
                (
                    b.id,
                    self.residents
                        .values()
                        .filter(|x| x.schule == Some(b.id))
                        .count(),
                )
            })
            .min_by_key(|x| x.1)
            .map(|x| x.0);
        self.set_resident(rid, |r| r.schule = best);
    }

    /// Stündlich: Übergänge zwischen den Lebensphasen.
    pub(crate) fn life_hour(&mut self) {
        self.note_population();
        let uni = self.count_key(UNI) > 0;
        let ids: Vec<u32> = self.residents.keys().copied().collect();
        for rid in ids {
            let Some(r) = self.residents.get(&rid) else {
                continue;
            };
            let phase = self.phase(r);
            let age = self.age_days(r);
            let k = self.youth_scale(r);
            // Mit Schulende fällt die Wahl: Studium oder Ausbildung
            if (phase == Phase::Ausbildung || phase == Phase::Studium)
                && !r.studium
                && age < SCHULE_ENDE * k + 0.25
                && uni
            {
                let mut copy = r.clone();
                self.decide_education(&mut copy, true);
                let (s, d) = (copy.studium, copy.bildung_tage);
                self.set_resident(rid, |r| {
                    r.studium = s;
                    r.bildung_tage = d;
                });
            }
            self.assign_education(rid);
        }
    }

    // ======================================================================= Tageslauf
    /// Einmal am Tag: Ehen, Trennungen, Geburten, Adoptionen, Auszüge, früher Tod,
    /// Reisende, Rekorde und Aussterben.
    pub(crate) fn life_day(&mut self) {
        self.social_day();
        self.marriages_and_separations();
        self.births();
        self.move_outs();
        self.early_deaths();
        let now = self.sim_ms;
        self.life.reisende.retain(|r| r.tod > now);
        self.note_population();
        let (g, t) = (self.day_acc.geburten, self.day_acc.tode);
        if g < t {
            self.life.minus_tage += 1;
        } else {
            self.life.minus_tage = 0;
        }
        if self.life.minus_tage == WARNUNG_TAGE {
            self.announce(
                Kat::Leben,
                format!(
                    "Achtung: seit {WARNUNG_TAGE} Tagen sterben mehr Einwohner, als geboren werden"
                ),
            );
        }
        self.check_extinction();
        let familie = self
            .residents
            .values()
            .map(|r| (r.kinder.len(), r))
            .max_by_key(|x| x.0)
            .map(|(n, r)| (n as f64, format!("{} {}", r.vn, r.nn)));
        if let Some((n, name)) = familie {
            if n > self.life.groesste_familie.wert {
                self.life.groesste_familie = Rekord { name, wert: n };
            }
        }
    }

    /// Höchste Einwohnerzahl und ihren Zeitpunkt merken (Wendepunkt der Endauswertung).
    pub(crate) fn note_population(&mut self) {
        if self.residents.len() > self.life.hoechstzahl {
            self.life.hoechstzahl = self.residents.len();
            self.life.hoechst_t = self.sim_ms;
        }
    }

    pub(crate) fn check_extinction(&mut self) {
        if self.residents.is_empty()
            && self.life.ausgestorben.is_none()
            && self.life.hoechstzahl > 0
        {
            self.life.ausgestorben = Some(self.sim_ms);
            self.announce(Kat::Leben, "Die Stadt ist ausgestorben".into());
            self.emit(Event::Ende {});
        }
    }

    fn couples(&self) -> Vec<(u32, u32)> {
        self.residents
            .values()
            .filter_map(|r| r.partner.filter(|p| *p > r.id).map(|p| (r.id, p)))
            .filter(|(_, p)| self.residents.contains_key(p))
            .collect()
    }

    fn marriages_and_separations(&mut self) {
        let now = self.sim_ms;
        for (a, b) in self.couples() {
            let naehe = self.social.get(a, b);
            if naehe < 30.0 {
                self.separate(a, b);
                continue;
            }
            // ein Umzug an der Höchstzahl kann ein Paar weiter oben schon fortgeschickt haben
            let (Some(ra), Some(rb)) = (self.residents.get(&a), self.residents.get(&b)) else {
                continue;
            };
            if ra.stand != Familienstand::Beziehung {
                continue;
            }
            let together = ra.home.is_some() && ra.home == rb.home;
            // nach einem Tag mit Nähe ab 60 ziehen Paare zusammen
            if !together && now - ra.paar_seit >= ZUSAMMEN_NACH_TAGEN * DAY && naehe >= 60.0 {
                self.move_together(a, b);
                continue;
            }
            let ok = now - ra.paar_seit >= EHE_NACH_TAGEN * DAY
                && naehe >= 75.0
                && self.traits(ra).familie >= 30
                && self.traits(rb).familie >= 30
                && self.phase(ra) == Phase::Beruf
                && self.phase(rb) == Phase::Beruf;
            if ok {
                self.marry(a, b);
            }
        }
    }

    /// Heirat: gemeinsamer Nachname, Zusammenzug in eine Wohnung des Paars oder eine größere.
    pub(crate) fn marry(&mut self, a: u32, b: u32) {
        let nn = self.residents[&a].nn.clone();
        let now = self.sim_ms;
        for id in [a, b] {
            self.set_resident(id, |r| {
                r.stand = Familienstand::Verheiratet;
                r.nn = nn.clone();
                if r.paar_seit == 0.0 {
                    r.paar_seit = now;
                }
            });
        }
        self.move_together(a, b);
        let names = format!(
            "{} und {} {}",
            self.residents[&a].vn, self.residents[&b].vn, nn
        );
        self.push_entry(Kat::Leben, format!("Hochzeit: {names}"), Some(a), None);
        for id in [a, b] {
            if self.visible.contains_key(&id) {
                self.show_emote(id, "verliebt", 7000.0);
            }
        }
    }

    /// Zusammenziehen: in die Wohnung von a oder b, wenn Platz ist, sonst eine größere.
    pub(crate) fn move_together(&mut self, a: u32, b: u32) {
        let mut ids = self.household(a);
        for x in self.household(b) {
            if !ids.contains(&x) {
                ids.push(x);
            }
        }
        // in die Wohnung von a oder b, wenn Platz ist, sonst eine größere
        let need_from = |home: Option<u32>, s: &Simulation| -> Option<u32> {
            let h = home?;
            let bld = s.buildings.get(&h)?;
            let staying = ids
                .iter()
                .filter(|i| s.residents[i].home == Some(h))
                .count();
            let free = s.capacity(bld.level).saturating_sub(bld.bewohner.len());
            (free + staying >= ids.len() && bld.kind == BuildingKind::Wohnen).then_some(h)
        };
        let home = need_from(self.residents[&a].home, self)
            .or_else(|| need_from(self.residents[&b].home, self))
            .or_else(|| self.find_home(ids.len(), None, !self.at_limit()));
        if let Some(h) = home {
            self.move_into(&ids, h);
        }
    }

    pub(crate) fn separate(&mut self, a: u32, b: u32) {
        let now = self.sim_ms;
        let married = self.residents[&a].stand == Familienstand::Verheiratet;
        self.note_marriage_record(a, b);
        for id in [a, b] {
            self.set_resident(id, |r| {
                r.partner = None;
                r.stand = Familienstand::Getrennt;
                r.trauer = now;
                r.paar_seit = 0.0;
                r.antrag = 0.0;
            });
            if self.visible.contains_key(&id) {
                self.show_emote(id, "liebeskummer", 6000.0);
            }
        }
        // Wohnen beide zusammen, zieht b aus (Kinder bleiben in der Wohnung)
        let (ha, hb) = (self.residents[&a].home, self.residents[&b].home);
        if ha.is_some() && ha == hb {
            let mover = if self.residents[&b].kinder.is_empty() {
                b
            } else {
                a
            };
            self.leave_home(mover);
        }
        if married {
            self.push_news(
                Kat::Leben,
                format!(
                    "Trennung: {} und {}",
                    self.residents[&a].vn, self.residents[&b].vn
                ),
            );
        }
    }

    /// Eigene Wohnung suchen; an der Höchstzahl oder in einer vollen Stadt wird ausgewandert.
    pub(crate) fn leave_home(&mut self, rid: u32) -> bool {
        let prefer = self
            .residents
            .get(&rid)
            .and_then(|r| r.home)
            .and_then(|h| self.buildings.get(&h))
            .map(|b| b.d);
        let current = self.residents.get(&rid).and_then(|r| r.home);
        match self.housing_for(1, prefer, !self.at_limit(), current) {
            Some(h) if Some(h) != current => {
                self.move_into(&[rid], h);
                true
            }
            _ => {
                // an der Höchstzahl sofort, in einer vollen Stadt (kein Bauplatz mehr)
                // nach und nach (20 % am Tag)
                if self.at_limit() || self.rng.chance(AUSWANDERN_VOLL) {
                    self.emigrate(&[rid]);
                }
                false
            }
        }
    }

    fn note_marriage_record(&mut self, a: u32, b: u32) {
        let (Some(ra), Some(rb)) = (self.residents.get(&a), self.residents.get(&b)) else {
            return;
        };
        if ra.stand != Familienstand::Verheiratet || ra.paar_seit == 0.0 {
            return;
        }
        let tage = (self.sim_ms - ra.paar_seit) / DAY;
        if tage > self.life.laengste_ehe.wert {
            self.life.laengste_ehe = Rekord {
                name: format!("{} und {} {}", ra.vn, rb.vn, ra.nn),
                wert: r1(tage),
            };
        }
    }

    /// Geburten: Paar zusammen, beide fruchtbar, Kinderwunsch offen, Platz, 25 % je Tag.
    /// Gleichgeschlechtliche Paare stellen einen Adoptionsantrag im Rathaus.
    fn births(&mut self) {
        if self.perf.gedrosselt {
            return;
        }
        let now = self.sim_ms;
        for (a, b) in self.couples() {
            // an der Höchstzahl wandern Haushalte für ihr Kind aus: dann fehlt ein Paar der Liste
            let (Some(ra), Some(rb)) = (self.residents.get(&a), self.residents.get(&b)) else {
                continue;
            };
            let together = ra.home.is_some() && ra.home == rb.home;
            let settled = ra.stand == Familienstand::Verheiratet
                || (together && now - ra.paar_seit >= EHE_NACH_TAGEN * DAY);
            if !settled || !together || !self.fertile(ra) || !self.fertile(rb) {
                continue;
            }
            let shared = ra.kinder.iter().filter(|k| rb.kinder.contains(k)).count();
            if shared >= self.couple_wish(ra, rb) {
                continue;
            }
            // Abstand zum letzten Kind (0 = noch keins)
            let last = ra.letztes_kind.max(rb.letztes_kind);
            if last != 0.0 && now - last < GEBURT_ABSTAND_TAGE * DAY {
                continue;
            }
            let same_sex = ra.w == rb.w;
            if same_sex {
                self.adoption(a, b);
                continue;
            }
            if !self.rng.chance(GEBURT_CHANCE) {
                continue;
            }
            if self.make_room(a, b) {
                self.birth(a, b);
            }
        }
    }

    /// Platz für ein Kind schaffen: freier Platz in der Wohnung oder Umzug des
    /// Haushalts in eine größere. An der Höchstzahl wandert das Paar aus.
    fn make_room(&mut self, a: u32, b: u32) -> bool {
        let Some(home) = self.residents[&a].home else {
            return false;
        };
        if let Some(bld) = self.buildings.get(&home) {
            if bld.bewohner.len() < self.capacity(bld.level) {
                return true;
            }
        }
        let ids = self.household(a);
        let d = self.buildings.get(&home).map(|b| b.d);
        match self.find_home(ids.len() + 1, d, !self.at_limit()) {
            Some(h) if h != home => {
                self.move_into(&ids, h);
                true
            }
            _ => {
                if self.at_limit() {
                    let mut all = ids;
                    if !all.contains(&b) {
                        all.push(b);
                    }
                    self.emigrate(&all);
                }
                false
            }
        }
    }

    /// Geburt eines Kindes des Paars (a, b) in ihrer Wohnung.
    pub(crate) fn birth(&mut self, a: u32, b: u32) -> Option<u32> {
        let (ra, rb) = (
            self.residents.get(&a)?.clone(),
            self.residents.get(&b)?.clone(),
        );
        let home = ra.home?;
        let eig = self.inherit_traits(&self.traits(&ra), &self.traits(&rb));
        let female = self.rng.chance(0.5);
        let mut c = self.make_resident(female, eig, Some(ra.nn.clone()));
        c.eltern = vec![a, b];
        c.gen = ra.gen.max(rb.gen) + 1;
        let w = self.inherit_werte(&c, &ra, &rb);
        if let Some(e) = c.eig.as_mut() {
            e.werte = Some(w);
        }
        let cid = c.id;
        let now = self.sim_ms;
        for p in [a, b] {
            self.set_resident(p, |r| {
                r.kinder.push(cid);
                r.letztes_kind = now;
            });
        }
        self.add_resident(c, home);
        self.day_acc.geburten += 1;
        self.life.geburten_gesamt += 1;
        self.building_emote(home, "freuen", 5000.0);
        Some(cid)
    }

    /// Zur Adoption freigegeben: Waisen vor dem Berufsstart (beide Eltern gestorben).
    pub fn adoptable(&self) -> Vec<u32> {
        self.residents
            .values()
            .filter(|r| self.phase(r) < Phase::Beruf)
            .filter(|r| {
                !r.eltern.is_empty() && r.eltern.iter().all(|p| !self.residents.contains_key(p))
            })
            .map(|r| r.id)
            .collect()
    }

    fn adoption(&mut self, a: u32, b: u32) {
        let now = self.sim_ms;
        if self.residents[&a].antrag == 0.0 {
            self.set_resident(a, |r| r.antrag = now.max(1.0));
            let text = format!(
                "{} und {} stellen im Rathaus einen Antrag auf Adoption",
                self.residents[&a].vn, self.residents[&b].vn
            );
            self.push_entry(Kat::Leben, text, Some(a), None);
            return;
        }
        if let Some(kid) = self.adoptable().into_iter().next() {
            if !self.make_room(a, b) {
                return;
            }
            let Some(home) = self.residents[&a].home else {
                return;
            };
            self.move_into(&[kid], home);
            let nn = self.residents[&a].nn.clone();
            for p in [a, b] {
                self.set_resident(p, |r| {
                    r.kinder.push(kid);
                    r.letztes_kind = now;
                    r.antrag = 0.0;
                });
            }
            self.set_resident(kid, |r| {
                r.eltern = vec![a, b];
                r.nn = nn;
            });
            self.push_news(
                Kat::Leben,
                format!(
                    "Adoption: {} lebt jetzt bei {} und {}",
                    self.residents[&kid].vn, self.residents[&a].vn, self.residents[&b].vn
                ),
            );
            return;
        }
        // nach 2 Tagen ohne Kind: künstliche Befruchtung, wenn erforscht
        let waited = now - self.residents[&a].antrag >= ADOPTION_WARTEN_TAGE * DAY;
        if waited
            && self.effect(Ziel::KuenstlicheBefruchtung) > 0.0
            && self.rng.chance(GEBURT_CHANCE)
            && self.make_room(a, b)
        {
            self.set_resident(a, |r| r.antrag = 0.0);
            self.birth(a, b);
        }
    }

    /// Mit Berufsstart sucht man eine eigene Wohnung (täglich neu, solange keine frei ist).
    fn move_outs(&mut self) {
        let candidates: Vec<u32> = self
            .residents
            .values()
            .filter(|r| self.phase(r) == Phase::Beruf && r.partner.is_none())
            .filter(|r| {
                r.home.is_some()
                    && r.eltern
                        .iter()
                        .any(|p| self.residents.get(p).is_some_and(|pr| pr.home == r.home))
            })
            .map(|r| r.id)
            .collect();
        for rid in candidates {
            if self.leave_home(rid) && self.visible.contains_key(&rid) {
                self.show_emote(rid, "freuen", 4000.0);
            }
        }
    }

    /// Früher Tod nur bei Fitness unter 20 (0,5 % am Tag); Kinder und Schüler sterben nicht.
    fn early_deaths(&mut self) {
        let now = self.sim_ms;
        let ids: Vec<u32> = self
            .residents
            .values()
            .filter(|r| self.traits(r).fitness < 20 && self.phase(r) > Phase::Schule)
            .map(|r| r.id)
            .collect();
        for rid in ids {
            if self.rng.chance(0.005) {
                self.set_resident(rid, |r| r.tod = r.tod.min(now));
            }
        }
    }

    /// Auswandern: die Personen verlassen die Stadt und warten als Reisende auf eine Folgestadt.
    /// Ist die Obergrenze an Städten erreicht (`cfg.auswandern` aus), bleibt jeder, wo er ist.
    pub(crate) fn emigrate(&mut self, ids: &[u32]) {
        if !self.cfg.auswandern {
            return;
        }
        let gruppe = ids.first().copied().unwrap_or(0);
        // erst alle erfassen: das Entfernen löst Partner- und Elternverbindungen
        let mut leaving = Vec::new();
        for id in ids {
            let Some(r) = self.residents.get(id) else {
                continue;
            };
            leaving.push(Reisender {
                vn: r.vn.clone(),
                nn: r.nn.clone(),
                w: r.w,
                geb: r.geb,
                tod: r.tod,
                eig: r.eig,
                id: r.id,
                gruppe,
                partner: r.partner.filter(|p| ids.contains(p)),
                stand: r.stand,
                eltern: r.eltern.clone(),
                gen: r.gen,
            });
        }
        for r in leaving {
            self.remove_resident(r.id, false);
            self.day_acc.auswanderer += 1;
            self.life.auswanderer_gesamt += 1;
            self.life.reisende.push(r);
        }
        if !ids.is_empty() {
            self.push_news(
                Kat::Leben,
                format!(
                    "{} Einwohner wandern aus und warten auf eine Folgestadt",
                    ids.len()
                ),
            );
        }
    }

    /// Wird beim Tod aufgerufen: Rekorde, Witwenstand, Waisen.
    pub(crate) fn note_death(&mut self, rid: u32) {
        let Some(r) = self.residents.get(&rid) else {
            return;
        };
        let age = self.age_days(r);
        let name = format!("{} {}", r.vn, r.nn);
        if age > self.life.aeltester.wert {
            self.life.aeltester = Rekord {
                name,
                wert: r1(age),
            };
        }
        let (partner, married) = (r.partner, r.stand == Familienstand::Verheiratet);
        if let Some(p) = partner {
            self.note_marriage_record(rid, p);
            self.set_resident(p, |pr| {
                if married {
                    pr.stand = Familienstand::Verwitwet;
                } else {
                    pr.stand = Familienstand::Ledig;
                }
            });
        }
        self.life.tode_gesamt += 1;
    }
}

impl Simulation {
    /// Endauswertung (Spezifikation Einwohner, Frage 12): Eckdaten, Rekorde, Verlauf,
    /// Technologie und Wendepunkt. Vor dem Aussterben ein Zwischenstand.
    pub fn final_report(&self) -> serde_json::Value {
        use serde_json::json;
        let tage = &self.history.tage;
        let n = self.life.hoechstzahl.max(self.residents.len());
        let tag = (self.life.hoechst_t / DAY).floor() as i64 + 1;
        let wann = if self.life.hoechst_t <= 0.0 {
            "Bei der Gründung".to_string()
        } else {
            format!("Am Tag {tag}")
        };
        let danach = if self.life.ausgestorben.is_some() {
            "; danach überwogen die Tode."
        } else {
            "."
        };
        let wendepunkt = (n > 0).then(|| {
            json!({
                "tag": tag,
                "einwohner": n,
                "text": format!("{wann} lebten mit {n} Einwohnern die meisten Menschen in der Stadt{danach}"),
            })
        });
        let verlauf: Vec<serde_json::Value> = tage
            .iter()
            .map(|d| {
                json!({
                    "tag": d.tag,
                    "einwohner": d.einwohner,
                    "geburten": d.geburten,
                    "tode": d.tode,
                    "zufriedenheit": d.zufriedenheit,
                })
            })
            .collect();
        let erforscht: Vec<&str> = self
            .research
            .erforscht
            .iter()
            .filter_map(|id| super::tech::get(id).map(|st| st.name))
            .collect();
        let ende = self.life.ausgestorben.unwrap_or(self.sim_ms);
        json!({
            "stadt": self.cfg.stadt_name,
            "ausgestorben": self.life.ausgestorben.is_some(),
            "gegruendet": self.founded,
            "eckdaten": {
                "tage": crate::util::r1(ende / DAY),
                "jahre": crate::util::r1(ende / self.cfg.jahr_ms),
                "einwohner": self.residents.len(),
                "hoechsteEinwohnerzahl": self.life.hoechstzahl.max(self.residents.len()),
                "geburten": self.life.geburten_gesamt,
                "tode": self.life.tode_gesamt,
                "auswanderer": self.life.auswanderer_gesamt,
                "reisende": self.life.reisende.len(),
                "generationen": self.life.generationen,
            },
            "rekorde": {
                "aeltester": { "name": self.life.aeltester.name, "tage": self.life.aeltester.wert },
                "laengsteEhe": { "name": self.life.laengste_ehe.name, "tage": self.life.laengste_ehe.wert },
                "groessteFamilie": { "name": self.life.groesste_familie.name, "kinder": self.life.groesste_familie.wert },
            },
            "technologie": {
                "erforscht": erforscht.len(),
                "gesamt": super::tech::STAGES.len(),
                "zuletzt": erforscht.iter().rev().take(5).collect::<Vec<_>>(),
            },
            "wendepunkt": wendepunkt,
            "verlauf": verlauf,
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::config::{ZuzugModus, DAY};
    use crate::sim::model::*;
    use crate::sim::testutil::{cfg, quiet_sim, sim};
    use crate::sim::Simulation;

    fn city(n: usize, seed: u32) -> Simulation {
        let mut c = cfg(seed);
        c.start_einwohner = n;
        c.zuzug_modus = ZuzugModus::Aus;
        let mut s = quiet_sim(c);
        s.init(None);
        s
    }

    fn adult_pair(s: &mut Simulation, wa: bool, wb: bool) -> (u32, u32) {
        let mut ids = Vec::new();
        for w in [wa, wb] {
            let mut eig = s.random_traits();
            eig.familie = 90;
            eig.fitness = 60;
            let mut r = s.make_resident(w, eig, None);
            let start = s.career_start_days(&r);
            s.set_age(&mut r, start + 2.0);
            let home = s.find_home(4, None, true).unwrap();
            ids.push(s.add_resident(r, home));
        }
        let (a, b) = (ids[0], ids[1]);
        let home = s.residents[&a].home.unwrap();
        s.move_into(&[b], home);
        for (x, y) in [(a, b), (b, a)] {
            s.set_resident(x, |r| {
                r.partner = Some(y);
                r.stand = Familienstand::Verheiratet;
                r.paar_seit = 1.0;
            });
        }
        s.social.set(a, b, 90.0);
        (a, b)
    }

    mod phase {
        use super::*;

        #[test]
        fn day_7_is_school_and_day_3_is_childhood() {
            let mut s = sim(1);
            let eig = s.random_traits();
            let mut r = s.make_resident(true, eig, None);
            s.set_age(&mut r, 7.0);
            assert_eq!(s.phase(&r), Phase::Schule);
            s.set_age(&mut r, 3.0);
            assert_eq!(s.phase(&r), Phase::Kind);
        }

        #[test]
        fn career_until_85_percent_then_retirement() {
            let mut s = sim(1);
            let eig = s.random_traits();
            let mut r = s.make_resident(false, eig, None);
            r.studium = false;
            r.bildung_tage = 4.0;
            let ld = s.lifespan_days(&r);
            s.set_age(&mut r, 18.0);
            assert_eq!(s.phase(&r), Phase::Ausbildung);
            s.set_age(&mut r, 21.0);
            assert_eq!(s.phase(&r), Phase::Beruf);
            s.set_age(&mut r, ld * 0.86);
            assert_eq!(s.phase(&r), Phase::Rente);
        }

        #[test]
        fn short_lives_shrink_the_youth() {
            let mut c = cfg(2);
            c.lebensdauer_min_ms = 20.0 * DAY;
            c.lebensdauer_max_ms = 20.0 * DAY;
            let mut s = quiet_sim(c);
            s.init(None);
            let eig = s.random_traits();
            let mut r = s.make_resident(true, eig, None);
            s.set_age(&mut r, 7.0);
            // halbe Jugend: Schule endet mit Tag 8, Beruf spätestens ab Tag 10,5
            assert_eq!(s.phase(&r), Phase::Schule);
            s.set_age(&mut r, 11.0);
            assert_eq!(s.phase(&r), Phase::Beruf);
        }
    }

    mod couple_wish {
        use super::*;

        fn pair(s: &mut Simulation, familie: u8, glueck: f64) -> (Resident, Resident) {
            let mut eig = s.random_traits();
            eig.familie = familie;
            let mut a = s.make_resident(true, eig, None);
            let mut b = s.make_resident(false, eig, None);
            a.glueck = glueck;
            b.glueck = glueck;
            (a, b)
        }

        #[test]
        fn happy_couples_want_one_child_more() {
            let mut s = sim(15);
            let (a, b) = pair(&mut s, 50, 60.0);
            let normal = s.couple_wish(&a, &b);
            let (mut c, mut d) = pair(&mut s, 50, 80.0);
            c.id = a.id;
            d.id = b.id;
            assert_eq!(s.couple_wish(&c, &d), normal + 1);
        }

        #[test]
        fn unhappy_couples_want_less_and_nobody_more_than_five() {
            let mut s = sim(15);
            let (a, b) = pair(&mut s, 50, 60.0);
            let normal = s.couple_wish(&a, &b);
            let (mut c, mut d) = pair(&mut s, 50, 30.0);
            c.id = a.id;
            d.id = b.id;
            assert_eq!(s.couple_wish(&c, &d), normal - 1);
            let (e, f) = pair(&mut s, 100, 90.0);
            assert!(s.couple_wish(&e, &f) <= 5);
        }
    }

    mod inherit_traits {
        use super::*;

        #[test]
        fn gifted_parents_have_mostly_gifted_children() {
            let mut s = sim(16);
            let mut p = s.random_traits();
            p.begabung = 90;
            let avg = (0..300)
                .map(|_| f64::from(s.inherit_traits(&p, &p).begabung))
                .sum::<f64>()
                / 300.0;
            assert!(avg > 75.0, "{avg}");
        }

        #[test]
        fn average_parents_still_have_some_exceptional_children() {
            let mut s = sim(16);
            let mut p = s.random_traits();
            p.begabung = 50;
            let high = (0..300)
                .filter(|_| s.inherit_traits(&p, &p).begabung >= 75)
                .count();
            assert!(high >= 10, "{high}");
        }
    }

    mod draw_lifespan_days {
        use super::*;

        #[test]
        fn lifespan_lies_between_60_and_100_days() {
            let mut s = sim(3);
            for f in [0, 50, 100] {
                for _ in 0..50 {
                    let d = s.draw_lifespan_days(f);
                    assert!((60.0..=100.0).contains(&d), "{d}");
                }
            }
        }

        #[test]
        fn fitness_and_research_lengthen_life() {
            let mut s = sim(3);
            let avg = |s: &mut Simulation, f| {
                (0..200).map(|_| s.draw_lifespan_days(f)).sum::<f64>() / 200.0
            };
            let (low, high) = (avg(&mut s, 0), avg(&mut s, 100));
            assert!(high > low + 15.0);
            crate::sim::testutil::learn(&mut s, &["M1"]);
            assert!(avg(&mut s, 100) > high * 1.03);
        }
    }

    mod populate_start {
        use super::*;

        #[test]
        fn start_population_lives_in_households_with_all_phases() {
            let s = city(300, 4);
            assert_eq!(s.residents.len(), 300);
            let st = s.compute_stats();
            assert!(st.alter.iter().all(|n| *n > 0), "{:?}", st.alter);
            assert!(s.residents.values().all(|r| r.home.is_some()));
            let kids: Vec<&Resident> = s
                .residents
                .values()
                .filter(|r| !r.eltern.is_empty())
                .collect();
            assert!(!kids.is_empty());
            for k in kids {
                let p = &s.residents[&k.eltern[0]];
                assert_eq!(p.home, k.home);
                assert!(p.kinder.contains(&k.id));
            }
        }

        #[test]
        fn couples_are_mutual_and_pupils_have_a_school() {
            let s = city(300, 5);
            for r in s.residents.values() {
                if let Some(p) = r.partner {
                    assert_eq!(s.residents[&p].partner, Some(r.id));
                }
                if s.phase(r) == Phase::Schule {
                    let school = r.schule.expect("Schüler ohne Schule");
                    assert_eq!(s.buildings[&school].key, "schule");
                }
            }
            assert_eq!(s.count_key("rathaus"), 1);
        }
    }

    mod births {
        use super::*;

        #[test]
        fn a_couple_sent_away_earlier_in_the_same_round_is_skipped() {
            // Paar (a, b) mit Tochter c in der Ausbildung; c hat einen Partner d in derselben
            // Wohnung. An der Höchstzahl wandert der Haushalt von a für ein Kind aus, c mit
            // ihm: das Paar (c, d) steht danach noch in der Liste dieser Runde.
            let mut s = city(0, 8);
            let (a, b) = adult_pair(&mut s, true, false);
            let home = s.residents[&a].home.unwrap();
            let mut eig = s.random_traits();
            eig.familie = 90;
            let mut c = s.make_resident(true, eig, None);
            let start = s.career_start_days(&c);
            s.set_age(&mut c, start - 30.0);
            c.eltern = vec![a, b];
            let c = s.add_resident(c, home);
            let mut d = s.make_resident(false, eig, None);
            s.set_age(&mut d, start + 1.0);
            let d = s.add_resident(d, home);
            for (x, y) in [(c, d), (d, c)] {
                s.set_resident(x, |r| {
                    r.partner = Some(y);
                    r.stand = Familienstand::Beziehung;
                    r.paar_seit = 1.0;
                });
            }
            for p in [a, b] {
                s.set_resident(p, |r| r.kinder.push(c));
            }
            assert!(s.household(a).contains(&c));
            assert!(s.phase(&s.residents[&c]) < Phase::Beruf);
            // alle Wohnungen voll, keine neuen: an der Höchstzahl
            let homes: Vec<u32> = s
                .buildings
                .values()
                .filter(|b| b.kind == BuildingKind::Wohnen)
                .map(|b| b.id)
                .collect();
            for h in homes {
                loop {
                    let b = &s.buildings[&h];
                    if b.bewohner.len() >= s.capacity(b.level) {
                        break;
                    }
                    let eig = s.random_traits();
                    let mut r = s.make_resident(true, eig, None);
                    s.set_age(&mut r, 40.0);
                    s.add_resident(r, h);
                }
            }
            s.perf.limit_einwohner = s.residents.len() as f64;
            for _ in 0..25 {
                if !s.residents.contains_key(&a) {
                    break;
                }
                s.sim_ms += DAY;
                s.births();
            }
            assert!(
                !s.residents.contains_key(&a),
                "der Haushalt ist ausgewandert"
            );
            assert!(!s.residents.contains_key(&c));
            assert_eq!(s.residents[&d].partner, None);
        }

        #[test]
        fn birth_needs_a_partner_and_inherits_from_both() {
            let mut s = city(0, 6);
            let (a, b) = adult_pair(&mut s, true, false);
            let kid = s.birth(a, b).unwrap();
            let k = &s.residents[&kid];
            assert_eq!(k.eltern, vec![a, b]);
            assert_eq!(k.home, s.residents[&a].home);
            assert_eq!(s.phase(k), Phase::Kind);
            assert_eq!(s.day_acc.geburten, 1);
            // ohne Partner gibt es keine Geburt
            let single = s
                .residents
                .values()
                .find(|r| r.partner.is_none())
                .map(|r| r.id);
            assert!(
                single.is_none()
                    || s.couples()
                        .iter()
                        .all(|(x, y)| *x != single.unwrap() && *y != single.unwrap())
            );
        }

        #[test]
        fn couples_with_family_wish_get_children_over_days() {
            let mut total = 0;
            for seed in [7, 17, 27] {
                let mut s = city(0, seed);
                let (a, b) = adult_pair(&mut s, true, false);
                for _ in 0..20 {
                    s.sim_ms += DAY;
                    s.births();
                }
                let n = s.residents[&a].kinder.len();
                // Kinderwunsch höchstens 5 (glückliche Paare eins mehr)
                assert!(n <= 5, "{n} Kinder");
                assert_eq!(s.residents[&b].kinder.len(), n);
                total += n;
            }
            assert!(total >= 4, "{total} Kinder bei 3 Paaren");
        }

        #[test]
        fn same_sex_couple_applies_for_adoption_and_takes_an_orphan() {
            let mut s = city(0, 8);
            let (a, b) = adult_pair(&mut s, true, true);
            // Waise: Kind, dessen Eltern nicht mehr leben
            let eig = s.random_traits();
            let mut orphan = s.make_resident(false, eig, None);
            s.set_age(&mut orphan, 4.0);
            orphan.eltern = vec![999_998, 999_999];
            let home = s.find_home(1, None, true).unwrap();
            let oid = s.add_resident(orphan, home);
            s.sim_ms += 3.0 * DAY;
            s.births();
            assert!(s.residents[&a].antrag > 0.0);
            s.sim_ms += DAY;
            s.births();
            assert_eq!(s.residents[&oid].eltern, vec![a, b]);
            assert_eq!(s.residents[&oid].home, s.residents[&a].home);
        }
    }

    mod marriages_and_separations {
        use super::*;

        #[test]
        fn close_couple_moves_in_first_and_marries_after_three_days() {
            let mut s = city(0, 9);
            let (a, b) = adult_pair(&mut s, true, false);
            let other = s.find_home(4, None, true).unwrap();
            s.move_into(&[b], other);
            let since = s.sim_ms;
            for x in [a, b] {
                s.set_resident(x, |r| {
                    r.stand = Familienstand::Beziehung;
                    r.paar_seit = since;
                });
            }
            s.sim_ms += 4.0 * DAY;
            s.social.set(a, b, 80.0);
            for x in [a, b] {
                let start = s.career_start_days(&s.residents[&x]);
                let mut r = s.residents[&x].clone();
                s.set_age(&mut r, start + 1.0);
                s.residents.insert(x, r);
            }
            s.marriages_and_separations();
            assert_eq!(s.residents[&a].home, s.residents[&b].home);
            assert_eq!(s.residents[&a].stand, Familienstand::Beziehung);
            s.marriages_and_separations();
            assert_eq!(s.residents[&a].stand, Familienstand::Verheiratet);
            assert_eq!(s.residents[&a].nn, s.residents[&b].nn);
        }

        #[test]
        fn couple_below_30_closeness_separates() {
            let mut s = city(0, 10);
            let (a, b) = adult_pair(&mut s, true, false);
            s.social.set(a, b, 20.0);
            s.marriages_and_separations();
            assert_eq!(s.residents[&a].partner, None);
            assert_eq!(s.residents[&b].stand, Familienstand::Getrennt);
            assert_ne!(s.residents[&a].home, s.residents[&b].home);
        }
    }

    mod check_extinction {
        use super::*;

        #[test]
        fn last_death_triggers_the_final_report() {
            let mut s = city(20, 11);
            let ids: Vec<u32> = s.residents.keys().copied().collect();
            for id in ids {
                s.set_resident(id, |r| r.tod = 0.0);
            }
            s.sim_ms += 1.0;
            s.deaths();
            assert!(s.residents.is_empty());
            assert!(s.life.ausgestorben.is_some());
            assert!(s.outbox.iter().any(|e| matches!(e, Event::Ende {})));
            let report = s.final_report();
            assert_eq!(report["eckdaten"]["hoechsteEinwohnerzahl"], 20);
        }

        #[test]
        fn empty_new_city_is_not_extinct() {
            let mut s = city(0, 12);
            s.check_extinction();
            assert!(s.life.ausgestorben.is_none());
        }
    }

    mod emigrate {
        use super::*;

        #[test]
        fn at_the_limit_a_young_adult_without_home_emigrates() {
            let mut s = city(200, 13);
            s.perf.limit_einwohner = s.residents.len() as f64;
            // alle Wohnungen voll machen
            let ids: Vec<u32> = s
                .buildings
                .values()
                .filter(|b| b.kind == BuildingKind::Wohnen)
                .map(|b| b.id)
                .collect();
            for id in ids {
                let cap = s.capacity(s.buildings[&id].level);
                let b = s.buildings.get_mut(&id).unwrap();
                while b.bewohner.len() < cap {
                    b.bewohner.push(0);
                }
            }
            let rid = *s.residents.keys().next().unwrap();
            let before = s.residents.len();
            assert!(!s.leave_home(rid));
            assert_eq!(s.residents.len(), before - 1);
            assert_eq!(s.life.reisende.len(), 1);
            assert_eq!(s.day_acc.auswanderer, 1);
        }

        #[test]
        fn travellers_age_and_can_die_on_the_way() {
            let mut s = city(50, 14);
            let rid = *s.residents.keys().next().unwrap();
            s.emigrate(&[rid]);
            assert_eq!(s.life.reisende.len(), 1);
            s.life.reisende[0].tod = s.sim_ms;
            s.sim_ms += 1.0;
            s.life_day();
            assert!(s.life.reisende.is_empty());
        }
    }
}
