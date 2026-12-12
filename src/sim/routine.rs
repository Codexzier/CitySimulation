//! Tagesablauf und Wege: Arbeit, Freizeit, Heimweg zu Fuß, mit Auto oder Bahn.

use super::emotes::Ctx;
use super::model::*;
use super::paths::{
    flatten, offset_right, poly_length, round_corners, simplify, tiles_to_points, Mode, Pt,
};
use super::tech::Ziel;
use super::transit::Transit;
use super::world::{World, ROAD};
use super::Simulation;
use crate::util::{r2, round};
use std::f64::consts::PI;

/// Kacheln je Sekunde (1 Kachel ≈ 10 m)
pub const WALK_SPEED: f64 = 0.32;
pub const CAR_SPEED: f64 = 1.15;

impl Simulation {
    /// Plant den nächsten Schritt eines Einwohners, der zu Hause ist.
    pub(crate) fn plan_from_home(&mut self, rid: u32, at: Option<f64>) {
        let Some(r) = self.residents.get(&rid) else {
            return;
        };
        if r.trip.is_some() {
            return;
        }
        let t = at.unwrap_or(self.sim_ms).max(self.sim_ms);
        let h = self.cal.hod(t);
        let ci = self.cal.cycle_index(t);
        // Kleine Kinder bleiben zu Hause, Häftlinge auch (sie sitzen im Gefängnis)
        if self.phase(r) == Phase::Kind || self.in_custody(rid) {
            let at = self.cal.next_hod(t, self.rng.range(8.6, 12.0));
            return self.schedule(rid, at, Action::Plan);
        }
        // Angestellte im Homeoffice bleiben zu Hause wie Rentner; Schüler und
        // Studierende gehen zur Schule bzw. Universität
        let working = self.workplace(r).is_some();
        let (schicht, start, _) = self.duty_hours(r);
        let bad = self.weather.aktuell.typ.is_bad();
        // Metaversum-Erlebnisse: Freizeitwege seltener
        let leisure_factor = (1.0 + self.effect(Ziel::Freizeitwege)).max(0.0);
        let leisure_chance = (if bad { 0.15 } else { 0.4 })
            * (if self.perf.gedrosselt { 0.3 } else { 1.0 })
            * leisure_factor;
        let (freizeit, ausfluege) = (r.freizeit, r.ausfluege);
        if working {
            let evening = if schicht == Schicht::Tag {
                (14.5..20.5).contains(&h)
            } else {
                (12.5..18.5).contains(&h)
            };
            if evening && freizeit != ci {
                self.set_resident(rid, |r| r.freizeit = ci);
                if self.rng.chance(leisure_chance) {
                    let at = t + self.cal.hod_ms(self.rng.range(0.2, 1.5));
                    self.schedule(rid, at, Action::Leisure);
                    return;
                }
            }
            let freizeit = self.residents.get(&rid).map(|r| r.freizeit).unwrap_or(-1);
            let mut leave = self.cal.next_hod(t, start + self.rng.range(-0.2, 0.2));
            if leave - t < self.cal.hod_ms(0.3) {
                leave += self.cycle_ms; // gerade erst angekommen
            }
            // Kommt vor der nächsten Schicht noch ein Freizeitfenster?
            let window_at = self
                .cal
                .next_hod(t, if schicht == Schicht::Tag { 15.0 } else { 13.0 })
                + self.cal.hod_ms(self.rng.range(0.0, 1.0));
            if window_at < leave - self.cal.hod_ms(1.5)
                && self.cal.cycle_index(window_at) != freizeit
            {
                self.schedule(rid, window_at, Action::Plan);
                return;
            }
            self.schedule(rid, leave, Action::Work);
            return;
        }
        // Rentner, Arbeitssuchende, Neubürger: bis zu zwei Ausflüge am Tag
        let outings = if freizeit == ci {
            ausfluege.unwrap_or(0)
        } else {
            0
        };
        if (8.5..18.0).contains(&h) && outings < 2 && self.rng.chance(0.65 * leisure_factor) {
            self.set_resident(rid, |r| {
                r.freizeit = ci;
                r.ausfluege = Some(outings + 1);
            });
            let at = t + self.cal.hod_ms(self.rng.range(0.2, 1.5));
            self.schedule(rid, at, Action::Leisure);
            return;
        }
        let at = self.cal.next_hod(t, self.rng.range(8.6, 12.0));
        self.schedule(rid, at, Action::Plan);
    }

