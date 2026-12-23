//! Schnellrechnung (Baustein B13): ein ganzer Tag in einem Schritt statt in 2.880
//! Schritten zu 30 s. Wege, Positionen, Figuren und Gedankenblasen entfallen.
//!
//! Was bleibt, einmal je Tag oder je Tag-Nacht-Zyklus:
//! - Tagesablauf als Erwartungswert: Anwesenheit in Betrieben und Schulen, Pendelzeit,
//!   Verkehrsmittel, Pendler je Viertel (für die Straßenbahnplanung), Abgase der Autos
//!   und Stau als Mittelwert über das Straßennetz.
//! - Treffen als Wahrscheinlichkeit: Gruppen am Arbeitsplatz, zu Hause und in der
//!   Freizeit (Park, Bummel, Besuch) statt echter Begegnungen.
//! - Zufriedenheit, Ruhestand, Arbeitssuche und Stellenwechsel je Zyklus.
//! - Stündlich wie bisher: Wetter, Versorgung, Katastrophen, Forschung, Zuzug, Tod,
//!   Luft; Bildungswege alle 6 Stunden; Verlauf und Tagesabschluss einmal am Tag.

use super::model::*;
use super::tech::Ziel;
use super::transit::{line_type, LineKind};
use super::world::World;
use super::Simulation;
use crate::config::{DAY, HOUR};
use std::collections::BTreeMap;

/// Bildungswege und Schulplanung alle so viele Stunden (statt stündlich).
pub const LEBEN_ALLE_STUNDEN: u32 = 6;
/// Treffen-Runden je Tag-Nacht-Zyklus am Arbeitsplatz, zu Hause und in der Freizeit
/// (in der Minutenrechnung trifft man sich jede Zyklusstunde, solange man dort ist).
/// Abgeglichen mit der Minutenrechnung: nach 160 Tagen liegen Einwohner, Zufriedenheit
/// und BIP im Mittel über mehrere Seeds innerhalb von 15 %.
pub const RUNDEN_ARBEIT: f64 = 8.0;
pub const RUNDEN_ZUHAUSE: f64 = 12.0;
pub const RUNDEN_FREIZEIT: f64 = 1.5;
/// Zeitfenster der Freizeit je Zyklus: im Park trifft man nur, wer zur selben Zeit dort ist.
pub const FREIZEIT_FENSTER: usize = 6;
/// Anteil der Autopendler, die zur gleichen Zeit unterwegs sind (Berufsverkehr).
pub const GLEICHZEITIG: f64 = 0.25;
/// Durchschnittliche Wartezeit an der Haltestelle ohne Fahrplan (Sekunden).
pub const WARTEN_S: f64 = 20.0;

/// Weg zur Arbeit, Schule oder Universität als Erwartungswert.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Pendelweg {
    pub mode: TravelMode,
    /// Sekunden je Weg ohne Stau
    pub sekunden: f64,
    /// Weglänge in Kacheln
    pub kacheln: f64,
}

impl Simulation {
    /// Ein ganzer Tag in einem Schritt (bis zur nächsten Tagesgrenze).
    pub fn step_day(&mut self) {
        self.enter_day_mode();
        let start = self.sim_ms;
        let end = ((start / DAY).floor() + 1.0) * DAY;
        let hours = ((end - start) / HOUR).round().max(1.0) as u32;
        let cycles = (DAY / self.cycle_ms).round().clamp(1.0, 24.0) as u32;
        let cycle_every = (24 / cycles).max(1);

        self.day_routine(cycles);
        self.day_meetings(cycles);
        self.plan_tram_lines();
        // Zufriedenheit nähert sich je Zyklus so weit wie in 24 Zyklusstunden
        let rate = 1.0 - (1.0 - super::hourly::GLUECK_ANGLEICHEN).powf(24.0);
        for h in 1..=hours {
            let t = start + f64::from(h) * HOUR;
            self.sim_ms = t;
            if h % cycle_every == 0 {
                self.day_cycle(rate);
            }
            self.hour_systems(t, h % LEBEN_ALLE_STUNDEN == 0 || h == hours);
            self.immigration(HOUR);
            self.deaths();
            self.environment(HOUR);
            if t % DAY == 0.0 {
                self.hour_sample(t);
            }
        }
        self.sim_ms = end;
        // Zuzug und Geburten planen Wege, die im Tagesschritt entfallen
        self.queue.clear();
        self.next_hour_at = end + HOUR;
        self.next_cycle_hour_at =
            (end / self.cycle_hour_ms).floor() * self.cycle_hour_ms + self.cycle_hour_ms;
        if std::mem::take(&mut self.karte_wachsen) {
            if let Err(e) = self.grow_map() {
                (self.log)(&format!("[sim] Karte konnte nicht wachsen: {e}"));
            }
        }
    }

