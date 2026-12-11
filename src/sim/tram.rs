//! Straßenbahnbau: Pendlerströme mit dem Auto lösen eine ideale Strecke aus,
//! Gebäude im Weg werden abgerissen und ihre Bewohner ziehen um.

use super::model::*;
use super::transit::Transit;
use super::world::{DISTRICTS, IND_DISTRICTS, RES_DISTRICTS};
use super::Simulation;
use crate::config::DAY;
use std::collections::HashSet;

impl Simulation {
    pub(crate) fn plan_tram_lines(&mut self) {
        // Bahnausbau (Verkehr 2): zwei Strecken mehr möglich
        let extra = self.effect(super::tech::Ziel::Bahnausbau).max(0.0) as usize;
        if self.transit.tram_count() >= self.cfg.max_tram_linien + extra {
            return;
        }
        let now = self.sim_ms;
        let mut best: Option<(usize, usize, f64, String)> = None;
        for wd in RES_DISTRICTS {
            for id in IND_DISTRICTS {
                let n = self.od_prev[wd][id];
                let key = format!("{wd}-{id}");
                if n < self.cfg.tram_schwelle
                    || self.tram_cooldown.get(&key).copied().unwrap_or(0.0) > now
                {
                    continue;
                }
                if best.as_ref().map(|b| n > b.2).unwrap_or(true) {
                    best = Some((wd, id, n, key));
                }
            }
        }
        let Some((wd, id, _, key)) = best else { return };
        if self.tram_cooldown.get("alle").copied().unwrap_or(0.0) > now {
            return;
        }
        self.tram_cooldown.insert(key, now + 2.0 * DAY);
        self.tram_cooldown.insert("alle".into(), now + 1.5 * DAY);
        // Schwerpunkte der Autopendler
        let (mut hx, mut hz, mut wx, mut wz, mut n) = (0.0, 0.0, 0.0, 0.0, 0usize);
        for r in self.residents.values() {
            if r.modus != Some(TravelMode::Auto) || r.job.is_none() {
                continue;
            }
            let (Some(home), Some(job)) = (
                r.home.and_then(|h| self.buildings.get(&h)),
                r.job.and_then(|j| self.buildings.get(&j)),
            ) else {
                continue;
            };
            if home.d != wd || job.d != id {
                continue;
            }
            let hp = &self.world.plots[home.plot];
            let jp = &self.world.plots[job.plot];
            hx += hp.x;
            hz += hp.z;
            wx += jp.x;
            wz += jp.z;
            n += 1;
        }
        if n < 3 {
            return;
        }
        let nf = n as f64;
        let (hx, hz, wx, wz) = (hx / nf, hz / nf, wx / nf, wz / nf);
        // Schon gut angebunden?
        for line in &self.transit.lines {
            let near = |x: f64, z: f64| {
                line.stations.iter().any(|sid| {
                    let st = &self.transit.stations[*sid];
                    (st.x - x).abs() + (st.z - z).abs() < 10.0
                })
            };
            if near(hx, hz) && near(wx, wz) {
                return;
            }
        }
        let (Some(a), Some(b)) = (
            self.tram_end_tile(hx, hz, wd),
            self.tram_end_tile(wx, wz, id),
        ) else {
            return;
        };
        if a == b {
            return;
        }
        let buildings = &self.buildings;
        let cost = |plot: &super::world::Plot| match plot.building_id {
            None => {
                if plot.blocked {
                    0.2
                } else {
                    0.3
                }
            }
            Some(bid) => match buildings.get(&bid) {
                // Sondergebäude (Forschungszentrum, Krankenhaus …) nur im Notfall abreißen
                Some(bd) if bd.kind == BuildingKind::Oeffentlich => 60.0,
                Some(bd) => 5.0 + bd.bewohner.len() as f64 * 0.25 + bd.arbeiter.len() as f64 * 0.15,
                None => 5.0,
            },
        };
        let Some(tiles) = Transit::plan_tram_path(&self.world, a, b, cost) else {
            return;
        };
        if tiles.len() < 6 {
            return;
        }
        // Grundstücke auf der Strecke räumen
        let mut plots: Vec<usize> = Vec::new();
        let mut plot_set = HashSet::new();
        for k in &tiles {
            let pid = self.world.plot_of[*k];
            if pid >= 0 && plot_set.insert(pid as usize) {
                plots.push(pid as usize);
            }
        }
        let (mut demolished, mut moved, mut left_city) = (0, 0, 0);
        let mut displaced: Vec<u32> = Vec::new();
        for pid in &plots {
            self.world.plots[*pid].blocked = true;
            if let Some(bid) = self.world.plots[*pid].building_id {
                if self.buildings.contains_key(&bid) {
                    displaced.extend(self.demolish(bid));
                    demolished += 1;
                }
            }
        }
        self.world.version += 1;
        let idx = self.transit.build_tram(
            &mut self.world,
            &tiles,
            DISTRICTS[wd].name,
            DISTRICTS[id].name,
            now,
        );
        // In Kurven berühren die Gleise auch Nachbargrundstücke
        let rail_tiles = self.transit.lines[idx].rail_tiles.clone();
        for k in rail_tiles {
            let pid = self.world.plot_of[k];
            if pid < 0 || plot_set.contains(&(pid as usize)) {
                continue;
            }
            let pid = pid as usize;
            self.world.plots[pid].blocked = true;
            if let Some(bid) = self.world.plots[pid].building_id {
                if self.buildings.contains_key(&bid) {
                    displaced.extend(self.demolish(bid));
                    demolished += 1;
                }
            }
        }
        // Verdrängte Einwohner ziehen in andere Häuser und Hochhäuser
        for rid in displaced {
            if !self.residents.contains_key(&rid) {
                continue;
            }
            self.set_resident(rid, |r| r.umzug = now);
            if self.place_resident(rid, Some(wd)).is_some() {
                moved += 1;
                let (no_trip, at_home) = self
                    .residents
                    .get(&rid)
                    .map(|r| (r.trip.is_none(), r.ort == Ort::Home))
                    .unwrap_or((false, false));
                if no_trip {
                    self.set_resident(rid, |r| r.place = None);
                    if at_home {
                        self.plan_from_home(rid, None);
                    }
                }
            } else {
                self.remove_resident(rid, false);
                left_city += 1;
            }
        }
        self.world.update_roads();
        self.world.version += 1;
        let roads = self.world.road_string();
        self.emit(Event::Roads { roads });
        self.emit_lines();
        let line_name = self.transit.lines[idx].name.clone();
        let weg = if left_city > 0 {
            format!(", {left_city} weggezogen")
        } else {
            String::new()
        };
        let text = format!(
            "Neue Straßenbahn {line_name}: {} Gleiskacheln, {demolished} Gebäude abgerissen, {moved} Einwohner umgezogen{weg}.",
            tiles.len()
        );
        self.push_news(text.clone());
        self.emit(Event::News { text: text.clone() });
        (self.log)(&format!("[sim] {text}"));
    }