    /// Schichtlänge in Stunden (Gewerkschaften: eine Stunde kürzer).
    pub fn shift_hours(&self) -> f64 {
        (8.0 + self.effect(Ziel::Schichtdauer)).max(4.0)
    }

    /// Wohin jemand täglich geht: Schule oder Universität, sonst die Arbeitsstelle
    /// (nicht im Homeoffice, nicht in Rente).
    pub fn workplace(&self, r: &Resident) -> Option<u32> {
        // Kranke bleiben zu Hause, Häftlinge und Sozialdienst fehlen bei der Arbeit
        if self.is_sick(r) || self.in_custody(r.id) || self.in_service(r.id) {
            return None;
        }
        match self.phase(r) {
            Phase::Schule | Phase::Studium => r.schule,
            p if p.works() && !self.homeoffice(r) => r.job,
            _ => None,
        }
        .filter(|b| self.buildings.contains_key(b))
    }

    /// Schicht, Beginn und Dauer in Stunden: Schule 7:36 für 5 Stunden,
    /// Universität 8 Uhr für 6 Stunden, sonst die eigene Schicht.
    pub fn duty_hours(&self, r: &Resident) -> (Schicht, f64, f64) {
        match self.phase(r) {
            Phase::Schule => (Schicht::Tag, 7.6, 5.0),
            Phase::Studium => (Schicht::Tag, 8.0, 6.0),
            _ => (r.schicht, r.start, self.shift_hours()),
        }
    }

    /// Verlässt Arbeitsplatz, Schule oder Universität (Anwesenheit zählen).
    pub(crate) fn leave_workplace(&mut self, rid: u32) {
        let Some(r) = self.residents.get_mut(&rid) else {
            return;
        };
        if !r.at_work {
            return;
        }
        r.at_work = false;
        let at = r
            .place
            .as_ref()
            .filter(|p| p.kind == PlaceKind::Gebaeude)
            .map(|p| p.id)
            .or(r.job);
        if let Some(b) = at.and_then(|j| self.buildings.get_mut(&j)) {
            b.anwesend = b.anwesend.saturating_sub(1);
        }
    }

    pub(crate) fn set_resident(&mut self, rid: u32, f: impl FnOnce(&mut Resident)) {
        if let Some(r) = self.residents.get_mut(&rid) {
            f(r);
        }
    }

    // ======================================================================= Orte
    pub fn building_place(&self, bid: u32) -> Option<Place> {
        let b = self.buildings.get(&bid)?;
        let p = &self.world.plots[b.plot];
        Some(Place {
            kind: PlaceKind::Gebaeude,
            id: bid,
            x: p.x,
            z: p.z,
            tile: Some(p.front),
            door: p.door,
            besuch: false,
        })
    }

    fn station_place(&self, sid: usize) -> Place {
        let st = &self.transit.stations[sid];
        Place {
            kind: PlaceKind::Station,
            id: sid as u32,
            x: st.px,
            z: st.pz,
            tile: (st.tile >= 0).then_some(st.tile as usize),
            door: (st.px, st.pz),
            besuch: false,
        }
    }

    fn current_place(&self, rid: u32) -> Option<Place> {
        let r = self.residents.get(&rid)?;
        if let Some(p) = &r.place {
            return Some(p.clone());
        }
        r.home.and_then(|h| self.building_place(h))
    }