    /// Schaltet in den Tagesschritt: niemand ist mehr unterwegs, alle sind zu Hause.
    pub fn enter_day_mode(&mut self) {
        if self.tagesschritt && self.queue.is_empty() {
            return;
        }
        self.tagesschritt = true;
        self.queue.clear();
        let ids: Vec<u32> = self.residents.keys().copied().collect();
        for rid in ids {
            self.leave_workplace(rid);
            self.set_resident(rid, |r| {
                r.trip = None;
                r.place = None;
                r.at_work = false;
                r.ort = Ort::Home;
            });
        }
        let hidden: Vec<u32> = self.visible.keys().copied().collect();
        for id in hidden {
            self.emit(Event::Hide { id });
        }
        self.visible.clear();
        self.tile_load.iter_mut().for_each(|v| *v = 0);
        self.transit.passengers.clear();
    }

    /// Weg von zu Hause zum Arbeitsplatz `job` ohne Wegsuche: Länge nach Blöcken,
    /// Verkehrsmittel wie bei der Minutenrechnung (zu Fuß, Bahn, Auto).
    pub(crate) fn commute(&mut self, r: &Resident, job: u32) -> Option<Pendelweg> {
        let home = self.buildings.get(&r.home?)?;
        let work = self.buildings.get(&job)?;
        let (a, b) = (
            self.world.plots[home.plot].door,
            self.world.plots[work.plot].door,
        );
        let blocks = World::blocks_between(a.0, a.1, b.0, b.1);
        let kacheln = (a.0 - b.0).abs() + (a.1 - b.1).abs();
        let phase = self.phase(r);
        let slow = if phase == Phase::Rente { 1.3 } else { 1.0 };
        let walk = Pendelweg {
            mode: TravelMode::Fuss,
            sekunden: (kacheln / super::routine::WALK_SPEED * slow).max(0.5),
            kacheln,
        };
        if blocks <= self.cfg.zu_fuss_bloecke {
            return Some(walk);
        }
        let mut has_car = r.auto && (phase.works() || phase == Phase::Rente);
        let autos = self.effect(Ziel::Autos);
        if has_car && autos < 0.0 {
            has_car = self.rng.chance((1.0 + autos).max(0.0));
        }
        let car_sec = if has_car {
            kacheln / super::routine::CAR_SPEED + 15.0
        } else {
            f64::INFINITY
        };
        if let Some(bahn) = self.tram_seconds(a, b) {
            if bahn < car_sec * (1.15 + r.eco * 0.9) || !has_car {
                return Some(Pendelweg {
                    mode: TravelMode::Bahn,
                    sekunden: bahn,
                    kacheln,
                });
            }
        }
        if has_car {
            return Some(Pendelweg {
                mode: TravelMode::Auto,
                sekunden: car_sec,
                kacheln,
            });
        }
        Some(walk)
    }

