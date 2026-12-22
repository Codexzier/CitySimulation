//! Bevölkerung: Zuzug, Tod, Wohnungssuche und Wohnungsbau.

use super::catalog;
use super::model::*;
use super::tech::Ziel;
use super::world::{Plot, RES_DISTRICTS};
use super::Simulation;
use crate::config::{ZuzugModus, DAY, HOUR};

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
    /// Neuer erwachsener Einwohner (Zuzug): Berufsstart plus einen halben Tag plus
    /// `age` ms alt, mit Zufallseigenschaften. `None`, wenn kein Wohnraum frei ist.
    pub fn spawn_resident(&mut self, age: f64) -> Option<u32> {
        self.spawn_adult(age, true)
    }

    /// Wie `spawn_resident`; ohne `allow_build` nur in eine freie Wohnung.
    pub(crate) fn spawn_adult(&mut self, age: f64, allow_build: bool) -> Option<u32> {
        let female = self.rng.chance(0.5);
        let eig = self.random_traits();
        let next = self.next_rid;
        let mut r = self.make_resident(female, eig, None);
        let uni = self.count_key(super::life::UNI) > 0;
        self.decide_education(&mut r, uni);
        let start = self.career_start_days(&r);
        self.set_age(&mut r, start + 0.5 + age / DAY);
        let Some(home) = self.find_home(1, None, allow_build) else {
            self.next_rid = next;
            return None;
        };
        Some(self.add_resident(r, home))
    }

    pub fn remove_resident(&mut self, rid: u32, tod: bool) {
        if !self.residents.contains_key(&rid) {
            return;
        }
        if tod {
            self.note_death(rid);
        }
        self.end_trip_state(rid);
        self.social.remove_person(rid);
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
                p.paar_seit = 0.0;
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
            self.check_extinction();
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

    /// Zuzug je nach `ZUZUG_MODUS`: aus (nur Geburten), selten (höchstens einer am
    /// Tag, nur bei freier Wohnung und freier Stelle) oder stündlich wie früher.
    pub(crate) fn immigration(&mut self, dt_sim: f64) {
        let boost = 1.0 + self.effect(Ziel::Zuzug);
        let (rate, selten) = match self.cfg.zuzug_modus {
            ZuzugModus::Aus => {
                if self.zuzug.aktiv || self.zuzug.grund.is_empty() {
                    self.zuzug = Zuzug {
                        aktiv: false,
                        grund: "nur Geburten".into(),
                    };
                }
                return;
            }
            ZuzugModus::Selten => (boost / 24.0, true),
            ZuzugModus::Stuendlich => (self.cfg.einwohner_pro_stunde * boost, false),
        };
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
            if selten && !self.free_jobs() {
                self.zuzug = Zuzug {
                    aktiv: false,
                    grund: "keine Stelle frei".into(),
                };
                self.immigration_acc = self.immigration_acc.min(1.0);
                return;
            }
            let Some(rid) = self.spawn_adult(0.0, !selten) else {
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

    /// Gibt es irgendwo eine freie Stelle (ohne neue Fabrik)?
    pub fn free_jobs(&self) -> bool {
        self.buildings
            .values()
            .any(|b| b.kind != BuildingKind::Wohnen && (b.arbeiter.len() as u32) < b.jobs)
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
        let bid = self.housing_for(1, prefer, true, None)?;
        if let Some(b) = self.buildings.get_mut(&bid) {
            b.bewohner.push(rid);
        }
        if let Some(r) = self.residents.get_mut(&rid) {
            r.home = Some(bid);
        }
        Some(bid)
    }

    /// Wohnung mit `n` freien Plätzen, Viertel mit wenig Einwohnern zuerst (`prefer`
    /// vor allen), nie `exclude`. Mit `allow_build` werden Häuser gebaut oder aufgestockt.
    pub(crate) fn housing_for(
        &mut self,
        n: usize,
        prefer: Option<usize>,
        allow_build: bool,
        exclude: Option<u32>,
    ) -> Option<u32> {
        // Anarchie: gebaut wird nur, wenn sich Freiwillige finden (nicht bei der Gründung)
        let allow_build = allow_build
            && !(self.economy.system == super::economy::System::Anarchie
                && !self.economy.gruendung
                && !self.rng.chance(super::anarchy::BAU_FREIWILLIGE));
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
        if !allow_build || n > 1 || exclude.is_some() {
            // erst überall nach freiem Platz sehen, bevor gebaut wird
            for (d, _) in &order {
                if let Some(bid) = self.free_home_in(*d, n, exclude) {
                    return Some(bid);
                }
            }
            if !allow_build {
                return None;
            }
        }
        for (d, _) in order {
            if let Some(bid) = self.housing_in_district(d, n, exclude) {
                return Some(bid);
            }
        }
        None
    }

    /// Am wenigsten belegtes Wohnhaus im Viertel mit `n` freien Plätzen.
    fn free_home_in(&self, d: usize, n: usize, exclude: Option<u32>) -> Option<u32> {
        let mut list: Vec<(u32, f64, usize, u8)> = self
            .buildings
            .values()
            .filter(|b| b.kind == BuildingKind::Wohnen && b.d == d && Some(b.id) != exclude)
            .map(|b| {
                (
                    b.id,
                    self.world.plots[b.plot].dist,
                    b.bewohner.len(),
                    b.level,
                )
            })
            .collect();
        list.sort_by(|a, b| a.1.total_cmp(&b.1));
        let mut best: Option<u32> = None;
        let mut best_score = f64::INFINITY;
        for (rank, (id, _, used, level)) in list.iter().enumerate() {
            let cap = self.capacity(*level);
            if used + n > cap {
                continue;
            }
            let score = *used as f64 / cap as f64 + rank as f64 * 0.001;
            if score < best_score {
                best_score = score;
                best = Some(*id);
            }
        }
        best
    }

    /// Gleichmäßige Verteilung: erst freie Plätze, dann neue Häuser am Rand,
    /// sonst Aufstockung in der Mitte (Einfamilienhaus → Mehrfamilienhaus → Hochhaus).
    fn housing_in_district(&mut self, d: usize, n: usize, exclude: Option<u32>) -> Option<u32> {
        if let Some(bid) = self.free_home_in(d, n, exclude) {
            return Some(bid);
        }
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
        let target = (2.0 + 2.0 * ((pop + 1) as f64).sqrt()).ceil() as usize;
        let free_plot = self.world.district_plots[d]
            .iter()
            .copied()
            .find(|p| self.world.plots[*p].is_free());
        if list.len() < target {
            if let Some(p) = free_plot {
                let id = self.build_house(p);
                return self.grow_until(id, n);
            }
        }
        let mut up: Option<u32> = None;
        let mut up_score = f64::INFINITY;
        for (rank, (id, _, used, level)) in list.iter().enumerate() {
            if *level >= 3 || used + n > self.capacity(3) || Some(*id) == exclude {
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
            return self.grow_until(id, n);
        }
        let p = free_plot?;
        let id = self.build_house(p);
        self.grow_until(id, n)
    }

    /// Stockt auf, bis `n` Plätze frei sind (große Haushalte).
    fn grow_until(&mut self, id: u32, n: usize) -> Option<u32> {
        loop {
            let b = self.buildings.get(&id)?;
            if b.bewohner.len() + n <= self.capacity(b.level) {
                return Some(id);
            }
            if b.level >= 3 {
                return None;
            }
            self.upgrade(id);
        }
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
        self.note_new_building(id);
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
        let alt = std::mem::take(&mut b.key);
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
        self.note_upgrade(bid, &alt);
        self.push_entry(Kat::Stadt, text, None, Some(bid));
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

    mod immigration_modes {
        use crate::config::{ZuzugModus, DAY, HOUR};
        use crate::sim::testutil::sim;

        #[test]
        fn off_means_births_only() {
            let mut s = sim(61);
            s.cfg.zuzug_modus = ZuzugModus::Aus;
            let n = s.residents.len();
            s.immigration(10.0 * HOUR);
            assert_eq!(s.residents.len(), n);
            assert_eq!(s.zuzug.grund, "nur Geburten");
        }

        #[test]
        fn rare_needs_a_free_job_and_comes_once_a_day() {
            let mut s = sim(61);
            s.cfg.zuzug_modus = ZuzugModus::Selten;
            let n = s.residents.len();
            s.immigration(DAY);
            assert_eq!(s.residents.len(), n + 1);
            for b in s.buildings.values_mut() {
                b.jobs = b.arbeiter.len() as u32;
            }
            s.immigration(3.0 * DAY);
            assert_eq!(s.residents.len(), n + 1);
            assert_eq!(s.zuzug.grund, "keine Stelle frei");
        }
    }

    mod housing_for {
        use crate::sim::testutil::sim;

        #[test]
        fn big_household_gets_a_home_with_enough_room() {
            let mut s = sim(62);
            let h = s.housing_for(6, None, true, None).unwrap();
            let b = &s.buildings[&h];
            assert!(s.capacity(b.level) >= b.bewohner.len() + 6);
        }

        #[test]
        fn excluded_home_is_never_chosen_and_no_building_without_permission() {
            let mut s = sim(62);
            let rid = *s.residents.keys().next().unwrap();
            let home = s.residents[&rid].home;
            for _ in 0..5 {
                assert_ne!(s.housing_for(1, None, true, home), home);
            }
            let houses = s.buildings.len();
            let caps: Vec<(u32, usize)> = s
                .buildings
                .values()
                .filter(|b| b.kind == crate::sim::model::BuildingKind::Wohnen)
                .map(|b| (b.id, s.capacity(b.level)))
                .collect();
            for (id, cap) in caps {
                let b = s.buildings.get_mut(&id).unwrap();
                b.bewohner.resize(cap.max(b.bewohner.len()), 0);
            }
            assert_eq!(s.housing_for(1, None, false, None), None);
            assert_eq!(s.buildings.len(), houses);
        }
    }
}