    fn leisure_target(&mut self, rid: u32) -> Option<Place> {
        let bad = self.weather.aktuell.typ.is_bad();
        let options: &[(&str, f64)] = if bad {
            &[("park", 3.0), ("besuch", 6.0)]
        } else {
            &[("park", 6.0), ("besuch", 2.0), ("bummel", 2.0)]
        };
        let choice = self.rng.weighted(options).unwrap_or("park");
        let home = self.residents.get(&rid).and_then(|r| r.home);
        if choice == "besuch" {
            let hp = home
                .and_then(|h| self.buildings.get(&h))
                .map(|b| &self.world.plots[b.plot]);
            let cands: Vec<u32> = self
                .buildings
                .values()
                .filter(|b| b.kind == BuildingKind::Wohnen && Some(b.id) != home)
                .filter(|b| {
                    let p = &self.world.plots[b.plot];
                    hp.map(|hp| World::blocks_between(hp.x, hp.z, p.x, p.z) <= 7.0)
                        .unwrap_or(true)
                })
                .map(|b| b.id)
                .collect();
            if !cands.is_empty() {
                let pick = *self.rng.pick(&cands);
                let mut pl = self.building_place(pick)?;
                pl.besuch = true;
                return Some(pl);
            }
        }
        if choice == "bummel" {
            if let Some(from) = self.current_place(rid) {
                for _ in 0..6 {
                    let x = from.x + self.rng.range(-12.0, 12.0);
                    let z = from.z + self.rng.range(-12.0, 12.0);
                    if let Some(k) = self.world.tile_at(x, z) {
                        if self.world.typ[k] == ROAD && self.world.road_active[k] != 0 {
                            let (px, pz) = (self.world.tile_x(k), self.world.tile_z(k));
                            return Some(Place {
                                kind: PlaceKind::Bummel,
                                id: 0,
                                x: px,
                                z: pz,
                                tile: Some(k),
                                door: (px, pz),
                                besuch: false,
                            });
                        }
                    }
                }
            }
        }
        if self.world.park_tiles.is_empty() {
            return None;
        }
        let k = *self.rng.pick(&self.world.park_tiles);
        let x = self.world.tile_x(k) + self.rng.range(-0.35, 0.35);
        let z = self.world.tile_z(k) + self.rng.range(-0.35, 0.35);
        Some(Place {
            kind: PlaceKind::Park,
            id: 0,
            x,
            z,
            tile: Some(k),
            door: (x, z),
            besuch: false,
        })
    }

    // ======================================================================= Wege
    pub(crate) fn start_trip(&mut self, rid: u32, purpose: Purpose) {
        let Some(r) = self.residents.get(&rid) else {
            return;
        };
        let (home, wp) = (r.home, self.workplace(r));
        let (_, _, duty) = self.duty_hours(r);
        let employed = self.phase(r).works();
        let job = if employed { wp } else { None };
        let from = self.current_place(rid);
        let to = match purpose {
            Purpose::Work => {
                let Some(wp) = wp else {
                    return self.plan_from_home(rid, None);
                };
                self.building_place(wp)
            }
            Purpose::Home => {
                let Some(home) = home.filter(|h| self.buildings.contains_key(h)) else {
                    return;
                };
                self.building_place(home)
            }
            Purpose::Leisure => self.leisure_target(rid),
        };
        let (Some(from), Some(to)) = (from, to) else {
            let at = self.sim_ms + self.cal.hod_ms(1.0);
            return self.schedule(rid, at, Action::Plan);
        };
        self.leave_workplace(rid);
        let (mut legs, mode) = self.plan_legs(rid, &from, &to);
        if purpose == Purpose::Leisure && matches!(to.kind, PlaceKind::Park | PlaceKind::Bummel) {
            let stay = if to.kind == PlaceKind::Park {
                self.cal.hod_ms(self.rng.range(0.6, 2.2))
            } else {
                self.cal.hod_ms(self.rng.range(0.05, 0.2))
            };
            let rot = self.rng.range(-PI, PI);
            legs.push(Leg::Idle {
                x: to.x,
                z: to.z,
                dur: stay,
                rot,
            });
        }
        let now = self.sim_ms;
        let mut trip = Trip {
            purpose,
            legs,
            i: -1,
            to,
            start: now,
            mode,
            work_end: 0.0,
            stau: false,
            veh: 0,
            dep: 0.0,
        };
        if purpose == Purpose::Work {
            // Verkehrsanteile zählen nur Berufswege
            if employed {
                self.mode_ema.add(mode, 1.0);
                match mode {
                    TravelMode::Fuss => self.day_acc.fuss += 1.0,
                    TravelMode::Auto => self.day_acc.auto += 1.0,
                    TravelMode::Bahn => self.day_acc.bahn += 1.0,
                }
            }
            trip.work_end = now + self.cal.hod_ms(duty + self.rng.range(-0.3, 0.4));
            if mode == TravelMode::Auto {
                let hd = home.and_then(|h| self.buildings.get(&h)).map(|b| b.d);
                let jd = job.and_then(|j| self.buildings.get(&j)).map(|b| b.d);
                if let (Some(hd), Some(jd)) = (hd, jd) {
                    self.od_car[hd][jd] += 1.0;
                }
            }
        }
        self.set_resident(rid, |r| {
            if purpose == Purpose::Work {
                r.modus = Some(mode);
            }
            r.trip = Some(trip);
            r.ort = Ort::Unterwegs;
        });
        self.next_leg(rid);
    }