    /// Fahrzeit mit Bahn oder Straßenbahn, wenn eine Linie Haltestellen nahe an beiden
    /// Enden hat: Fußwege, mittlere Wartezeit, Fahrt.
    fn tram_seconds(&self, a: (f64, f64), b: (f64, f64)) -> Option<f64> {
        if self.transit.lines.is_empty() || !self.trams_run() {
            return None;
        }
        let near_a = self.transit.stations_near(a.0, a.1, 16.0);
        let near_b = self.transit.stations_near(b.0, b.1, 16.0);
        let mut best: Option<f64> = None;
        for na in &near_a {
            let sa = &self.transit.stations[na.station];
            for nb in &near_b {
                if na.station == nb.station {
                    continue;
                }
                let sb = &self.transit.stations[nb.station];
                let Some(line) = sa
                    .lines
                    .iter()
                    .filter(|l| sb.lines.contains(l))
                    .filter_map(|l| self.transit.line(*l))
                    .next()
                else {
                    continue;
                };
                let ride = ((sa.x - sb.x).abs() + (sa.z - sb.z).abs()) / line.speed.max(0.1)
                    + line_type(line.kind).dwell;
                let wait = if line.kind == LineKind::Ring {
                    WARTEN_S * 1.5
                } else {
                    WARTEN_S
                };
                let total = (na.walk + nb.walk) / super::routine::WALK_SPEED + wait + ride;
                if best.is_none_or(|x| total < x) {
                    best = Some(total);
                }
            }
        }
        best
    }

    /// Tagesablauf als Erwartungswert (siehe Moduldoku).
    pub(crate) fn day_routine(&mut self, cycles: u32) {
        let ids: Vec<u32> = self.residents.keys().copied().collect();
        let mut presence: BTreeMap<u32, f64> = BTreeMap::new();
        let mut away = 0.0;
        let mut cars: Vec<(u32, usize, usize, f64)> = Vec::new();
        let mut ways: Vec<(u32, Pendelweg)> = Vec::new();
        for rid in &ids {
            let Some(r) = self.residents.get(rid) else {
                continue;
            };
            let Some(job) = self.workplace(r) else {
                continue;
            };
            let (_, _, duty) = self.duty_hours(r);
            let employed = self.phase(r).works();
            let r = r.clone();
            let Some(way) = self.commute(&r, job) else {
                continue;
            };
            *presence.entry(job).or_default() += duty / 24.0;
            // Schicht und zwei Wege in Zyklusstunden
            let weg_h = 2.0 * way.sekunden * 1000.0 / (self.cycle_ms / 24.0);
            away += ((duty + weg_h) / 24.0).min(1.0);
            if employed {
                let trips = f64::from(cycles);
                self.mode_ema.add(way.mode, trips);
                match way.mode {
                    TravelMode::Fuss => self.day_acc.fuss += trips,
                    TravelMode::Auto => self.day_acc.auto += trips,
                    TravelMode::Bahn => self.day_acc.bahn += trips,
                }
            }
            if way.mode == TravelMode::Auto {
                let hd = r.home.and_then(|h| self.buildings.get(&h)).map(|b| b.d);
                let jd = self.buildings.get(&job).map(|b| b.d);
                if let (Some(hd), Some(jd)) = (hd, jd) {
                    if employed {
                        self.od_car[hd][jd] += 1.0;
                    }
                    let hf = r
                        .home
                        .and_then(|h| self.buildings.get(&h))
                        .map(|b| self.world.plots[b.plot].front);
                    let jf = self
                        .buildings
                        .get(&job)
                        .map(|b| self.world.plots[b.plot].front);
                    if let (Some(hf), Some(jf)) = (hf, jf) {
                        cars.push((r.id, hf, jf, way.kacheln));
                    }
                }
            }
            ways.push((r.id, way));
        }
        for b in self.buildings.values_mut() {
            b.anwesend = presence.get(&b.id).map_or(0, |p| p.round() as u32);
        }
        let n = self.residents.len().max(1) as f64;
        self.zuhause_anteil = (1.0 - away / n).clamp(0.3, 1.0);

        // Stau: gleichzeitige Autos auf dem genutzten Straßennetz
        let roads = self
            .world
            .road_active
            .iter()
            .filter(|v| **v != 0)
            .count()
            .max(1) as f64;
        let wege: f64 = cars.iter().map(|c| c.3).sum();
        let last = GLEICHZEITIG * wege / roads;
        let stau_wirkung = (1.0 + self.effect(Ziel::Stau)).max(0.1);
        let cong = 1.0 + (last - 1.2).max(0.0) * 0.4 * stau_wirkung;
        self.stau_pendler = if cong > 1.7 {
            cars.iter().map(|c| c.0).collect()
        } else {
            Vec::new()
        };
        // Abgase: je Fahrt 0,12 kg je Kachel, je zur Hälfte an beiden Enden
        let fahrten = 2.0 * f64::from(cycles);
        for (_, hf, jf, len) in &cars {
            let kg = len * 0.12 * fahrten / 2.0;
            self.add_pollution(*hf, kg);
            self.add_pollution(*jf, kg);
        }
        for (rid, way) in ways {
            let sek = if way.mode == TravelMode::Auto {
                way.sekunden * cong
            } else {
                way.sekunden
            };
            self.set_resident(rid, |r| {
                r.pendel = sek;
                r.modus = Some(way.mode);
            });
        }
    }

