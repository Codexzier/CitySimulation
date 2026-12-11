//! Bevölkerung: Zuzug, Tod, Wohnungssuche und Wohnungsbau.

use super::catalog;
use super::model::*;
use super::names::{NACHNAMEN, VORNAMEN_M, VORNAMEN_W};
use super::tech::Ziel;
use super::world::{Plot, RES_DISTRICTS};
use super::Simulation;
use crate::config::HOUR;

pub(crate) const RES_STREETS: [&str; 14] = [
    "Lindenweg",
    "Amselweg",
    "Fliederstraße",
    "Tulpenweg",
    "Sonnenstraße",
    "Ahornallee",
    "Drosselgasse",
    "Kirschweg",
    "Erlenring",
    "Wiesenstraße",
    "Talweg",
    "Rosenweg",
    "Buchenweg",
    "Am Hang",
];

pub fn address(plot: &Plot, streets: &[&str]) -> String {
    let n = u8::from(plot.facing == super::world::Facing::N) as usize;
    let street = streets[(plot.bj * 3 + plot.bi * 7 + n) % streets.len()];
    format!("{street} {}", plot.bi * 2 + plot.px + 1 + plot.py * 20)
}

impl Simulation {
    /// Neuer Einwohner (Zuzug oder Gründung) mit Alter `age` in ms. `None`, wenn kein Wohnraum frei ist.
    pub fn spawn_resident(&mut self, age: f64) -> Option<u32> {
        let female = self.rng.chance(0.5);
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
        let nn = self.rng.pick(&NACHNAMEN).to_string();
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
        let geb = self.sim_ms - age;
        let tod = geb
            + self
                .rng
                .range(self.cfg.lebensdauer_min_ms, self.cfg.lebensdauer_max_ms);
        let glueck = 62.0 + self.rng.range(-8.0, 8.0);
        let schicht = if self.rng.chance(0.12) {
            Schicht::Nacht
        } else {
            Schicht::Tag
        };
        let eco = self.rng.next();
        let auto = self.rng.chance(0.85);
        let start = if schicht == Schicht::Tag {
            self.rng.range(5.8, 8.2)
        } else {
            self.rng.range(20.8, 21.6)
        };
        let mut r = Resident {
            id,
            vn,
            nn,
            w: female,
            m,
            car,
            geb,
            tod,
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
            seq: 0,
            trip: None,
            place: None,
            at_work: false,
        };
        let Some(home) = self.place_resident(id, None) else {
            self.next_rid -= 1;
            return None;
        };
        r.home = Some(home);
        self.residents.insert(id, r);
        self.find_job(id);
        let at = self.sim_ms + self.rng.range(0.0, 20_000.0);
        self.plan_from_home(id, Some(at));
        Some(id)
    }

    pub fn remove_resident(&mut self, rid: u32, tod: bool) {
        self.end_trip_state(rid);
        let Some(r) = self.residents.get(&rid) else {
            return;
        };
        let (home, partner) = (r.home, r.partner);
        if let Some(b) = home.and_then(|h| self.buildings.get_mut(&h)) {
            b.bewohner.retain(|x| *x != rid);
        }
        self.quit_job(rid);
        if let Some(pid) = partner {
            let now = self.sim_ms;
            if let Some(p) = self.residents.get_mut(&pid) {
                p.partner = None;
                if tod {
                    p.trauer = now;
                    if self.visible.contains_key(&pid) {
                        self.show_emote(pid, "liebeskummer", 6000.0);
                    }
                }
            }
        }
        self.residents.remove(&rid);
    }

    /// Beendet laufende Wege (sichtbare Figuren, Fahrzeugbelegung, Straßenlast)
    pub(crate) fn end_trip_state(&mut self, rid: u32) {
        let Some(r) = self.residents.get_mut(&rid) else {
            return;
        };
        let trip = r.trip.take();
        let (at_work, job) = (r.at_work, r.job);
        r.at_work = false;
        if let Some(tr) = trip {
            if let Some(leg) = tr.leg() {
                self.end_leg(rid, leg, tr.veh);
            }
        }
        if self.visible.remove(&rid).is_some() {
            self.emit(Event::Hide { id: rid });
        }
        if at_work {
            if let Some(b) = job.and_then(|j| self.buildings.get_mut(&j)) {
                b.anwesend = b.anwesend.saturating_sub(1);
            }
        }
    }

