//! Spielstand einer Stadt (JSON). Ab Version 4 liegt er mit allen Städten in einer
//! Weltdatei (`server::storage::SavedWorld`); der Inhalt je Stadt ist derselbe wie in
//! Version 3, daher lädt ein v3-Stand unverändert (Migration = Einpacken in die Welt).
//!
//! Spielstände der Node-Fassung laden unverändert. Neu sind die optionalen Felder
//! `wetter` (Zustand des Zufallswetters), `versorgung` (Lager, Müll, Bilanzen) und
//! `forschung` (erforschte Stufen, Punkte), `leben` (Reisende, Rekorde) und
//! `beziehungen` (Nähe je Paar); ältere Stände starten mit frischem Wetter,
//! gefülltem Lager, ohne Forschung, und ihre Einwohner bekommen Eigenschaften,
//! eine neue Lebensdauer (Restleben bleibt) und Bekannte im Viertel. Gebäude speichern
//! Katalogschlüssel und Variante statt Modellpfad (siehe `catalog::migrate`).
//! `wirtschaft` (ab M4) hält System, Kasse, Preisniveau und Gebäudezustand,
//! `katastrophen` (ab M5) die Stufen der vier Katastrophen, `kriminalitaet` Akten
//! und `politik` Stadtrat, Steuern, Gesetze und Anträge.

use super::crime::Crime;
use super::disaster::Disasters;
use super::economy::Economy;
use super::life::Life;
use super::model::*;
use super::paths::PathFinder;
use super::research::Research;
use super::social::Social;
use super::supply::Supply;
use super::transit::{SavedTransit, Transit};
use super::weather::WeatherModel;
use super::world::World;
use super::Simulation;
use crate::config::DAY;
use crate::util::r1;
use crate::util::rng::Rng;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const STATE_VERSION: u32 = 4;