    fn plan_legs(&mut self, rid: u32, from: &Place, to: &Place) -> (Vec<Leg>, TravelMode) {
        let Some(r) = self.residents.get(&rid) else {
            return (Vec::new(), TravelMode::Fuss);
        };
        // Schüler und Studierende fahren nicht selbst
        let phase = self.phase(r);
        let (mut has_car, eco) = (
            r.auto && phase.works() || phase == Phase::Rente && r.auto,
            r.eco,
        );
        // Carsharing: ein Teil der Autobesitzer lässt das Auto stehen
        let autos = self.effect(Ziel::Autos);
        if has_car && autos < 0.0 {
            has_car = self.rng.chance((1.0 + autos).max(0.0));
        }
        let blocks = World::blocks_between(from.door.0, from.door.1, to.door.0, to.door.1);
        if blocks <= self.cfg.zu_fuss_bloecke {
            return (vec![self.walk_leg(rid, from, to)], TravelMode::Fuss);
        }
        let car = if has_car {
            self.car_leg(from, to)
        } else {
            None
        };
        let mut conn = None;
        if !self.transit.lines.is_empty() && self.trams_run() {
            let near_a = self.transit.stations_near(from.door.0, from.door.1, 16.0);
            let near_b = self.transit.stations_near(to.door.0, to.door.1, 16.0);
            if !near_a.is_empty() && !near_b.is_empty() {
                conn = self
                    .transit
                    .best_connection(&near_a, &near_b, self.sim_ms, WALK_SPEED);
            }
        }
        let car_sec = match &car {
            Some(Leg::Car { dur, .. }) => dur / 1000.0 + 15.0,
            _ => f64::INFINITY,
        };
        if let Some(c) = conn {
            if c.total < car_sec * (1.15 + eco * 0.9) || car.is_none() {
                let mut pa = self.station_place(c.a.station);
                let pb = self.station_place(c.b.station);
                let rot_a = self.transit.stations[c.a.station].rot;
                pa.x += self.rng.range(-0.25, 0.25);
                pa.door = (pa.x, pa.z);
                let legs = vec![
                    self.walk_leg(rid, from, &pa),
                    Leg::Wait {
                        line: c.line,
                        i: c.i,
                        j: c.j,
                        x: pa.x,
                        z: pa.z,
                        rot: rot_a,
                    },
                    Leg::Ride {
                        line: c.line,
                        i: c.i,
                        j: c.j,
                    },
                    self.walk_leg(rid, &pb, to),
                ];
                return (legs, TravelMode::Bahn);
            }
        }
        if let Some(car) = car {
            return (vec![car], TravelMode::Auto);
        }
        (vec![self.walk_leg(rid, from, to)], TravelMode::Fuss)
    }

