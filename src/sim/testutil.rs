//! Hilfen für Tests: Simulation mit festem Seed, fester Uhr und ohne Ausgaben.

use super::{FixedClock, Simulation};
use crate::config::Config;
use chrono::{TimeZone, Utc};

pub(crate) fn cfg(seed: u32) -> Config {
    Config {
        seed: Some(seed),
        stadt_name: "Teststadt".into(),
        ..Config::default()
    }
}

pub(crate) fn quiet_sim(cfg: Config) -> Simulation {
    let clock = FixedClock(Utc.with_ymd_and_hms(2026, 12, 10, 12, 0, 0).unwrap());
    Simulation::new(cfg, Box::new(clock), Box::new(|_| {}))
}

/// Neue Stadt mit 8 Einwohnern und festem Seed.
pub(crate) fn sim(seed: u32) -> Simulation {
    let mut s = quiet_sim(cfg(seed));
    s.init(None);
    s
}
