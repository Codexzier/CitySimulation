//! Abgleich der Schnellrechnung (Baustein B13) mit der Minutenrechnung.
//!
//! Beide Tests rechnen viele Simulationstage und laufen nur im Release-Bau:
//! `cargo test --release --test tagesschritt -- --ignored`

use chrono::{TimeZone, Utc};
use citysimulation::config::{Config, DAY};
use citysimulation::sim::{FixedClock, Simulation};
use std::time::Instant;

/// Seeds für den Mittelwert: eine einzelne Stadt schwankt auch in der Minutenrechnung stark.
const SEEDS: [u32; 4] = [7, 8, 9, 10];
/// Zwei Jahre zu 80 Tagen.
const TAGE: usize = 160;

fn new_sim(seed: u32, einwohner: usize) -> Simulation {
    let c = Config {
        seed: Some(seed),
        stadt_name: "Teststadt".into(),
        start_einwohner: einwohner,
        ..Config::default()
    };
    let clock = FixedClock(Utc.with_ymd_and_hms(2026, 12, 23, 12, 0, 0).unwrap());
    let mut s = Simulation::new(c, Box::new(clock), Box::new(|_| {}));
    s.init(None);
    s
}

fn minute_day(s: &mut Simulation) {
    let ziel = s.sim_ms + DAY;
    while s.sim_ms < ziel {
        s.step(30_000.0);
        s.outbox.clear();
    }
}

fn fast_day(s: &mut Simulation) {
    s.step_day();
    s.outbox.clear();
}

/// Einwohner, mittlere Zufriedenheit und BIP nach `TAGE` Tagen.
fn outcome(seed: u32, fast: bool) -> [f64; 3] {
    let mut s = new_sim(seed, 500);
    for _ in 0..TAGE {
        if fast {
            fast_day(&mut s);
        } else {
            minute_day(&mut s);
        }
    }
    let n = s.residents.len().max(1) as f64;
    let glueck = s.residents.values().map(|r| r.glueck).sum::<f64>() / n;
    [s.residents.len() as f64, glueck, s.economy.kennzahlen.bip]
}

fn mean(fast: bool) -> [f64; 3] {
    let runs: Vec<_> = SEEDS
        .iter()
        .map(|seed| {
            let seed = *seed;
            std::thread::spawn(move || outcome(seed, fast))
        })
        .collect();
    let mut sum = [0.0; 3];
    for r in runs {
        let v = r.join().unwrap();
        for i in 0..3 {
            sum[i] += v[i] / SEEDS.len() as f64;
        }
    }
    sum
}

#[test]
#[ignore = "rechnet zwei Jahre in Minuten- und Tagesschritten, nur mit --release"]
fn two_years_in_day_steps_match_the_minute_calculation() {
    let fast = mean(true);
    let minute = mean(false);
    for (i, name) in ["Einwohner", "Zufriedenheit", "BIP"].iter().enumerate() {
        let diff = fast[i] / minute[i] - 1.0;
        println!(
            "{name}: Tagesschritt {:.1}, Minuten {:.1}, {:+.1} %",
            fast[i],
            minute[i],
            diff * 100.0
        );
        assert!(
            diff.abs() <= 0.15,
            "{name} weicht um {:+.1} % ab",
            diff * 100.0
        );
    }
}

#[test]
#[ignore = "misst Laufzeiten, nur mit --release"]
fn a_day_step_is_much_faster_than_a_day_in_minutes() {
    let mut fast = new_sim(7, 1_000);
    let mut minute = new_sim(7, 1_000);
    // erst einschwingen: Arbeit, Wohnungen und Schulen sind verteilt
    for _ in 0..3 {
        fast_day(&mut fast);
        minute_day(&mut minute);
    }
    let t = Instant::now();
    for _ in 0..10 {
        fast_day(&mut fast);
    }
    let fast_s = t.elapsed().as_secs_f64() / 10.0;
    let t = Instant::now();
    for _ in 0..3 {
        minute_day(&mut minute);
    }
    let minute_s = t.elapsed().as_secs_f64() / 3.0;
    let factor = minute_s / fast_s;
    println!(
        "Tagesschritt {:.1} ms, Minutenrechnung {:.0} ms je Tag: {factor:.0}× schneller",
        fast_s * 1e3,
        minute_s * 1e3
    );
    assert!(factor >= 10.0, "nur {factor:.1}× schneller");
}
