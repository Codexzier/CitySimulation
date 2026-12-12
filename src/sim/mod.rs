//! Die eigentliche Stadtsimulation: Einwohner, Gebäude, Verkehr, Umwelt, Statistik.
//!
//! Die Logik ist auf mehrere Module verteilt, die alle `impl Simulation` erweitern:
//! Bevölkerung, Arbeit, Tagesablauf/Wege, Gedanken, Umwelt, Stundentakt,
//! Straßenbahnbau, Statistik, Browser-Ansicht und Spielstand.

pub mod calendar;
pub mod catalog;
pub mod economy;
pub mod emotes;
pub mod environment;
pub mod hourly;
pub mod life;
pub mod model;
pub mod names;
pub mod paths;
pub mod population;
pub mod research;
pub mod routine;
pub mod social;
pub mod state;
pub mod stats;
pub mod supply;
pub mod tech;
pub mod tempo;
pub mod tram;
pub mod transit;
pub mod view;
pub mod weather;
pub mod work;
pub mod world;

#[cfg(test)]
pub(crate) mod testutil;

use crate::config::{Config, DAY, HOUR};
use crate::util::heap::MinHeap;
use crate::util::rng::Rng;
use calendar::Calendar;
use chrono::{DateTime, Utc};
use model::*;
use paths::PathFinder;
use std::collections::{BTreeMap, HashMap};
use transit::Transit;
use weather::WeatherModel;
use world::{World, DISTRICTS, IND_DISTRICTS};

/// Wanduhr für Gründungsdatum und Datum im Verlauf (in Tests ersetzbar).
pub trait WallClock: Send {
    fn now(&self) -> DateTime<Utc>;
}

pub struct SystemClock;

impl WallClock for SystemClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }
}

/// Feste Uhr für Tests.
pub struct FixedClock(pub DateTime<Utc>);

impl WallClock for FixedClock {
    fn now(&self) -> DateTime<Utc> {
        self.0
    }
}

/// Ausgabe von Meldungen (in Tests stumm).
pub type LogFn = Box<dyn Fn(&str) + Send>;