    fn tram_end_tile(&self, x: f64, z: f64, district: usize) -> Option<usize> {
        let w = &self.world;
        let mut best = None;
        let mut best_score = f64::INFINITY;
        for p in &w.plots {
            if p.district != district {
                continue;
            }
            if (p.x - x).abs() + (p.z - z).abs() > 14.0 {
                continue;
            }
            for k in p.tiles {
                if w.rail[k] != 0 || w.station[k] >= 0 {
                    continue;
                }
                let mut score = (w.tile_x(k) - x).abs() + (w.tile_z(k) - z).abs();
                if let Some(bid) = p.building_id {
                    score += 3.0
                        + self
                            .buildings
                            .get(&bid)
                            .map(|b| b.bewohner.len() as f64 / 4.0)
                            .unwrap_or(0.0);
                }
                if score < best_score {
                    best_score = score;
                    best = Some(k);
                }
            }
        }
        best
    }

    /// Schickt alle Linien, Stationen und Gleisgrundstücke an die Browser.
    pub(crate) fn emit_lines(&mut self) {
        let lines = serde_json::to_value(self.transit.client_lines()).unwrap_or_default();
        let stations = serde_json::to_value(self.transit.client_stations()).unwrap_or_default();
        let blocked = self
            .world
            .plots
            .iter()
            .filter(|p| p.blocked)
            .map(|p| p.id)
            .collect();
        self.emit(Event::Line {
            lines,
            stations,
            plots: blocked,
        });
    }

