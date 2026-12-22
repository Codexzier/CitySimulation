//! Hilfen für Tests: Simulation mit festem Seed, fester Uhr und ohne Ausgaben.

use super::{FixedClock, Simulation};
use crate::config::Config;
use chrono::{TimeZone, Utc};

pub(crate) fn cfg(seed: u32) -> Config {
    Config {
        seed: Some(seed),
        stadt_name: "Teststadt".into(),
        start_einwohner: 8,
        zuzug_modus: crate::config::ZuzugModus::Stuendlich,
        // ohne Konjunktur, Forschungs- und Emissionsfaktoren wie vor der Wirtschaft
        wirtschaft: crate::sim::economy::System::Kommunismus,
        // Forschung wie vor der Selbststeuerung (B10); deren Tests stellen sie selbst ein
        forschungswahl: crate::sim::steering::Forschungswahl::Hand,
        ..Config::default()
    }
}

pub(crate) fn quiet_sim(cfg: Config) -> Simulation {
    let clock = FixedClock(Utc.with_ymd_and_hms(2026, 12, 10, 12, 0, 0).unwrap());
    Simulation::new(cfg, Box::new(clock), Box::new(|_| {}))
}

/// Neue Stadt mit 8 erwachsenen Einwohnern (Zuzug, keine Haushalte) und festem Seed.
pub(crate) fn sim(seed: u32) -> Simulation {
    let mut s = quiet_sim(cfg(seed));
    s.create_with(|s| {
        for _ in 0..8 {
            s.spawn_resident(0.0);
        }
    });
    s
}

/// Trägt Forschungsstufen als erforscht ein und zieht die Wirkungen nach.
pub(crate) fn learn(s: &mut Simulation, ids: &[&str]) {
    for id in ids {
        s.research.erforscht.push((*id).to_string());
    }
    s.research.refresh();
    s.refresh_effects();
}