    pub(crate) fn deaths(&mut self) {
        let now = self.sim_ms;
        let dead: Vec<u32> = self
            .residents
            .values()
            .filter(|r| r.tod <= now)
            .map(|r| r.id)
            .collect();
        for rid in &dead {
            let home = self
                .residents
                .get(rid)
                .and_then(|r| r.home)
                .filter(|h| self.buildings.contains_key(h));
            self.remove_resident(*rid, true);
            if let Some(h) = home {
                self.building_emote(h, "liebeskummer", 5000.0);
            }
        }
        if !dead.is_empty() {
            self.day_acc.tode += dead.len() as u32;
        }
    }

    /// Plätze je Wohnstufe; Hochhäuser fassen mit Stahl (Technik 3) 24 statt 20.
    pub fn capacity(&self, level: u8) -> usize {
        let base = CAP[usize::from(level).min(3)];
        if level >= 3 {
            base + self.effect(Ziel::HochhausPlaetze).round().max(0.0) as usize
        } else {
            base
        }
    }

    pub(crate) fn immigration(&mut self, dt_sim: f64) {
        let rate = self.cfg.einwohner_pro_stunde * (1.0 + self.effect(Ziel::Zuzug));
        self.immigration_acc += (dt_sim / HOUR) * rate;
        let mut guard = 0;
        while self.immigration_acc >= 1.0 && guard < 500 {
            guard += 1;
            let pop = self.residents.len() as f64;
            if pop >= self.perf.limit_einwohner {
                let grund = if pop >= self.cfg.max_einwohner {
                    "Maximum erreicht"
                } else {
                    "Leistungsgrenze erreicht"
                };
                self.zuzug = Zuzug {
                    aktiv: false,
                    grund: grund.into(),
                };
                self.immigration_acc = self.immigration_acc.min(1.0);
                return;
            }
            let Some(rid) = self.spawn_resident(0.0) else {
                self.zuzug = Zuzug {
                    aktiv: false,
                    grund: "kein Wohnraum frei".into(),
                };
                self.immigration_acc = self.immigration_acc.min(1.0);
                return;
            };
            self.zuzug = Zuzug {
                aktiv: true,
                grund: String::new(),
            };
            self.day_acc.zuzuege += 1;
            self.immigration_acc -= 1.0;
            if self.visible.contains_key(&rid) {
                self.show_emote(rid, "fragend", 5000.0);
            }
        }
    }

    // ======================================================================= Wohnen
    pub fn district_population(&self, d: usize) -> usize {
        self.buildings
            .values()
            .filter(|b| b.kind == BuildingKind::Wohnen && b.d == d)
            .map(|b| b.bewohner.len())
            .sum()
    }

    /// Sucht eine Wohnung (bevorzugt im Viertel `prefer`) und trägt den Einwohner ein.
    pub(crate) fn place_resident(&mut self, rid: u32, prefer: Option<usize>) -> Option<u32> {
        let mut order: Vec<(usize, f64)> = RES_DISTRICTS
            .iter()
            .map(|d| {
                let bonus = if Some(*d) == prefer { -1e6 } else { 0.0 };
                (
                    *d,
                    self.district_population(*d) as f64 + bonus + self.rng.next(),
                )
            })
            .collect();
        order.sort_by(|a, b| a.1.total_cmp(&b.1));
        for (d, _) in order {
            if let Some(bid) = self.housing_in_district(d) {
                if let Some(b) = self.buildings.get_mut(&bid) {
                    b.bewohner.push(rid);
                }
                if let Some(r) = self.residents.get_mut(&rid) {
                    r.home = Some(bid);
                }
                return Some(bid);
            }
        }
        None
    }