    /// Ein Tag-Nacht-Zyklus im Tagesschritt: Verkehr, Zufriedenheit, Arbeit.
    fn day_cycle(&mut self, rate: f64) {
        let now = self.sim_ms;
        for rid in std::mem::take(&mut self.stau_pendler) {
            self.set_resident(rid, |r| r.stau = now);
            self.stau_pendler.push(rid);
        }
        let ids: Vec<u32> = self.residents.keys().copied().collect();
        for rid in &ids {
            self.update_happiness_by(*rid, rate);
        }
        self.retire_and_seek_jobs(&ids);
        self.job_switching();
    }

    /// Treffen als Wahrscheinlichkeit: Gruppen am Arbeitsplatz, zu Hause und in der Freizeit.
    pub(crate) fn day_meetings(&mut self, cycles: u32) {
        let c = f64::from(cycles);
        // am Arbeitsplatz trifft man nur, wer in derselben Schicht ist
        let mut work: BTreeMap<(u32, u8), Vec<u32>> = BTreeMap::new();
        let mut home: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        let mut by_district: BTreeMap<usize, Vec<u32>> = BTreeMap::new();
        for r in self.residents.values() {
            if let Some(job) = self.workplace(r) {
                let (schicht, _, _) = self.duty_hours(r);
                work.entry((job, schicht as u8)).or_default().push(r.id);
            }
            if let Some(h) = r.home {
                home.entry(h).or_default().push(r.id);
                if let Some(b) = self.buildings.get(&h) {
                    by_district.entry(b.d).or_default().push(h);
                }
            }
        }
        for list in by_district.values_mut() {
            list.dedup();
        }
        for ids in work.into_values() {
            self.group_meetings(&ids, RUNDEN_ARBEIT * c);
        }
        // Freizeit: je Zyklus geht ein Teil hinaus (wie in der Minutenrechnung)
        let bad = self.weather.aktuell.typ.is_bad();
        let factor = (1.0 + self.effect(Ziel::Freizeitwege)).max(0.0);
        let chance = if bad { 0.15 } else { 0.4 } * factor;
        let options: &[(u8, f64)] = if bad {
            &[(0, 3.0), (2, 6.0)]
        } else {
            &[(0, 6.0), (2, 2.0), (1, 2.0)]
        };
        let ids: Vec<u32> = self.residents.keys().copied().collect();
        for _ in 0..cycles {
            // Park und Bummel: wer zur gleichen Zeit dort ist (Zeitfenster am Abend)
            let mut park: Vec<Vec<u32>> = vec![Vec::new(); FREIZEIT_FENSTER];
            let mut bummel: Vec<Vec<u32>> = vec![Vec::new(); FREIZEIT_FENSTER];
            let mut visits: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
            for rid in &ids {
                let Some(r) = self.residents.get(rid) else {
                    continue;
                };
                if self.phase(r) == Phase::Kind || self.in_custody(*rid) {
                    continue;
                }
                let d = r.home.and_then(|h| self.buildings.get(&h)).map(|b| b.d);
                if !self.rng.chance(chance) {
                    continue;
                }
                let slot = self.rng.int(0, FREIZEIT_FENSTER as i64 - 1) as usize;
                match self.rng.weighted(options).unwrap_or(0) {
                    0 => park[slot].push(*rid),
                    1 => bummel[slot].push(*rid),
                    _ => {
                        let Some(cands) = d.and_then(|d| by_district.get(&d)) else {
                            continue;
                        };
                        let target = *self.rng.pick(cands);
                        visits.entry(target).or_default().push(*rid);
                    }
                }
            }
            for (h, guests) in visits {
                let mut ids = home.get(&h).cloned().unwrap_or_default();
                ids.extend(guests);
                self.group_meetings(&ids, RUNDEN_FREIZEIT);
            }
            for ids in park {
                self.group_meetings(&ids, RUNDEN_FREIZEIT);
            }
            for ids in bummel {
                self.group_meetings(&ids, RUNDEN_FREIZEIT * 0.3);
            }
        }
        for ids in home.into_values() {
            self.group_meetings(&ids, RUNDEN_ZUHAUSE * c);
        }
    }

