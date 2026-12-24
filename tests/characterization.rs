//! Charakterisierung der portierten Simulation (Baustein B0):
//! gleicher Seed ergibt gleiche Statistik, Spielstände v3 der Node-Fassung laden.

use chrono::{TimeZone, Utc};
use citysimulation::config::{Config, DAY};
use citysimulation::sim::catalog;
use citysimulation::sim::model::{BuildingKind, Ort};
use citysimulation::sim::state::SavedState;
use citysimulation::sim::{FixedClock, Simulation};
use flate2::read::GzDecoder;
use std::io::Read;
use std::path::PathBuf;

fn cfg(seed: u32) -> Config {
    Config {
        seed: Some(seed),
        stadt_name: "Teststadt".into(),
        ..Config::default()
    }
}

fn new_sim(c: Config) -> Simulation {
    let clock = FixedClock(Utc.with_ymd_and_hms(2026, 12, 10, 12, 0, 0).unwrap());
    Simulation::new(c, Box::new(clock), Box::new(|_| {}))
}

/// Läuft wie der Server in Schritten von höchstens 30 s Simulationszeit.
fn run_days(s: &mut Simulation, days: f64) {
    let steps = (days * DAY / 30_000.0) as usize;
    for _ in 0..steps {
        s.step(30_000.0);
        s.outbox.clear();
    }
}

fn fixture(name: &str) -> SavedState {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    let mut json = String::new();
    GzDecoder::new(std::fs::File::open(path).unwrap())
        .read_to_string(&mut json)
        .unwrap();
    serde_json::from_str(&json).expect("Spielstand v3 lesbar")
}

/// Wohnungen, Arbeitsplätze und Anwesenheit passen zueinander.
fn assert_consistent(s: &Simulation) {
    for r in s.residents.values() {
        if let Some(h) = r.home {
            assert!(
                s.buildings[&h].bewohner.contains(&r.id),
                "Einwohner {} fehlt in Haus {h}",
                r.id
            );
        }
        if let Some(j) = r.job {
            assert!(
                s.buildings[&j].arbeiter.contains(&r.id),
                "Einwohner {} fehlt in Betrieb {j}",
                r.id
            );
        }
        if r.at_work {
            assert_eq!(r.ort, Ort::Work);
        }
    }
    for b in s.buildings.values() {
        for id in &b.bewohner {
            assert_eq!(s.residents[id].home, Some(b.id));
        }
        for id in &b.arbeiter {
            assert_eq!(s.residents[id].job, Some(b.id));
        }
        let present = s
            .residents
            .values()
            .filter(|r| r.at_work && r.job == Some(b.id))
            .count() as u32;
        assert_eq!(b.anwesend, present, "Anwesenheit in Gebäude {}", b.id);
        assert_eq!(s.world.plots[b.plot].building_id, Some(b.id));
        if b.kind == BuildingKind::Wohnen {
            assert!(b.bewohner.len() <= [0, 4, 10, 20][b.level as usize]);
        }
    }
}

#[test]
fn same_seed_gives_same_statistics_after_10_days() {
    let mut a = new_sim(cfg(42));
    let mut b = new_sim(cfg(42));
    a.init(None);
    b.init(None);
    run_days(&mut a, 10.0);
    run_days(&mut b, 10.0);
    let sa = serde_json::to_string(&a.compute_stats()).unwrap();
    let sb = serde_json::to_string(&b.compute_stats()).unwrap();
    assert_eq!(sa, sb);
    assert_eq!(
        serde_json::to_string(&a.serialize()).unwrap(),
        serde_json::to_string(&b.serialize()).unwrap()
    );
    assert_eq!(a.history.tage.len(), 10);
    assert!(
        a.residents.len() > 150,
        "nach 10 Tagen etwa 240 Zuzüge: {}",
        a.residents.len()
    );
    assert_consistent(&a);
}

#[test]
fn different_seed_gives_different_city() {
    let mut a = new_sim(cfg(1));
    let mut b = new_sim(cfg(2));
    a.init(None);
    b.init(None);
    run_days(&mut a, 1.0);
    run_days(&mut b, 1.0);
    assert_ne!(
        serde_json::to_string(&a.serialize()).unwrap(),
        serde_json::to_string(&b.serialize()).unwrap()
    );
}