    /// Gleichmäßige Verteilung: erst freie Plätze, dann neue Häuser am Rand,
    /// sonst Aufstockung in der Mitte (Einfamilienhaus → Mehrfamilienhaus → Hochhaus).
    fn housing_in_district(&mut self, d: usize) -> Option<u32> {
        let mut list: Vec<(u32, f64, usize, u8)> = Vec::new(); // (id, Abstand, Bewohner, Stufe)
        let mut pop = 0;
        for b in self.buildings.values() {
            if b.kind != BuildingKind::Wohnen || b.d != d {
                continue;
            }
            list.push((
                b.id,
                self.world.plots[b.plot].dist,
                b.bewohner.len(),
                b.level,
            ));
            pop += b.bewohner.len();
        }
        list.sort_by(|a, b| a.1.total_cmp(&b.1));
        let mut best: Option<u32> = None;
        let mut best_score = f64::INFINITY;
        for (rank, (id, _, n, level)) in list.iter().enumerate() {
            let cap = self.capacity(*level);
            if *n >= cap {
                continue;
            }
            let score = *n as f64 / cap as f64 + rank as f64 * 0.001;
            if score < best_score {
                best_score = score;
                best = Some(*id);
            }
        }
        if best.is_some() {
            return best;
        }
        let target = (2.0 + 2.0 * ((pop + 1) as f64).sqrt()).ceil() as usize;
        let free_plot = self.world.district_plots[d]
            .iter()
            .copied()
            .find(|p| self.world.plots[*p].is_free());
        if list.len() < target {
            if let Some(p) = free_plot {
                return Some(self.build_house(p));
            }
        }
        let mut up: Option<u32> = None;
        let mut up_score = f64::INFINITY;
        for (rank, (id, _, _, level)) in list.iter().enumerate() {
            if *level >= 3 {
                continue;
            }
            let score = *level as f64 + (2.5 * rank as f64) / list.len() as f64;
            if score < up_score {
                up_score = score;
                up = Some(*id);
            }
        }
        if let Some(id) = up {
            self.upgrade(id);
            return Some(id);
        }
        free_plot.map(|p| self.build_house(p))
    }

    pub(crate) fn build_house(&mut self, plot_id: usize) -> u32 {
        let id = self.next_bid;
        self.next_bid += 1;
        let key = catalog::housing_key(1);
        let variante = *self.rng.pick(&catalog::new_variants(key));
        let plot = &self.world.plots[plot_id];
        let b = Building {
            id,
            kind: BuildingKind::Wohnen,
            plot: plot_id,
            d: plot.district,
            level: 1,
            key: key.to_string(),
            variante,
            model: None,
            bewohner: Vec::new(),
            arbeiter: Vec::new(),
            jobs: 0,
            anwesend: 0,
            gebaut: self.sim_ms,
            adresse: address(plot, &RES_STREETS),
            umgebaut: None,
            branche: None,
            name: None,
            extra: Vec::new(),
        };
        self.add_building(b);
        id
    }

    /// Trägt ein neues Gebäude ein, baut Straßen nach und meldet es dem Browser.
    pub(crate) fn add_building(&mut self, b: Building) {
        let (id, plot) = (b.id, b.plot);
        self.world.plots[plot].building_id = Some(id);
        for p in &b.extra {
            self.world.plots[*p].building_id = Some(id);
        }
        self.buildings.insert(id, b);
        self.world.version += 1;
        if self.world.update_roads() {
            let roads = self.world.road_string();
            self.emit(Event::Roads { roads });
        }
        if let Some(cb) = self.client_building(id) {
            self.emit(Event::Building { b: cb });
        }
    }

    fn upgrade(&mut self, bid: u32) {
        let now = self.sim_ms;
        let Some(level) = self.buildings.get(&bid).map(|b| b.level + 1) else {
            return;
        };
        let key = catalog::housing_key(level);
        let variante = *self.rng.pick(&catalog::new_variants(key));
        let Some(b) = self.buildings.get_mut(&bid) else {
            return;
        };
        b.level = level;
        b.key = key.to_string();
        b.variante = variante;
        b.umgebaut = Some(now);
        let text = format!(
            "{}: {} wird zum {}",
            b.adresse,
            LEVEL_NAME[level as usize - 1],
            LEVEL_NAME[level as usize]
        );
        if let Some(cb) = self.client_building(bid) {
            self.emit(Event::Building { b: cb });
        }
        self.push_news(text);
    }
}