    fn walk_leg(&mut self, rid: u32, from: &Place, to: &Place) -> Leg {
        let tiles = self.paths.find(&self.world, from.tile, to.tile, Mode::Walk);
        let mut pts: Vec<Pt> = vec![[from.door.0, from.door.1]];
        if let Some(tiles) = tiles {
            let core = simplify(&tiles_to_points(&self.world, &tiles));
            let core = offset_right(&core, 0.3 + ((rid as u64 * 37) % 10) as f64 / 100.0);
            pts.extend(round_corners(&core, 0.25, 2));
        }
        pts.push([to.door.0, to.door.1]);
        let len = poly_length(&pts);
        let old = self
            .residents
            .get(&rid)
            .map(|r| self.phase(r) == Phase::Rente)
            .unwrap_or(false);
        let slow = if old { 1.3 } else { 1.0 };
        Leg::Walk {
            pts: flatten(&pts),
            dur: ((len / WALK_SPEED) * 1000.0 * slow).max(500.0),
            len,
        }
    }

    fn car_leg(&mut self, from: &Place, to: &Place) -> Option<Leg> {
        let tiles = self
            .paths
            .find(&self.world, from.tile, to.tile, Mode::Car)?;
        if tiles.len() < 2 {
            return None;
        }
        let core = simplify(&tiles_to_points(&self.world, &tiles));
        let core = offset_right(&core, 0.2);
        let core = round_corners(&core, 0.4, 3);
        let len = poly_length(&core);
        let load: i64 = tiles.iter().map(|k| i64::from(self.tile_load[*k])).sum();
        let avg = load as f64 / tiles.len() as f64;
        // Straßenausbau, Verkehrsleitsystem, KI-Ampeln, autonome Fahrzeuge: weniger Stau
        let stau = (1.0 + self.effect(Ziel::Stau)).max(0.1);
        let cong = 1.0 + (avg - 1.2).max(0.0) * 0.4 * stau;
        Some(Leg::Car {
            pts: flatten(&core),
            dur: (len / CAR_SPEED) * cong * 1000.0,
            tiles,
            stau: cong > 1.7,
            len,
        })
    }

    pub(crate) fn next_leg(&mut self, rid: u32) {
        let Some(tr) = self.residents.get(&rid).and_then(|r| r.trip.as_ref()) else {
            return;
        };
        let (prev, veh) = (tr.leg().cloned(), tr.veh);
        if let Some(prev) = prev {
            self.end_leg(rid, &prev, veh);
        }
        let leg = {
            let Some(tr) = self.residents.get_mut(&rid).and_then(|r| r.trip.as_mut()) else {
                return;
            };
            tr.i += 1;
            tr.legs.get(tr.i as usize).cloned()
        };
        let Some(leg) = leg else {
            return self.arrive(rid);
        };
        let t = self.sim_ms;
        let (m, car_model) = match self.residents.get(&rid) {
            Some(r) => (r.m, r.car),
            None => return,
        };
        match leg {
            Leg::Walk { pts, dur, .. } => {
                self.show(
                    rid,
                    AgentMsg {
                        id: rid,
                        k: "w",
                        m,
                        p: pts,
                        r: None,
                        t0: t,
                        d: round(dur),
                    },
                    Ctx::Walk,
                );
                self.schedule(rid, t + dur, Action::Leg);
            }
            Leg::Car {
                pts,
                dur,
                tiles,
                stau,
                len,
            } => {
                for k in tiles.iter() {
                    self.tile_load[*k] += 1;
                }
                let kg = len * 0.12;
                for k in tiles.iter() {
                    self.add_pollution(*k, kg / tiles.len() as f64);
                }
                self.set_resident(rid, |r| {
                    if stau {
                        r.stau = t;
                    }
                    if let Some(tr) = r.trip.as_mut() {
                        tr.stau = stau;
                    }
                });
                self.show(
                    rid,
                    AgentMsg {
                        id: rid,
                        k: "c",
                        m: car_model,
                        p: pts,
                        r: None,
                        t0: t,
                        d: round(dur),
                    },
                    Ctx::Car,
                );
                self.schedule(rid, t + dur, Action::Leg);
            }
            Leg::Wait {
                line, i, x, z, rot, ..
            } => {
                let Some(l) = self.transit.line(line) else {
                    self.set_resident(rid, |r| {
                        if let Some(tr) = r.trip.as_mut() {
                            let at = tr.i as usize;
                            let end = (at + 2).min(tr.legs.len());
                            tr.legs.drain(at..end);
                            tr.i -= 1;
                        }
                    });
                    return self.next_leg(rid);
                };
                let dep = Transit::next_departure(l, i, t);
                self.set_resident(rid, |r| {
                    if let Some(tr) = r.trip.as_mut() {
                        tr.veh = dep.k;
                        tr.dep = dep.dep;
                    }
                });
                let msg = AgentMsg {
                    id: rid,
                    k: "i",
                    m,
                    p: vec![r2(x), r2(z)],
                    r: Some(r2(rot)),
                    t0: t,
                    d: round(dep.dep - t),
                };
                self.show(rid, msg, Ctx::Wait);
                self.schedule(rid, dep.dep, Action::Leg);
            }
            Leg::Ride { line, i, j } => {
                let Some(l) = self.transit.line(line) else {
                    self.set_resident(rid, |r| {
                        if let Some(tr) = r.trip.as_mut() {
                            tr.legs.remove(tr.i as usize);
                            tr.i -= 1;
                        }
                    });
                    return self.next_leg(rid);
                };
                let ride = Transit::ride_seconds(l, i, j);
                self.hide(rid);
                let (veh, dep) = self
                    .residents
                    .get(&rid)
                    .and_then(|r| r.trip.as_ref())
                    .map(|t| (t.veh, t.dep))
                    .unwrap_or((0, t));
                self.transit.board(line, veh, rid);
                let arr = dep + ride * 1000.0;
                self.schedule(rid, (t + 100.0).max(arr), Action::Leg);
            }
            Leg::Idle { x, z, dur, rot } => {
                let msg = AgentMsg {
                    id: rid,
                    k: "i",
                    m,
                    p: vec![r2(x), r2(z)],
                    r: Some(r2(rot)),
                    t0: t,
                    d: round(dur),
                };
                self.show(rid, msg, Ctx::Park);
                self.schedule(rid, t + dur, Action::Leg);
            }
        }
    }