pub fn iso(t: DateTime<Utc>) -> String {
    t.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

pub struct Simulation {
    pub cfg: Config,
    pub clock: Box<dyn WallClock>,
    pub log: LogFn,
    pub cal: Calendar,
    pub cycle_ms: f64,
    /// Stufe des Test-Tempos (1, 10, 50, 100), wird nicht gespeichert
    pub tempo: u32,
    pub outbox: Vec<Event>,
    pub visible: BTreeMap<u32, AgentMsg>,
    pub(crate) queue: MinHeap<QItem>,
    pub residents: BTreeMap<u32, Resident>,
    pub buildings: BTreeMap<u32, Building>,
    pub weather: WeatherModel,
    /// Wetter hat sich geändert und muss an die Browser
    pub weather_changed: bool,
    pub perf: Perf,
    pub zuzug: Zuzug,
    pub news: Vec<News>,
    /// Versorgung mit Nahrung, Wasser, Strom; Müll (Baustein B3)
    pub supply: supply::Supply,
    /// Forschungsstand (Baustein B4)
    pub research: research::Research,
    /// Einwohnerleben: Reisende, Rekorde, Aussterben (Baustein B5)
    pub life: life::Life,
    /// Nähe zwischen Einwohnern (Baustein B5)
    pub social: social::Social,
    /// Wirtschaft (ab M4)
    pub economy: economy::Economy,

    pub seed: u32,
    pub rng: Rng,
    pub blocks: usize,
    pub world: World,
    pub transit: Transit,
    pub paths: PathFinder,
    pub sim_ms: f64,
    pub next_rid: u32,
    pub next_bid: u32,
    pub founded: String,

    pub(crate) tile_load: Vec<i32>,
    pub(crate) cells: usize,
    pub pollution: Vec<f32>,
    pub(crate) od_car: Vec<Vec<f64>>,
    pub(crate) od_prev: Vec<Vec<f64>>,
    pub(crate) tram_cooldown: BTreeMap<String, f64>,
    pub history: History,
    pub day_acc: DayAcc,
    pub(crate) mode_ema: ModeEma,
    pub(crate) immigration_acc: f64,
    pub(crate) emission_rate: f64,
    pub(crate) emission_window: f64,
    pub(crate) emote_acc: f64,
    pub(crate) building_emote_acc: f64,
    pub(crate) next_hour_at: f64,
    pub(crate) cycle_hour_ms: f64,
    pub(crate) next_cycle_hour_at: f64,
    pub(crate) last_death_check: f64,
}

impl Simulation {
    pub fn new(cfg: Config, clock: Box<dyn WallClock>, log: LogFn) -> Self {
        let cycle_ms = 2.0 * cfg.tag_nacht_wechsel_ms;
        let cal = Calendar::new(cycle_ms, cfg.jahr_ms);
        let mut rng = Rng::new(1);
        let world = World::new(cfg.stadt_bloecke, &mut rng);
        let paths = PathFinder::new(&world);
        let perf = Perf {
            cpu: 0.0,
            limit_einwohner: cfg.max_einwohner,
            gedrosselt: false,
            rate_ist: cfg.zeitraffer,
        };
        Self {
            cal,
            cycle_ms,
            tempo: 1,
            outbox: Vec::new(),
            visible: BTreeMap::new(),
            queue: MinHeap::new(),
            residents: BTreeMap::new(),
            buildings: BTreeMap::new(),
            weather: WeatherModel::new(0),
            weather_changed: true,
            perf,
            zuzug: Zuzug {
                aktiv: true,
                grund: String::new(),
            },
            news: Vec::new(),
            supply: supply::Supply::default(),
            research: research::Research::default(),
            life: life::Life::default(),
            social: social::Social::default(),
            economy: economy::Economy::new(cfg.wirtschaft),
            seed: 0,
            rng,
            blocks: cfg.stadt_bloecke,
            world,
            transit: Transit::new(),
            paths,
            sim_ms: 0.0,
            next_rid: 1,
            next_bid: 1,
            founded: String::new(),
            tile_load: Vec::new(),
            cells: 0,
            pollution: Vec::new(),
            od_car: vec![vec![0.0; DISTRICTS.len()]; DISTRICTS.len()],
            od_prev: vec![vec![0.0; DISTRICTS.len()]; DISTRICTS.len()],
            tram_cooldown: BTreeMap::new(),
            history: History::default(),
            day_acc: DayAcc::default(),
            mode_ema: ModeEma {
                fuss: 1.0,
                auto: 0.0,
                bahn: 0.0,
            },
            immigration_acc: 0.0,
            emission_rate: 0.0,
            emission_window: 0.0,
            emote_acc: 0.0,
            building_emote_acc: 0.0,
            next_hour_at: 0.0,
            cycle_hour_ms: 0.0,
            next_cycle_hour_at: 0.0,
            last_death_check: 0.0,
            cfg,
            clock,
            log,
        }
    }

    // ======================================================================= Aufbau
    /// Lädt den Spielstand oder gründet eine neue Stadt.
    pub fn init(&mut self, saved: Option<state::SavedState>) {
        if let Some(s) = saved {
            if s.version == state::STATE_VERSION {
                match self.restore(s) {
                    Ok(()) => {
                        (self.log)(&format!(
                            "[sim] Stadt geladen: {} Einwohner, Tag {}",
                            self.residents.len(),
                            self.day_index() + 1
                        ));
                        return;
                    }
                    Err(err) => (self.log)(&format!(
                        "[sim] Spielstand defekt, gründe neue Stadt: {err}"
                    )),
                }
            } else {
                (self.log)(&format!(
                    "[sim] Spielstand Version {} wird nicht unterstützt, gründe neue Stadt",
                    s.version
                ));
            }
            *self = Self::new(
                self.cfg.clone(),
                std::mem::replace(&mut self.clock, Box::new(SystemClock)),
                std::mem::replace(&mut self.log, Box::new(|_| {})),
            );
        }
        self.create();
        (self.log)(&format!(
            "[sim] Neue Stadt „{}“ gegründet (Seed {})",
            self.cfg.stadt_name, self.seed
        ));
    }

    /// Gründet eine neue Stadt mit `START_EINWOHNER` Einwohnern in Haushalten.
    pub fn create(&mut self) {
        let n = self.cfg.start_einwohner;
        self.create_with(|s| s.populate_start(n));
    }

    /// Gründung mit eigener Startbevölkerung (Tests setzen Einzelpersonen ein).
    pub(crate) fn create_with(&mut self, populate: impl FnOnce(&mut Self)) {
        self.seed = self.cfg.seed.unwrap_or_else(random_seed);
        self.rng = Rng::new(self.seed ^ 0x5bd1_e995);
        self.blocks = self.cfg.stadt_bloecke;
        self.world = World::new(self.blocks, &mut Rng::new(self.seed));
        self.transit = Transit::new();
        self.paths = PathFinder::new(&self.world);
        self.weather = WeatherModel::new(self.seed);
        self.sim_ms = 0.0;
        self.next_rid = 1;
        self.next_bid = 1;
        self.founded = iso(self.clock.now());
        self.init_runtime();
        // während der Gründung bekommen alle Startbewohner Arbeit (start_economy beendet das)
        self.economy = economy::Economy::new(self.cfg.wirtschaft);
        self.economy.gruendung = true;
        self.transit.build_ring(&mut self.world, 0.0);
        for d in IND_DISTRICTS {
            self.build_factory(d);
        }
        self.supply = supply::Supply::default();
        self.plan_supply();
        self.research = research::Research::default();
        self.plan_research();
        self.life = life::Life::default();
        self.social = social::Social::default();
        populate(self);
        self.life.hoechstzahl = self.residents.len();
        self.life.hoechst_t = 0.0;
        // Rathaus, Schulen, Universität; Schüler bekommen ihre Schule
        self.plan_education();
        for rid in self.residents.keys().copied().collect::<Vec<_>>() {
            self.assign_education(rid);
        }
        // Bauernhöfe für 1/5 der Einwohner, Lager zum Start gefüllt
        self.start_supply();
        // Wirtschaft: Kasse, Preise und Gebäudezustand der neuen Stadt
        self.start_economy();
        self.world.update_roads();
        self.update_weather();
        self.outbox.clear();
    }

    pub(crate) fn init_runtime(&mut self) {
        let n = self.world.tile_count();
        self.tile_load = vec![0; n];
        self.cells = self.world.size.div_ceil(5);
        if self.pollution.len() != self.cells * self.cells {
            self.pollution = vec![0.0; self.cells * self.cells];
        }
        self.emission_window = 0.0;
        self.emote_acc = 0.0;
        self.building_emote_acc = 0.0;
        self.next_hour_at = (self.sim_ms / HOUR).floor() * HOUR + HOUR;
        self.cycle_hour_ms = self.cycle_ms / 24.0;
        self.next_cycle_hour_at =
            (self.sim_ms / self.cycle_hour_ms).floor() * self.cycle_hour_ms + self.cycle_hour_ms;
        self.last_death_check = 0.0;
        self.transit.passengers = HashMap::new();
    }

    // ======================================================================= Zeit
    pub fn hod(&self) -> f64 {
        self.cal.hod(self.sim_ms)
    }

    pub fn day_index(&self) -> i64 {
        self.cal.day_index(self.sim_ms)
    }

    pub fn age_days(&self, r: &Resident) -> f64 {
        (self.sim_ms - r.geb) / DAY
    }

    pub fn phase_of(&self, rid: u32) -> Option<Phase> {
        self.residents.get(&rid).map(|r| self.phase(r))
    }

    /// Schreibt das Zufallswetter fort und meldet die Änderung.
    pub fn update_weather(&mut self) {
        self.weather.update(self.sim_ms, &self.cal);
        self.weather_changed = true;
    }

    pub fn current_weather(&self) -> &weather::Weather {
        &self.weather.aktuell
    }

    // ======================================================================= Ereignisse
    pub(crate) fn schedule(&mut self, rid: u32, t: f64, a: Action) {
        let Some(r) = self.residents.get_mut(&rid) else {
            return;
        };
        r.seq += 1;
        let seq = r.seq;
        self.queue.push(t, QItem { rid, seq, a });
    }

    pub(crate) fn emit(&mut self, ev: Event) {
        self.outbox.push(ev);
    }

    /// Ein Simulationsschritt über `dt_sim` Millisekunden Simulationszeit.
    pub fn step(&mut self, dt_sim: f64) {
        let end = self.sim_ms + dt_sim;
        while let Some(t) = self.queue.peek_key() {
            if t > end {
                break;
            }
            let Some((_, ev)) = self.queue.pop() else {
                break;
            };
            if t > self.sim_ms {
                self.sim_ms = t;
            }
            match self.residents.get(&ev.rid) {
                Some(r) if r.seq == ev.seq => {}
                _ => continue,
            }
            self.handle(ev.rid, ev.a);
        }
        self.sim_ms = end;
        while self.next_cycle_hour_at <= end {
            let t = self.next_cycle_hour_at;
            self.on_cycle_hour(t);
            self.next_cycle_hour_at += self.cycle_hour_ms;
        }
        while self.next_hour_at <= end {
            let t = self.next_hour_at;
            self.on_hour(t);
            self.next_hour_at += HOUR;
        }
        self.immigration(dt_sim);
        if end - self.last_death_check > 2000.0 || dt_sim > 2000.0 {
            self.deaths();
            self.last_death_check = end;
        }
        self.environment(dt_sim);
        self.random_emotes(dt_sim);
    }

    fn handle(&mut self, rid: u32, a: Action) {
        match a {
            Action::Work => self.start_trip(rid, Purpose::Work),
            Action::Home => self.start_trip(rid, Purpose::Home),
            Action::Leisure => self.start_trip(rid, Purpose::Leisure),
            Action::Leg => self.next_leg(rid),
            Action::Plan => self.plan_from_home(rid, None),
        }
    }

    pub fn push_news(&mut self, text: String) {
        self.news.push(News {
            t: self.sim_ms,
            text,
        });
        if self.news.len() > 200 {
            let cut = self.news.len() - 200;
            self.news.drain(0..cut);
        }
    }
}

fn random_seed() -> u32 {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let mut h = RandomState::new().build_hasher();
    h.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0),
    );
    (h.finish() as u32) & 0x7fff_ffff
}
