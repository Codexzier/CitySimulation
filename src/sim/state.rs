//! Spielstand: Speichern und Laden im bisherigen Format (Version 3, JSON).
//!
//! Spielstände der Node-Fassung laden unverändert. Neu sind die optionalen Felder
//! `wetter` (Zustand des Zufallswetters), `versorgung` (Lager, Müll, Bilanzen) und
//! `forschung` (erforschte Stufen, Punkte); ältere Stände starten mit frischem
//! Wetter, gefülltem Lager und ohne Forschung. Gebäude speichern
//! Katalogschlüssel und Variante statt Modellpfad (siehe `catalog::migrate`).

use super::model::*;
use super::paths::PathFinder;
use super::research::Research;
use super::supply::Supply;
use super::transit::{SavedTransit, Transit};
use super::weather::WeatherModel;
use super::world::World;
use super::Simulation;
use crate::util::r1;
use crate::util::rng::Rng;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const STATE_VERSION: u32 = 3;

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
            news: self.news.iter().rev().take(20).rev().cloned().collect(),
            wetter: Some(self.weather.clone()),
            versorgung: Some(self.supply.clone()),
            forschung: Some(self.research.clone()),
        }
    }

    pub(crate) fn restore(&mut self, s: SavedState) -> Result<(), String> {
        if !(6..=16).contains(&s.blocks) {
            return Err(format!("ungültige Kartengröße {}", s.blocks));
        }
        if s.blocks != self.cfg.stadt_bloecke {
            (self.log)(&format!(
                "[sim] STADT_BLOECKE={} ignoriert – gespeicherte Stadt hat {} Blöcke",
                self.cfg.stadt_bloecke, s.blocks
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
        // Wer gerade Schicht hat, ist nach dem Laden direkt bei der Arbeit.
        let h = self.hod();
        let ids: Vec<u32> = self.residents.keys().copied().collect();
        for rid in ids {
            let Some(r) = self.residents.get(&rid) else {
                continue;
            };
            let job = r.job.filter(|j| self.buildings.contains_key(j));
            let into = (((h - r.start) % 24.0) + 24.0) % 24.0;
            let working = job.is_some()
                && self.phase(r) != Phase::Rente
                && !self.homeoffice(r)
                && into < self.shift_hours();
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
                let at = self.sim_ms
                    + self.cal.hod_ms(self.shift_hours() - into)
                    + self.rng.range(0.0, 20_000.0);
                self.schedule(rid, at, Action::Home);
            } else {
                let at = self.sim_ms + self.rng.range(0.0, 30_000.0);
                self.plan_from_home(rid, Some(at));
            }
        }
        self.world.update_roads();
        Ok(())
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
        fn broken_state_founds_new_city() {
            let s = sim(19);
            let mut saved = s.serialize();
            saved.buildings[0].plot = 999_999;
            let mut t = quiet_sim(cfg(19));
            t.init(Some(saved));
            assert_eq!(t.residents.len(), 8);
            assert!(t.sim_ms < 1.0);
        }
    }
}