    pub(crate) fn end_leg(&mut self, rid: u32, leg: &Leg, veh: usize) {
        match leg {
            Leg::Car { tiles, .. } => {
                for k in tiles.iter() {
                    self.tile_load[*k] = (self.tile_load[*k] - 1).max(0);
                }
            }
            Leg::Ride { line, .. } => self.transit.alight(*line, veh, rid),
            _ => {}
        }
    }

    fn arrive(&mut self, rid: u32) {
        let Some(tr) = self.residents.get_mut(&rid).and_then(|r| r.trip.take()) else {
            return;
        };
        self.hide(rid);
        let now = self.sim_ms;
        match tr.purpose {
            Purpose::Work => {
                let job = self.residents.get(&rid).and_then(|r| self.workplace(r));
                let Some(job) = job else {
                    self.set_resident(rid, |r| {
                        r.pendel = (now - tr.start) / 1000.0;
                        r.place = None;
                    });
                    return self.start_trip(rid, Purpose::Home);
                };
                if let Some(b) = self.buildings.get_mut(&job) {
                    b.anwesend += 1;
                }
                let place = self.building_place(job);
                self.set_resident(rid, |r| {
                    r.pendel = (now - tr.start) / 1000.0;
                    r.ort = Ort::Work;
                    r.at_work = true;
                    r.place = place;
                });
                self.schedule(rid, (now + 1000.0).max(tr.work_end), Action::Home);
            }
            Purpose::Home => {
                self.set_resident(rid, |r| {
                    r.ort = Ort::Home;
                    r.place = None;
                });
                self.plan_from_home(rid, None);
            }
            Purpose::Leisure => {
                let besuch = tr.to.besuch;
                self.set_resident(rid, |r| {
                    r.place = Some(tr.to);
                    if besuch {
                        r.ort = Ort::Freizeit;
                    }
                });
                if besuch {
                    let at = now + self.cal.hod_ms(self.rng.range(0.6, 2.0));
                    self.schedule(rid, at, Action::Home);
                } else {
                    self.schedule(rid, now + 200.0, Action::Home);
                }
            }
        }
    }