/// Versionen, die `Simulation::init` lädt (3 = Node-Fassung und Rust bis M5).
pub fn supported_version(v: u32) -> bool {
    v == 3 || v == STATE_VERSION
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedState {
    pub version: u32,
    pub seed: u32,
    pub rng: u32,
    pub blocks: usize,
    pub founded: String,
    pub sim_ms: f64,
    pub next_rid: u32,
    pub next_bid: u32,
    pub roads: String,
    pub blocked: Vec<usize>,
    pub transit: SavedTransit,
    pub buildings: Vec<Building>,
    pub residents: Vec<Resident>,
    pub pollution: Vec<f64>,
    pub od_car: Vec<Vec<f64>>,
    pub od_prev: Vec<Vec<f64>>,
    #[serde(default)]
    pub tram_cooldown: BTreeMap<String, f64>,
    pub history: History,
    pub day_acc: DayAcc,
    pub mode_ema: ModeEma,
    pub immigration_acc: f64,
    pub emission_rate: f64,
    #[serde(default)]
    pub news: Vec<News>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wetter: Option<WeatherModel>,
    /// Versorgung (ab M2); ältere Stände starten mit gefülltem Lager
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub versorgung: Option<Supply>,
    /// Forschung (ab M3); ältere Stände starten ohne erforschte Stufen
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forschung: Option<Research>,
    /// Einwohnerleben (ab M3)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leben: Option<Life>,
    /// Beziehungen je Paar `[a, b, Nähe]` (ab M3)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beziehungen: Option<Vec<(u32, u32, f32)>>,
    /// Wirtschaft (ab M4); ältere Stände starten mit dem eingestellten System
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wirtschaft: Option<Economy>,
    /// Katastrophen (ab M5)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub katastrophen: Option<Disasters>,
    /// Kriminalität: Akten, offene Fälle, Sicherheit je Viertel (ab M5)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kriminalitaet: Option<Crime>,
    /// Politik: Stadtrat, Steuern, Gesetze, Anträge (ab M5); ältere Stände wählen
    /// beim nächsten Tagesabschluss
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub politik: Option<super::politics::Politics>,
}

fn matrix_ok(m: &[Vec<f64>]) -> bool {
    m.len() == 6 && m.iter().all(|r| r.len() == 6)
}

impl Simulation {
    pub fn serialize(&self) -> SavedState {
        SavedState {
            version: STATE_VERSION,
            seed: self.seed,
            rng: self.rng.state,
            blocks: self.blocks,
            founded: self.founded.clone(),
            sim_ms: self.sim_ms,
            next_rid: self.next_rid,
            next_bid: self.next_bid,
            roads: self.world.road_string(),
            blocked: self
                .world
                .plots
                .iter()
                .filter(|p| p.blocked)
                .map(|p| p.id)
                .collect(),
            transit: self.transit.save(),
            buildings: self
                .buildings
                .values()
                .map(|b| Building {
                    anwesend: 0,
                    ..b.clone()
                })
                .collect(),
            residents: self.residents.values().cloned().collect(),
            pollution: self.pollution.iter().map(|v| r1(f64::from(*v))).collect(),
            od_car: self.od_car.clone(),
            od_prev: self.od_prev.clone(),
            tram_cooldown: self.tram_cooldown.clone(),
            history: self.history.clone(),
            day_acc: self.day_acc.clone(),
            mode_ema: self.mode_ema.clone(),
            immigration_acc: self.immigration_acc,
            emission_rate: self.emission_rate,
            news: self.news.clone(),
            wetter: Some(self.weather.clone()),
            versorgung: Some(self.supply.clone()),
            forschung: Some(self.research.clone()),
            leben: Some(self.life.clone()),
            beziehungen: Some(self.social.to_saved()),
            wirtschaft: Some(self.economy.clone()),
            katastrophen: Some(self.disasters.clone()),
            kriminalitaet: Some(self.crime.clone()),
            politik: Some(self.politics.clone()),
        }
    }

    pub(crate) fn restore(&mut self, s: SavedState) -> Result<(), String> {
        if !(6..=super::expansion::KARTE_MAX_BLOECKE).contains(&s.blocks) {
            return Err(format!("ungültige Kartengröße {}", s.blocks));
        }
        if s.blocks != self.cfg.stadt_bloecke {
            (self.log)(&format!(
                "[sim] Karte mit {} Blöcken geladen (STADT_BLOECKE={} gilt nur für eine neue Stadt)",
                s.blocks, self.cfg.stadt_bloecke
            ));
        }
        self.seed = s.seed;
        self.rng = Rng::new(s.rng);
        self.blocks = s.blocks;
        self.world = World::new(s.blocks, &mut Rng::new(s.seed));
        self.sim_ms = s.sim_ms;
        self.founded = s.founded;
        self.next_rid = s.next_rid;
        self.next_bid = s.next_bid;
        self.world.set_roads_from_string(&s.roads);
        for id in &s.blocked {
            self.world
                .plots
                .get_mut(*id)
                .ok_or(format!("Grundstück {id} fehlt"))?
                .blocked = true;
        }
        self.transit = Transit::restore(&mut self.world, &s.transit);
        self.paths = PathFinder::new(&self.world);
        self.buildings.clear();
        for mut b in s.buildings {
            super::catalog::migrate(&mut b)?;
            let plot = self
                .world
                .plots
                .get_mut(b.plot)
                .ok_or(format!("Grundstück {} fehlt", b.plot))?;
            if b.level == 0 || b.level > 3 {
                return Err(format!("Gebäude {} mit Stufe {}", b.id, b.level));
            }
            plot.building_id = Some(b.id);
            for p in &b.extra {
                self.world
                    .plots
                    .get_mut(*p)
                    .ok_or(format!("Grundstück {p} fehlt"))?
                    .building_id = Some(b.id);
            }
            self.buildings.insert(b.id, b);
        }
        self.cells = self.world.size.div_ceil(5);
        self.pollution = if s.pollution.len() == self.cells * self.cells {
            s.pollution.iter().map(|v| *v as f32).collect()
        } else {
            vec![0.0; self.cells * self.cells]
        };
        if matrix_ok(&s.od_car) {
            self.od_car = s.od_car;
        }
        if matrix_ok(&s.od_prev) {
            self.od_prev = s.od_prev;
        }
        self.tram_cooldown = s.tram_cooldown;
        self.history = s.history;
        self.day_acc = s.day_acc;
        self.mode_ema = s.mode_ema;
        self.immigration_acc = s.immigration_acc;
        self.emission_rate = s.emission_rate;
        self.news = s.news;
        if self.news.len() > super::NEWS_MAX {
            let cut = self.news.len() - super::NEWS_MAX;
            self.news.drain(0..cut);
        }
        self.disasters = s.katastrophen.unwrap_or_default();
        self.crime = s.kriminalitaet.unwrap_or_default();
        self.politics = s
            .politik
            .unwrap_or_else(|| super::politics::Politics::new(self.cfg.start_steuer));
        self.world.version += 1;
        self.init_runtime();
        match s.wetter {
            Some(w) => self.weather = w,
            None => {
                self.weather = WeatherModel::new(self.seed);
                self.update_weather();
            }
        }
        self.weather_changed = true;
        self.supply = s.versorgung.unwrap_or_default();
        self.research = s.forschung.unwrap_or_default();
        self.research.sanitize();
        self.transit
            .set_tempo(self.effect(super::tech::Ziel::BahnTempo));
        self.residents.clear();
        self.visible.clear();
        self.queue.clear();
        for mut r in s.residents {
            r.seq = 0;
            r.trip = None;
            r.place = None;
            r.at_work = false;
            r.ort = Ort::Home;
            if r.home
                .map(|h| !self.buildings.contains_key(&h))
                .unwrap_or(false)
            {
                r.home = None;
            }
            if r.job
                .map(|j| !self.buildings.contains_key(&j))
                .unwrap_or(false)
            {
                r.job = None;
            }
            self.residents.insert(r.id, r);
        }
        let migrate = self.residents.values().any(|r| r.eig.is_none());
        if migrate {
            self.migrate_residents();
        }
        // Stände vor B7: Gesetzestreue und Gier nachtragen
        let ids: Vec<u32> = self
            .residents
            .values()
            .filter(|r| {
                r.eig
                    .is_some_and(|e| e.gesetzestreue == MORAL_UNSET || e.gier == MORAL_UNSET)
            })
            .map(|r| r.id)
            .collect();
        for rid in ids {
            let (treue, gier) = self.random_moral();
            self.set_resident(rid, |r| {
                if let Some(e) = r.eig.as_mut() {
                    e.gesetzestreue = treue;
                    e.gier = gier;
                }
            });
        }
        self.life = s.leben.unwrap_or_else(|| Life {
            hoechstzahl: self.residents.len(),
            hoechst_t: self.sim_ms,
            generationen: 1,
            ..Life::default()
        });
        match s.beziehungen {
            Some(list) => {
                self.social = Social::from_saved(&list);
            }
            None => {
                self.social = Social::default();
                self.seed_friendships();
            }
        }
        // Wirtschaft: das System bleibt das der Gründung (kein Wechsel, Rückfrage 2)
        match s.wirtschaft {
            Some(e) => {
                if e.system != self.cfg.wirtschaft {
                    (self.log)(&format!(
                        "[wirtschaft] Die Stadt lebt im System {}; WIRTSCHAFT={} gilt nur für eine neue Stadt",
                        e.system.name(),
                        self.cfg.wirtschaft.name()
                    ));
                }
                self.economy = e;
                self.init_condition();
            }
            None => self.start_economy(),
        }
        // Wer gerade Schicht hat, ist nach dem Laden direkt bei der Arbeit.
        let h = self.hod();
        let ids: Vec<u32> = self.residents.keys().copied().collect();
        for rid in ids {
            let Some(r) = self.residents.get(&rid) else {
                continue;
            };
            let job = self.workplace(r);
            let (_, start, duty) = self.duty_hours(r);
            let into = (((h - start) % 24.0) + 24.0) % 24.0;
            let working = job.is_some() && into < duty;
            if let (true, Some(job)) = (working, job) {
                if let Some(b) = self.buildings.get_mut(&job) {
                    b.anwesend += 1;
                }
                let place = self.building_place(job);
                self.set_resident(rid, |r| {
                    r.ort = Ort::Work;
                    r.at_work = true;
                    r.place = place;
                });
                let at = self.sim_ms + self.cal.hod_ms(duty - into) + self.rng.range(0.0, 20_000.0);
                self.schedule(rid, at, Action::Home);
            } else {
                let at = self.sim_ms + self.rng.range(0.0, 30_000.0);
                self.plan_from_home(rid, Some(at));
            }
        }
        self.world.update_roads();
        Ok(())
    }

    /// Ältere Spielstände: Eigenschaften würfeln, Lebensdauer 60–100 neu ziehen und
    /// dabei das Restleben behalten (Erwachsene bleiben erwachsen), Paare in Beziehung.
    fn migrate_residents(&mut self) {
        let now = self.sim_ms;
        let ids: Vec<u32> = self.residents.keys().copied().collect();
        for rid in ids {
            let Some(mut r) = self.residents.get(&rid).cloned() else {
                continue;
            };
            if r.eig.is_some() {
                continue;
            }
            let eig = self.random_traits();
            r.eig = Some(eig);
            r.gen = r.gen.max(1);
            self.decide_education(&mut r, true);
            let rest = (r.tod - now).max(0.0);
            let ld = self.draw_lifespan_days(eig.fitness) * DAY;
            r.geb = now - (ld - rest);
            r.tod = now + rest;
            let start = self.career_start_days(&r) + 0.5;
            if self.age_days(&r) < start {
                r.geb = now - start * DAY;
            }
            if r.partner.is_some() && r.stand == Familienstand::Ledig {
                r.stand = Familienstand::Beziehung;
                r.paar_seit = now - DAY;
            }
            self.residents.insert(rid, r);
        }
        // Partner nur gegenseitig
        let pairs: Vec<(u32, Option<u32>)> =
            self.residents.values().map(|r| (r.id, r.partner)).collect();
        for (a, p) in pairs {
            if let Some(b) = p {
                if self.residents.get(&b).and_then(|x| x.partner) != Some(a) {
                    self.set_resident(a, |r| {
                        r.partner = None;
                        r.stand = Familienstand::Ledig;
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::sim::testutil::{cfg, quiet_sim, sim};

    mod serialize {
        use super::*;

        #[test]
        fn save_and_load_keeps_city() {
            let mut s = sim(17);
            for _ in 0..(24 * 120) {
                s.step(30_000.0);
            }
            let saved = s.serialize();
            let json = serde_json::to_string(&saved).unwrap();
            let back: super::super::SavedState = serde_json::from_str(&json).unwrap();
            let mut t = quiet_sim(cfg(17));
            t.init(Some(back));
            assert_eq!(t.residents.len(), s.residents.len());
            assert_eq!(t.buildings.len(), s.buildings.len());
            assert_eq!(t.sim_ms, s.sim_ms);
            assert_eq!(t.world.road_active, s.world.road_active);
            assert_eq!(t.history, s.history);
            assert_eq!(t.weather.aktuell, s.weather.aktuell);
        }

        #[test]
        fn present_workers_are_not_saved() {
            let mut s = sim(17);
            for b in s.buildings.values_mut() {
                b.anwesend = 3;
            }
            assert!(s.serialize().buildings.iter().all(|b| b.anwesend == 0));
        }
    }

    mod restore {
        use super::*;

        #[test]
        fn wrong_version_founds_new_city() {
            let s = sim(18);
            let mut saved = s.serialize();
            saved.version = 2;
            saved.sim_ms = 123_456_789.0;
            let mut t = quiet_sim(cfg(18));
            t.init(Some(saved));
            assert!(t.sim_ms < 1.0);
        }

        #[test]
        fn life_and_relationships_survive_a_save() {
            let mut c = cfg(23);
            c.start_einwohner = 60;
            let mut s = quiet_sim(c.clone());
            s.init(None);
            s.life.geburten_gesamt = 7;
            let saved = s.serialize();
            assert!(saved.beziehungen.as_ref().is_some_and(|b| !b.is_empty()));
            let mut t = quiet_sim(c);
            t.init(Some(saved));
            assert_eq!(t.life.geburten_gesamt, 7);
            let sorted = |sim: &crate::sim::Simulation| {
                let mut v = sim.social.to_saved();
                v.sort_by_key(|x| (x.0, x.1));
                v
            };
            assert_eq!(sorted(&t), sorted(&s));
            let r = t.residents.values().next().unwrap();
            assert_eq!(r.eig, s.residents[&r.id].eig);
        }

        #[test]
        fn old_residents_get_traits_and_keep_their_remaining_life() {
            let s = sim(24);
            let mut saved = s.serialize();
            for r in saved.residents.iter_mut() {
                r.eig = None;
            }
            saved.leben = None;
            saved.beziehungen = None;
            let rest: Vec<f64> = saved
                .residents
                .iter()
                .map(|r| r.tod - saved.sim_ms)
                .collect();
            let mut t = quiet_sim(cfg(24));
            t.init(Some(saved));
            for (r, rest) in t.residents.values().zip(rest) {
                assert!(r.eig.is_some());
                assert!((r.tod - t.sim_ms - rest).abs() < 1.0);
                assert!(t.phase(r) >= crate::sim::model::Phase::Ausbildung);
            }
            assert_eq!(t.life.hoechstzahl, 8);
        }

        #[test]
        fn economy_keeps_its_system_and_cash() {
            let mut s = sim(25);
            s.economy.kasse = 12_345.0;
            s.economy.grundeinkommen = 33.0;
            let saved = s.serialize();
            // eine andere Einstellung gilt nur für eine neue Stadt
            let mut c = cfg(25);
            c.wirtschaft = crate::sim::economy::System::Kapitalismus;
            let mut t = quiet_sim(c);
            t.init(Some(saved));
            assert_eq!(t.economy.system, crate::sim::economy::System::Kommunismus);
            assert_eq!(t.economy.kasse, 12_345.0);
            assert_eq!(t.economy.grundeinkommen, 33.0);
            assert_eq!(t.economy.zustand.len(), t.buildings.len());
        }

        #[test]
        fn anarchy_save_loads_with_its_cohesion() {
            let mut c = cfg(27);
            c.wirtschaft = crate::sim::economy::System::Anarchie;
            let mut s = quiet_sim(c);
            s.init(None);
            s.economy.anarchie.as_mut().unwrap().zusammenhalt = 47.5;
            let text = serde_json::to_string(&s.serialize()).unwrap();
            assert!(text.contains("\"system\":\"anarchie\""));
            let saved: crate::sim::state::SavedState = serde_json::from_str(&text).unwrap();
            let mut t = quiet_sim(cfg(27));
            t.init(Some(saved));
            assert_eq!(t.economy.system, crate::sim::economy::System::Anarchie);
            assert_eq!(t.economy.anarchie.as_ref().unwrap().zusammenhalt, 47.5);
            assert_eq!(t.seats(), 0);
        }

        #[test]
        fn saves_without_economy_start_one() {
            let s = sim(26);
            let mut saved = s.serialize();
            saved.wirtschaft = None;
            let mut t = quiet_sim(cfg(26));
            t.init(Some(saved));
            assert_eq!(t.economy.kasse, crate::sim::economy::START_KASSE);
            assert_eq!(t.economy.zustand.len(), t.buildings.len());
            assert!(t.economy.zustand.values().all(|z| (40..=100).contains(z)));
        }

        #[test]
        fn disasters_sickness_and_event_log_survive_a_save() {
            use crate::sim::disaster::{Art, Lage, Stufe};
            use crate::sim::model::Kat;
            let mut s = sim(27);
            s.disasters.lagen.insert(
                Art::Pandemie,
                Lage {
                    stufe: Stufe::Vorwarnung,
                    uhr: 12.0,
                    ..Lage::default()
                },
            );
            let rid = *s.residents.keys().next().unwrap();
            s.set_resident(rid, |r| r.krank_bis = 5.0e6);
            for i in 0..1200 {
                s.push_entry(Kat::Leben, format!("Eintrag {i}"), Some(rid), None);
            }
            let saved = s.serialize();
            let json = serde_json::to_string(&saved).unwrap();
            let back: super::super::SavedState = serde_json::from_str(&json).unwrap();
            let mut t = quiet_sim(cfg(27));
            t.init(Some(back));
            assert_eq!(t.disasters.stufe(Art::Pandemie), Stufe::Vorwarnung);
            assert_eq!(t.disasters.lage(Art::Pandemie).uhr, 12.0);
            assert_eq!(t.residents[&rid].krank_bis, 5.0e6);
            assert_eq!(t.news.len(), crate::sim::NEWS_MAX);
            assert_eq!(t.news.last().unwrap().text, "Eintrag 1199");
            assert_eq!(t.news.last().unwrap().person, Some(rid));
        }

        #[test]
        fn crime_records_survive_and_old_residents_get_morals() {
            use crate::sim::model::MORAL_UNSET;
            let mut s = sim(28);
            let rid = *s.residents.keys().next().unwrap();
            s.crime.akten.entry(rid).or_default().vorstrafe_bis = 9.0e9;
            s.crime.held = Some(rid);
            let mut saved = s.serialize();
            // Stand vor B7: ohne Gesetzestreue und Gier
            for r in &mut saved.residents {
                if let Some(e) = r.eig.as_mut() {
                    e.gesetzestreue = MORAL_UNSET;
                    e.gier = MORAL_UNSET;
                }
            }
            let json = serde_json::to_string(&saved).unwrap();
            let back: super::super::SavedState = serde_json::from_str(&json).unwrap();
            let mut t = quiet_sim(cfg(28));
            t.init(Some(back));
            assert!(t.has_record(rid));
            assert_eq!(t.crime.held, Some(rid));
            assert!(t.residents.values().all(|r| {
                let e = r.eig.unwrap();
                (30..=100).contains(&e.gesetzestreue) && e.gier <= 90
            }));
        }

        #[test]
        fn old_news_without_category_load_as_city_news() {
            let raw = r#"{"t":5,"text":"Neue Straßenbahn"}"#;
            let n: crate::sim::model::News = serde_json::from_str(raw).unwrap();
            assert_eq!(n.kat, crate::sim::model::Kat::Stadt);
            assert_eq!(n.person, None);
        }

        #[test]
        fn broken_state_founds_new_city() {
            let s = sim(19);
            let mut saved = s.serialize();
            saved.buildings[0].plot = 999_999;
            let mut t = quiet_sim(cfg(19));
            t.init(Some(saved));
            assert_eq!(t.residents.len(), 8);
            assert!(t
                .residents
                .values()
                .any(|r| !r.kinder.is_empty() || r.partner.is_some()));
            assert!(t.sim_ms < 1.0);
        }
    }
}