    /// `runden` Treffen-Runden in einer Gruppe: je Runde ein Viertel der Gruppe (mindestens
    /// eins), Gegenüber wie in der Minutenrechnung (`pick_counterpart`).
    fn group_meetings(&mut self, ids: &[u32], runden: f64) {
        let n = ids.len();
        if n < 2 || runden <= 0.0 {
            return;
        }
        let mut rounds = runden.floor() as usize;
        if self.rng.chance(runden.fract()) {
            rounds += 1;
        }
        for _ in 0..rounds {
            for _ in 0..(n / 4).max(1) {
                let a = ids[self.rng.int(0, n as i64 - 1) as usize];
                if let Some(b) = self.pick_counterpart(a, ids).filter(|b| *b != a) {
                    self.meet(a, b);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::testutil::{cfg, quiet_sim, sim};

    fn town(seed: u32, n: usize) -> Simulation {
        let mut c = cfg(seed);
        c.start_einwohner = n;
        let mut s = quiet_sim(c);
        s.create();
        s
    }

    mod step_day {
        use super::*;

        #[test]
        fn advances_to_the_next_day_and_closes_it() {
            let mut s = town(3, 60);
            s.step_day();
            assert_eq!(s.sim_ms, DAY);
            assert_eq!(s.history.tage.len(), 1);
            s.step_day();
            assert_eq!(s.sim_ms, 2.0 * DAY);
            assert_eq!(s.history.tage.len(), 2);
            assert_eq!(s.history.tage[1].tag, 2);
        }

        #[test]
        fn nobody_travels_and_no_figures_are_sent() {
            let mut s = town(3, 60);
            s.step_day();
            assert!(s.queue.is_empty());
            assert!(s
                .residents
                .values()
                .all(|r| r.trip.is_none() && r.ort == Ort::Home));
            assert!(!s.outbox.iter().any(|e| matches!(e, Event::Agent(_))));
        }

        #[test]
        fn people_work_age_and_research_goes_on() {
            let mut s = town(4, 120);
            for _ in 0..10 {
                s.step_day();
            }
            let workers = s.residents.values().filter(|r| r.job.is_some()).count();
            assert!(workers > 30, "{workers} mit Stelle");
            assert!(s.residents.values().all(|r| r.glueck > 0.0));
            assert!(s.research.punkte > 0.0 || !s.research.erforscht.is_empty());
        }

        #[test]
        fn a_running_city_switches_from_minutes_to_days() {
            let mut s = town(5, 60);
            for _ in 0..200 {
                s.step(30_000.0);
            }
            assert!(!s.queue.is_empty());
            s.step_day();
            assert!(s.tagesschritt);
            assert_eq!(s.sim_ms, DAY);
            assert!(s.residents.values().all(|r| !r.at_work));
        }
    }

    mod commute {
        use super::*;

        #[test]
        fn short_ways_are_walked_and_long_ways_driven_with_a_car() {
            let mut s = town(6, 80);
            let r = s
                .residents
                .values()
                .find(|r| r.home.is_some() && r.job.is_some())
                .cloned()
                .unwrap();
            let home = r.home.unwrap();
            let way = s.commute(&r, home).unwrap();
            assert_eq!(way.mode, TravelMode::Fuss);
            assert!(way.kacheln < 1.0);
            // weit entfernter Betrieb: mit Auto fährt man
            let far = s
                .buildings
                .values()
                .max_by(|a, b| {
                    let pa = &s.world.plots[a.plot];
                    let pb = &s.world.plots[b.plot];
                    let ph = &s.world.plots[s.buildings[&home].plot];
                    let da = (pa.x - ph.x).abs() + (pa.z - ph.z).abs();
                    let db = (pb.x - ph.x).abs() + (pb.z - ph.z).abs();
                    da.total_cmp(&db)
                })
                .map(|b| b.id)
                .unwrap();
            let mut driver = r.clone();
            driver.auto = true;
            driver.eco = 0.0;
            let way = s.commute(&driver, far).unwrap();
            assert_eq!(way.mode, TravelMode::Auto);
            let mut walker = r;
            walker.auto = false;
            let way = s.commute(&walker, far).unwrap();
            assert_ne!(way.mode, TravelMode::Auto);
            assert!(way.sekunden > 30.0);
        }

        #[test]
        fn without_a_home_there_is_no_way() {
            let mut s = town(6, 40);
            let mut r = s.residents.values().next().cloned().unwrap();
            r.home = None;
            let job = *s.buildings.keys().next().unwrap();
            assert!(s.commute(&r, job).is_none());
        }
    }

    mod day_routine {
        use super::*;

        #[test]
        fn workers_are_counted_as_present_and_modes_add_up() {
            let mut s = town(7, 150);
            s.enter_day_mode();
            s.day_routine(4);
            let present: u32 = s.buildings.values().map(|b| b.anwesend).sum();
            assert!(present > 0);
            let trips = s.day_acc.fuss + s.day_acc.auto + s.day_acc.bahn;
            let workers = s
                .residents
                .values()
                .filter(|r| s.phase(r).works() && s.workplace(r).is_some())
                .count();
            assert_eq!(trips, 4.0 * workers as f64);
            assert!(s.zuhause_anteil < 1.0 && s.zuhause_anteil > 0.3);
        }

        #[test]
        fn car_commuters_fill_the_commuter_matrix_and_the_air() {
            let mut s = town(8, 150);
            s.enter_day_mode();
            for r in s.residents.values_mut() {
                r.auto = true;
                r.eco = 0.0;
            }
            let before = s.day_acc.emission_kg;
            s.day_routine(4);
            let od: f64 = s.od_car.iter().flatten().sum();
            assert!(od > 0.0);
            assert!(s.day_acc.emission_kg > before);
        }
    }

    mod day_meetings {
        use super::*;

        #[test]
        fn colleagues_and_households_get_to_know_each_other() {
            let mut s = town(9, 120);
            s.enter_day_mode();
            let before: usize = s
                .residents
                .keys()
                .map(|id| s.social.contacts(*id).len())
                .sum();
            for _ in 0..5 {
                s.day_meetings(4);
            }
            let after: usize = s
                .residents
                .keys()
                .map(|id| s.social.contacts(*id).len())
                .sum();
            assert!(after > before, "{before} → {after}");
        }

        #[test]
        fn a_single_person_meets_nobody() {
            let mut s = sim(9);
            let ids: Vec<u32> = s.residents.keys().copied().take(1).collect();
            let before = s.social.contacts(ids[0]).len();
            s.group_meetings(&ids, 10.0);
            assert_eq!(s.social.contacts(ids[0]).len(), before);
        }
    }

    mod environment {
        use super::*;

        #[test]
        fn one_long_step_spreads_smoke_like_many_short_ones() {
            let mut a = town(10, 40);
            a.pollution.iter_mut().for_each(|v| *v = 0.0);
            let mid = a.cells * a.cells / 2;
            a.pollution[mid] = 100.0;
            a.buildings.clear();
            let mut b = quiet_sim(cfg(10));
            b.world = a.world.clone();
            b.cells = a.cells;
            b.weather = a.weather.clone();
            b.pollution = a.pollution.clone();
            for _ in 0..120 {
                a.environment(30_000.0);
            }
            b.environment(HOUR);
            let near = |s: &Simulation| s.pollution[mid + 1];
            let ratio = near(&b) / near(&a);
            assert!((0.7..1.3).contains(&ratio), "Verhältnis {ratio}");
            let total = |s: &Simulation| s.pollution.iter().sum::<f32>();
            assert!((total(&b) / total(&a) - 1.0).abs() < 0.1);
        }
    }
}