    pub(crate) fn show(&mut self, rid: u32, msg: AgentMsg, ctx: Ctx) {
        self.visible.insert(rid, msg.clone());
        self.emit(Event::Agent(msg));
        if self.rng.chance(0.3) {
            if let Some(k) = self.pick_emote(rid, ctx) {
                let d = self.rng.range(3500.0, 6500.0);
                self.show_emote(rid, k, d);
            }
        }
    }

    pub(crate) fn hide(&mut self, rid: u32) {
        if self.visible.remove(&rid).is_some() {
            self.emit(Event::Hide { id: rid });
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::config::HOUR;
    use crate::sim::model::{Ort, Purpose};
    use crate::sim::testutil::sim;

    mod trips {
        use super::*;

        #[test]
        fn residents_commute_and_come_home_within_a_day() {
            let mut s = sim(6);
            let mut seen_work = false;
            let mut seen_travel = false;
            for _ in 0..(24 * 120) {
                s.step(30_000.0);
                seen_work |= s.residents.values().any(|r| r.ort == Ort::Work);
                seen_travel |= s.residents.values().any(|r| r.trip.is_some());
            }
            assert!(seen_work, "jemand war bei der Arbeit");
            assert!(seen_travel, "jemand war unterwegs");
            // Anwesenheit passt zu den Einwohnern bei der Arbeit
            let at_work = s.residents.values().filter(|r| r.at_work).count() as u32;
            let anwesend: u32 = s.buildings.values().map(|b| b.anwesend).sum();
            assert_eq!(at_work, anwesend);
        }

        #[test]
        fn trip_to_work_without_job_plans_again() {
            let mut s = sim(6);
            let rid = *s.residents.keys().next().unwrap();
            s.end_trip_state(rid);
            s.quit_job(rid);
            s.start_trip(rid, Purpose::Work);
            assert!(s.residents[&rid].trip.is_none());
            assert!(!s.queue.is_empty());
            let _ = HOUR;
        }
    }

    mod shift_hours {
        use crate::sim::testutil::{learn, sim};

        #[test]
        fn unions_shorten_the_shift_by_one_hour() {
            let mut s = sim(61);
            assert_eq!(s.shift_hours(), 8.0);
            learn(&mut s, &["T1", "S1"]);
            assert_eq!(s.shift_hours(), 7.0);
        }

        #[test]
        fn shift_never_drops_below_four_hours() {
            let mut s = sim(61);
            s.research
                .wirkung
                .insert(crate::sim::tech::Ziel::Schichtdauer, -10.0);
            assert_eq!(s.shift_hours(), 4.0);
        }
    }

    mod workplace {
        use crate::sim::model::Phase;
        use crate::sim::testutil::sim;

        #[test]
        fn pupils_go_to_school_and_workers_to_their_job() {
            let mut s = sim(51);
            let rid = *s.residents.keys().next().unwrap();
            let job = s.residents[&rid].job;
            assert!(job.is_some());
            assert_eq!(s.workplace(&s.residents[&rid]), job);
            let school = s.build_public("schule").unwrap();
            let mut r = s.residents[&rid].clone();
            s.set_age(&mut r, 8.0);
            r.schule = Some(school);
            assert_eq!(s.phase(&r), Phase::Schule);
            assert_eq!(s.workplace(&r), Some(school));
            assert_eq!(s.duty_hours(&r).2, 5.0);
        }

        #[test]
        fn small_children_and_retirees_stay_without_duty() {
            let s = sim(51);
            let rid = *s.residents.keys().next().unwrap();
            let mut r = s.residents[&rid].clone();
            s.set_age(&mut r, 2.0);
            assert_eq!(s.workplace(&r), None);
            let ld = s.lifespan_days(&r);
            s.set_age(&mut r, ld * 0.9);
            assert_eq!(s.phase(&r), Phase::Rente);
            assert_eq!(s.workplace(&r), None);
        }
    }
}