#[test]
fn node_save_v3_loads_unchanged() {
    let saved = fixture("stadt_v3_seed42.json.gz");
    assert_eq!(saved.version, 3);
    let mut s = new_sim(cfg(1));
    s.init(Some(saved));
    // Werte aus der Node-Fassung beim Erzeugen der Vorlage
    assert_eq!(s.seed, 42);
    assert_eq!(s.residents.len(), 79);
    assert_eq!(s.buildings.len(), 28);
    assert_eq!(s.day_index() + 1, 4);
    assert_eq!((s.next_rid, s.next_bid), (80, 29));
    assert_eq!(s.transit.lines.len(), 2);
    assert_eq!(s.transit.stations.len(), 6);
    assert_eq!(s.history.tage.len(), 3);
    assert_eq!(s.history.stunden.len(), 72);
    let st = s.compute_stats();
    assert_eq!(st.bebauung.wohngebaeude, [21, 0, 0]);
    assert_eq!(st.bebauung.industrie, 7);
    assert_consistent(&s);
}

#[test]
fn node_save_with_tram_line_loads_and_keeps_running() {
    let saved = fixture("stadt_v3_tram.json.gz");
    let blocked = saved.blocked.len();
    let mut s = new_sim(cfg(1));
    s.init(Some(saved));
    assert_eq!(s.residents.len(), 307);
    assert_eq!(s.buildings.len(), 92);
    assert_eq!(s.transit.lines.len(), 3);
    assert_eq!(s.transit.stations.len(), 10);
    assert_eq!(s.transit.tram_count(), 1);
    assert_eq!(s.world.plots.iter().filter(|p| p.blocked).count(), blocked);
    assert!(
        s.transit.lines[2]
            .tiles
            .as_ref()
            .map(|t| t.len())
            .unwrap_or(0)
            > 6
    );
    run_days(&mut s, 2.0);
    assert_consistent(&s);
    assert_eq!(s.day_index() + 1, 6);
    // Versorgung startet auch für alte Spielstände
    assert!(s.supply.gestartet);
    assert_eq!(s.count_key("stadtwerke"), 1);
    assert!(s.count_key("bauernhof") >= 1);
    assert!(s.farmers() >= s.farmers_needed() * 9 / 10);
    let d = s.supply.gestern.as_ref().expect("Tagesbilanz");
    assert!(d.nahrung.verbraucht > 0.0 && d.strom.erzeugt > 0.0);
}

#[test]
fn node_save_buildings_get_catalog_keys_with_same_models() {
    let saved = fixture("stadt_v3_tram.json.gz");
    let models: Vec<(u32, String)> = saved
        .buildings
        .iter()
        .map(|b| (b.id, b.model.clone().expect("Node-Stand hat Modellpfade")))
        .collect();
    let mut s = new_sim(cfg(1));
    s.init(Some(saved));
    for (id, model) in models {
        let b = &s.buildings[&id];
        assert!(catalog::get(&b.key).is_some(), "Schlüssel {}", b.key);
        // Schlüssel mit eigenem Modell (Fabriken) zeigen dieses; die Kenney-Variante bleibt erhalten
        let expected = if catalog::EIGENE_MODELLE.contains(&b.key.as_str()) {
            assert_eq!(
                catalog::variant_of_model(&b.key, &model),
                Some(b.variante),
                "Gebäude {id}"
            );
            format!("eigen/{}", b.key)
        } else {
            model
        };
        assert_eq!(
            catalog::legacy_model(&b.key, b.variante),
            Some(expected),
            "Gebäude {id}"
        );
    }
    let json = serde_json::to_string(&s.serialize()).unwrap();
    assert!(
        !json.contains("\"model\""),
        "Spielstand speichert nur Schlüssel"
    );
    assert!(json.contains("\"key\":\"wohnen_1\""));
}

#[test]
fn saved_state_roundtrips_through_json() {
    let mut a = new_sim(cfg(5));
    a.init(None);
    run_days(&mut a, 3.0);
    let json = serde_json::to_string(&a.serialize()).unwrap();
    let mut b = new_sim(cfg(5));
    b.init(Some(serde_json::from_str(&json).unwrap()));
    assert_eq!(b.residents.len(), a.residents.len());
    assert_eq!(b.buildings.len(), a.buildings.len());
    assert_eq!(b.history, a.history);
    run_days(&mut b, 1.0);
    assert_consistent(&b);
}