    /// Reißt ein Gebäude ab; liefert die Bewohner, die eine neue Wohnung brauchen.
    pub(crate) fn demolish(&mut self, bid: u32) -> Vec<u32> {
        let Some(b) = self.buildings.get_mut(&bid) else {
            return Vec::new();
        };
        let bewohner = std::mem::take(&mut b.bewohner);
        let arbeiter = b.arbeiter.clone();
        let plot = b.plot;
        let extra = std::mem::take(&mut b.extra);
        let now = self.sim_ms;
        let mut displaced = Vec::new();
        for rid in bewohner {
            if let Some(r) = self.residents.get_mut(&rid) {
                r.home = None;
                displaced.push(rid);
            }
        }
        for rid in arbeiter {
            if self.residents.contains_key(&rid) {
                self.quit_job(rid);
                self.set_resident(rid, |r| {
                    if r.umzug == 0.0 {
                        r.umzug = now;
                    }
                });
            }
        }
        self.world.plots[plot].building_id = None;
        for p in extra {
            self.world.plots[p].building_id = None;
        }
        self.buildings.remove(&bid);
        self.emit(Event::Demolish { id: bid });
        displaced
    }
}

#[cfg(test)]
mod tests {
    use crate::config::DAY;
    use crate::sim::model::{BuildingKind, TravelMode};
    use crate::sim::testutil::sim;
    use crate::sim::world::{IND_DISTRICTS, RES_DISTRICTS};

    mod demolish {
        use super::*;

        #[test]
        fn demolish_returns_residents_and_frees_plot() {
            let mut s = sim(13);
            let (bid, plot, n) = s
                .buildings
                .values()
                .find(|b| b.kind == BuildingKind::Wohnen && !b.bewohner.is_empty())
                .map(|b| (b.id, b.plot, b.bewohner.len()))
                .unwrap();
            let displaced = s.demolish(bid);
            assert_eq!(displaced.len(), n);
            assert!(!s.buildings.contains_key(&bid));
            assert_eq!(s.world.plots[plot].building_id, None);
            assert!(displaced.iter().all(|r| s.residents[r].home.is_none()));
        }

        #[test]
        fn demolish_unknown_building_returns_nothing() {
            let mut s = sim(13);
            assert!(s.demolish(9999).is_empty());
        }
    }

    mod plan_tram_lines {
        use super::*;

        #[test]
        fn many_car_commuters_trigger_a_tram_line() {
            let mut s = sim(14);
            for _ in 0..60 {
                s.spawn_resident(0.0);
            }
            // Pendlerstrom künstlich setzen: alle fahren Auto
            let mut pairs = Vec::new();
            for r in s.residents.values() {
                if let (Some(h), Some(j)) = (r.home, r.job) {
                    pairs.push((r.id, s.buildings[&h].d, s.buildings[&j].d));
                }
            }
            for (rid, _, _) in &pairs {
                s.set_resident(*rid, |r| r.modus = Some(TravelMode::Auto));
            }
            // häufigste Strecke Wohnviertel → Industrieviertel (Bauern arbeiten auch am Stadtrand)
            let (wd, id) = RES_DISTRICTS
                .iter()
                .flat_map(|w| IND_DISTRICTS.iter().map(move |i| (*w, *i)))
                .max_by_key(|(w, i)| pairs.iter().filter(|p| p.1 == *w && p.2 == *i).count())
                .unwrap();
            s.od_prev[wd][id] = 100.0;
            s.cfg.tram_schwelle = 3.0;
            let n = pairs.iter().filter(|p| p.1 == wd && p.2 == id).count();
            s.plan_tram_lines();
            assert!(n >= 3, "Testaufbau: genug Pendler auf einer Strecke ({n})");
            assert_eq!(s.transit.tram_count(), 1, "Straßenbahn gebaut");
            assert!(s.news.last().unwrap().text.starts_with("Neue Straßenbahn"));
            assert!(s.world.plots.iter().any(|p| p.blocked));
            assert!(s.tram_cooldown.get("alle").copied().unwrap_or(0.0) >= 1.5 * DAY);
        }

        #[test]
        fn no_tram_below_threshold() {
            let mut s = sim(14);
            s.plan_tram_lines();
            assert_eq!(s.transit.tram_count(), 0);
        }
    }
}