#[cfg(test)]
mod tests {
    use crate::sim::testutil::sim;

    mod spawn_resident {
        use super::*;

        #[test]
        fn new_resident_gets_home_job_and_plan() {
            let mut s = sim(1);
            let before = s.residents.len();
            let rid = s.spawn_resident(0.0).expect("Einwohner");
            assert_eq!(s.residents.len(), before + 1);
            let r = &s.residents[&rid];
            let home = r.home.expect("Wohnung");
            assert!(s.buildings[&home].bewohner.contains(&rid));
            assert!(r.job.is_some());
            assert!(r.tod > r.geb);
            assert!(r.seq > 0, "Tagesablauf geplant");
        }

        #[test]
        fn full_city_returns_none_and_keeps_id() {
            let mut s = sim(1);
            for p in s.world.plots.iter_mut() {
                p.blocked = true;
            }
            for b in s.buildings.values_mut() {
                if b.kind == crate::sim::model::BuildingKind::Wohnen {
                    b.level = 3;
                    while b.bewohner.len() < 20 {
                        b.bewohner.push(9999);
                    }
                }
            }
            let next = s.next_rid;
            assert!(s.spawn_resident(0.0).is_none());
            assert_eq!(s.next_rid, next);
        }
    }

    mod remove_resident {
        use super::*;

        #[test]
        fn death_frees_home_job_and_partner() {
            let mut s = sim(2);
            let ids: Vec<u32> = s.residents.keys().copied().take(2).collect();
            let (a, b) = (ids[0], ids[1]);
            s.residents.get_mut(&a).unwrap().partner = Some(b);
            s.residents.get_mut(&b).unwrap().partner = Some(a);
            let home = s.residents[&a].home.unwrap();
            let job = s.residents[&a].job.unwrap();
            s.remove_resident(a, true);
            assert!(!s.residents.contains_key(&a));
            assert!(!s.buildings[&home].bewohner.contains(&a));
            assert!(!s.buildings[&job].arbeiter.contains(&a));
            assert_eq!(s.residents[&b].partner, None);
            assert_eq!(s.residents[&b].trauer, s.sim_ms);
        }

        #[test]
        fn removing_unknown_resident_does_nothing() {
            let mut s = sim(2);
            let n = s.residents.len();
            s.remove_resident(424_242, false);
            assert_eq!(s.residents.len(), n);
        }
    }

    mod immigration {
        use super::*;
        use crate::config::HOUR;

        #[test]
        fn one_resident_per_hour_moves_in() {
            let mut s = sim(3);
            let n = s.residents.len();
            s.immigration(3.0 * HOUR);
            assert_eq!(s.residents.len(), n + 3);
            assert_eq!(s.day_acc.zuzuege, 3);
            assert!(s.zuzug.aktiv);
        }

        #[test]
        fn performance_limit_stops_immigration() {
            let mut s = sim(3);
            s.perf.limit_einwohner = s.residents.len() as f64;
            let n = s.residents.len();
            s.immigration(5.0 * HOUR);
            assert_eq!(s.residents.len(), n);
            assert!(!s.zuzug.aktiv);
            assert_eq!(s.zuzug.grund, "Leistungsgrenze erreicht");
        }
    }

    mod capacity {
        use crate::sim::testutil::{learn, sim};

        #[test]
        fn steel_lets_high_rises_hold_24() {
            let mut s = sim(41);
            assert_eq!(s.capacity(3), 20);
            learn(&mut s, &["T1", "T2", "T3"]);
            assert_eq!(s.capacity(3), 24);
        }

        #[test]
        fn houses_keep_their_size() {
            let mut s = sim(41);
            learn(&mut s, &["T1", "T2", "T3"]);
            assert_eq!((s.capacity(1), s.capacity(2)), (4, 10));
        }
    }
}
