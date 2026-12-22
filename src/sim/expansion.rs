//! Stadterweiterung (Baustein B17b): Ist die Karte voll und die Höchstzahl der
//! Einwohner noch nicht erreicht, wächst sie um einen Ring von einem Block je Seite
//! (Kantenlänge + 2 Blöcke: 10 → 12 → 14 …).
//!
//! - „Voll“ heißt: In den Wohn- oder in den Industrievierteln sind weniger als
//!   `KARTE_VOLL_FREI` der Grundstücke frei. Geprüft wird beim Tagesabschluss,
//!   gewachsen am Ende des Takts (höchstens ein Ring am Tag).
//! - Alles Bestehende bleibt an seinem Platz: Weltkoordinaten (Mitte = 0, 0) ändern sich
//!   nicht, nur die Kachel- und Grundstücksnummern verschieben sich um einen Block.
//! - Die neuen Blöcke am Rand gehören zu den sechs Vierteln, deren Tortenstücke nach
//!   außen weiterlaufen (Wohnen und Industrie wechseln sich rundherum ab).
//! - Die Ringbahn rückt an den neuen Rand; ihre Bahnhöfe behalten Namen und Nummern.
//! - Umgesetzt über Speichern → Verschieben → Laden; wer unterwegs ist, ist danach
//!   zu Hause oder bei der Arbeit (wie nach einem Neustart). Browser laden die Karte neu.

use super::model::{Event, Kat};
use super::state::SavedState;
use super::transit::{LineKind, Transit};
use super::world::{World, BLOCK, IND_DISTRICTS, RES_DISTRICTS};
use super::Simulation;
use crate::util::rng::Rng;

/// Größte Kantenlänge der Karte in Blöcken (bei 20 Plätzen je Hochhaus reicht das für
/// gut 50.000 Einwohner).
pub const KARTE_MAX_BLOECKE: usize = 50;
/// Unter diesem Anteil freier Grundstücke gilt eine Viertelart als voll.
pub const KARTE_VOLL_FREI: f64 = 0.05;

impl Simulation {
    /// Anteil freier Grundstücke in den Vierteln `districts` (0 ohne Grundstücke).
    pub(crate) fn free_plot_share(&self, districts: &[usize]) -> f64 {
        let (mut all, mut free) = (0usize, 0usize);
        for d in districts {
            for p in &self.world.district_plots[*d] {
                all += 1;
                if self.world.plots[*p].is_free() {
                    free += 1;
                }
            }
        }
        if all == 0 {
            0.0
        } else {
            free as f64 / all as f64
        }
    }

    /// Wohn- oder Industrieviertel haben kaum noch freie Grundstücke.
    pub(crate) fn map_full(&self) -> bool {
        self.free_plot_share(&RES_DISTRICTS) < KARTE_VOLL_FREI
            || self.free_plot_share(&IND_DISTRICTS) < KARTE_VOLL_FREI
    }

    /// Karte voll, Höchstzahl nicht erreicht und noch Platz bis zur größten Karte.
    pub(crate) fn map_should_grow(&self) -> bool {
        self.blocks + 2 <= KARTE_MAX_BLOECKE
            && (self.residents.len() as f64) < self.perf.limit_einwohner
            && self.map_full()
    }

    /// Wächst um einen Ring; meldet die neue Größe an Browser, API und Ereignislog.
    pub(crate) fn grow_map(&mut self) -> Result<(), String> {
        let saved = grown(self.serialize(), &self.world)?;
        // STADT_BLOECKE bleibt die Vorbelegung für eine neue Stadt (keine Meldung beim Laden)
        let configured = std::mem::replace(&mut self.cfg.stadt_bloecke, saved.blocks);
        let restored = self.restore(saved);
        self.cfg.stadt_bloecke = configured;
        restored?;
        (self.log)(&format!(
            "[sim] Karte erweitert: {} × {} Blöcke ({} Kacheln je Seite)",
            self.blocks, self.blocks, self.world.size
        ));
        self.push_news(
            Kat::Stadt,
            format!(
                "Die Stadt wächst: Am Rand entstehen neue Grundstücke, die Karte hat jetzt {} × {} Blöcke.",
                self.blocks, self.blocks
            ),
        );
        self.emit(Event::Karte {
            groesse: self.world.size,
            bloecke: self.blocks,
        });
        Ok(())
    }
}

/// Spielstand einer um einen Ring größeren Karte: Kacheln, Grundstücke, Straßen,
/// Schadstoffzellen und Haltestellen rücken einen Block nach innen-rechts-unten
/// (Weltkoordinaten bleiben gleich), die Ringbahn an den neuen Rand.
pub(crate) fn grown(mut s: SavedState, old: &World) -> Result<SavedState, String> {
    if s.blocks != old.blocks {
        return Err(format!(
            "Spielstand ({} Blöcke) passt nicht zur Karte ({} Blöcke)",
            s.blocks, old.blocks
        ));
    }
    let blocks = s.blocks + 2;
    let new = World::new(blocks, &mut Rng::new(s.seed));
    let shift = |k: usize| (k / old.size + BLOCK) * new.size + k % old.size + BLOCK;
    let plot = |id: usize| -> Result<usize, String> {
        let p = old.plots.get(id).ok_or(format!("Grundstück {id} fehlt"))?;
        usize::try_from(new.plot_of[shift(p.tiles[0])])
            .map_err(|_| format!("Grundstück {id} liegt nach dem Wachsen auf keinem Grundstück"))
    };

    let mut roads = vec![b'0'; new.tile_count()];
    for (k, c) in s.roads.bytes().enumerate().take(old.tile_count()) {
        if c == b'1' {
            roads[shift(k)] = b'1';
        }
    }
    s.roads = String::from_utf8(roads).map_err(|e| e.to_string())?;
    s.blocked = s
        .blocked
        .iter()
        .map(|id| plot(*id))
        .collect::<Result<_, _>>()?;
    for b in &mut s.buildings {
        b.plot = plot(b.plot)?;
        b.extra = b
            .extra
            .iter()
            .map(|id| plot(*id))
            .collect::<Result<_, _>>()?;
    }

    // Schadstoffzellen sind 5 × 5 Kacheln groß: genau eine Zelle Versatz
    let (oc, nc) = (old.size.div_ceil(5), new.size.div_ceil(5));
    if s.pollution.len() == oc * oc {
        let mut p = vec![0.0; nc * nc];
        for cj in 0..oc {
            for ci in 0..oc {
                p[(cj + 1) * nc + ci + 1] = s.pollution[cj * oc + ci];
            }
        }
        s.pollution = p;
    }

    // Ringbahn neu am Rand der großen Karte; Straßenbahnen behalten ihre Gleise
    let mut ring_world = new.clone();
    let mut ring = Transit::new();
    ring.build_ring(&mut ring_world, 0.0);
    let mut ring_stations = ring.stations.iter().filter(|st| st.kind == LineKind::Ring);
    for st in &mut s.transit.stations {
        if st.kind == LineKind::Ring {
            if let Some(n) = ring_stations.next() {
                (st.x, st.z, st.px, st.pz, st.rot, st.tile) = (n.x, n.z, n.px, n.pz, n.rot, n.tile);
            }
        } else if st.tile >= 0 {
            st.tile = shift(st.tile as usize) as i64;
        }
    }
    let mut ring_lines = ring.lines.iter().filter(|l| l.kind == LineKind::Ring);
    for l in &mut s.transit.lines {
        if l.kind == LineKind::Ring {
            if let Some(n) = ring_lines.next() {
                l.pts = n.pts.clone();
                l.tracks = n.tracks.clone();
            }
        }
        if let Some(tiles) = l.tiles.as_mut() {
            for k in tiles.iter_mut() {
                *k = shift(*k);
            }
        }
    }
    s.blocks = blocks;
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::model::BuildingKind;
    use crate::sim::testutil::sim;

    /// Belegt alle freien Grundstücke der Viertel bis auf `keep` mit Wohnhäusern.
    fn fill(s: &mut Simulation, districts: &[usize], keep: usize) {
        let free: Vec<usize> = districts
            .iter()
            .flat_map(|d| s.world.district_plots[*d].clone())
            .filter(|p| s.world.plots[*p].is_free())
            .collect();
        for p in free.iter().skip(keep) {
            s.world.plots[*p].blocked = true;
        }
    }

    mod free_plot_share {
        use super::*;

        #[test]
        fn new_city_has_most_plots_free() {
            let s = sim(3);
            assert!(s.free_plot_share(&RES_DISTRICTS) > 0.8);
        }

        #[test]
        fn blocked_plots_are_not_free() {
            let mut s = sim(3);
            fill(&mut s, &RES_DISTRICTS, 0);
            assert_eq!(s.free_plot_share(&RES_DISTRICTS), 0.0);
            assert!(s.free_plot_share(&IND_DISTRICTS) > 0.5);
        }
    }

    mod map_full {
        use super::*;

        #[test]
        fn full_residential_districts_fill_the_map() {
            let mut s = sim(3);
            assert!(!s.map_full());
            fill(&mut s, &RES_DISTRICTS, 2);
            assert!(s.map_full());
        }

        #[test]
        fn full_industrial_districts_fill_the_map() {
            let mut s = sim(3);
            fill(&mut s, &IND_DISTRICTS, 0);
            assert!(s.map_full());
        }
    }

    mod map_should_grow {
        use super::*;

        #[test]
        fn full_map_below_the_limit_grows() {
            let mut s = sim(3);
            fill(&mut s, &RES_DISTRICTS, 0);
            assert!(s.map_should_grow());
        }

        #[test]
        fn at_the_limit_or_at_the_largest_map_nothing_grows() {
            let mut s = sim(3);
            fill(&mut s, &RES_DISTRICTS, 0);
            s.perf.limit_einwohner = s.residents.len() as f64;
            assert!(!s.map_should_grow());
            s.perf.limit_einwohner = 1e6;
            s.blocks = KARTE_MAX_BLOECKE - 1;
            assert!(!s.map_should_grow());
        }
    }

    mod step {
        use super::*;

        #[test]
        fn a_full_map_grows_once_after_the_day_closes() {
            let mut s = sim(4);
            fill(&mut s, &RES_DISTRICTS, 0);
            for _ in 0..(24 * 60 - 1) {
                s.step(60_000.0);
            }
            assert_eq!(s.blocks, 10);
            s.step(60_000.0);
            assert_eq!(s.blocks, 12);
            assert!(s.news.iter().any(|n| n.text.contains("12 × 12 Blöcke")));
            for _ in 0..(24 * 60) {
                s.step(60_000.0);
            }
            assert_eq!(s.blocks, 12, "die neuen Grundstücke reichen erst einmal");
        }

        #[test]
        fn a_city_with_free_plots_keeps_its_size() {
            let mut s = sim(4);
            for _ in 0..(24 * 60 * 2) {
                s.step(60_000.0);
            }
            assert_eq!(s.blocks, 10);
            assert!(!s.outbox.iter().any(|e| matches!(e, Event::Karte { .. })));
        }
    }

    mod grow_map {
        use super::*;

        #[test]
        fn buildings_people_and_tracks_stay_in_place() {
            let mut s = sim(5);
            for _ in 0..(24 * 30) {
                s.step(30_000.0);
            }
            let size = s.world.size;
            let before: Vec<(u32, f64, f64, usize, u8)> = s
                .buildings
                .values()
                .map(|b| {
                    let p = &s.world.plots[b.plot];
                    (b.id, p.x, p.z, b.d, b.level)
                })
                .collect();
            let people = s.residents.len();
            let road_tiles = s.world.road_active.iter().filter(|v| **v != 0).count();
            let ring_names: Vec<String> = s
                .transit
                .stations
                .iter()
                .map(|st| st.name.clone())
                .collect();
            s.grow_map().unwrap();
            assert_eq!(s.blocks, 12);
            assert_eq!(s.world.size, size + 2 * BLOCK);
            assert_eq!(s.residents.len(), people);
            for (id, x, z, d, level) in before {
                let b = &s.buildings[&id];
                let p = &s.world.plots[b.plot];
                assert_eq!((p.x, p.z, b.d, b.level), (x, z, d, level));
                assert_eq!(p.building_id, Some(id));
            }
            let now = s.world.road_active.iter().filter(|v| **v != 0).count();
            assert!(now >= road_tiles);
            let names: Vec<String> = s
                .transit
                .stations
                .iter()
                .map(|st| st.name.clone())
                .collect();
            assert_eq!(names, ring_names);
            assert!(matches!(
                s.outbox.last(),
                Some(Event::Karte { bloecke: 12, .. })
            ));
        }

        #[test]
        fn the_ring_railway_moves_to_the_new_edge_and_new_plots_are_free() {
            let mut s = sim(5);
            let old_inner = s.world.inner as f64 / 2.0;
            s.grow_map().unwrap();
            let edge = s.world.inner as f64 / 2.0;
            for st in s
                .transit
                .stations
                .iter()
                .filter(|st| st.kind == LineKind::Ring)
            {
                let r = st.x.abs().max(st.z.abs());
                assert!(
                    r > old_inner + 2.0 && r < edge + MARGIN_TILES,
                    "Bahnhof bei {r}"
                );
                assert!(st.tile >= 0);
                assert_eq!(s.world.station[st.tile as usize], st.id as i32);
            }
            // Gleise liegen außerhalb der Stadtfläche, nicht auf Grundstücken
            assert!(s
                .world
                .plots
                .iter()
                .all(|p| p.tiles.iter().all(|t| s.world.rail[*t] == 0) && !p.blocked));
            let outer = s
                .world
                .plots
                .iter()
                .filter(|p| p.bi == 0 || p.bj == 0 || p.bi == 11 || p.bj == 11)
                .collect::<Vec<_>>();
            assert_eq!(outer.len(), 44 * 4);
            assert!(outer.iter().all(|p| p.is_free()));
            assert!(s
                .buildings
                .values()
                .all(|b| b.kind != BuildingKind::Wohnen || s.world.plots[b.plot].bi > 0));
        }

        #[test]
        fn tram_lines_and_blocked_plots_keep_their_place() {
            let mut s = sim(8);
            let w = &s.world;
            let a = w.plots.iter().find(|p| p.district == 0).unwrap().tiles[0];
            let b = w.plots.iter().find(|p| p.district == 3).unwrap().tiles[0];
            let tiles = Transit::plan_tram_path(w, a, b, |_| 0.3).expect("Strecke");
            for k in &tiles {
                if let Ok(pid) = usize::try_from(s.world.plot_of[*k]) {
                    s.world.plots[pid].blocked = true;
                }
            }
            let idx = s
                .transit
                .build_tram(&mut s.world, &tiles, "Lindenhof", "Chemiepark", 0.0);
            let coords = |s: &Simulation, ks: &[usize]| -> Vec<(f64, f64)> {
                ks.iter()
                    .map(|k| (s.world.tile_x(*k), s.world.tile_z(*k)))
                    .collect()
            };
            let path = coords(&s, &tiles);
            let blocked: Vec<(f64, f64)> = s
                .world
                .plots
                .iter()
                .filter(|p| p.blocked)
                .map(|p| (p.x, p.z))
                .collect();
            let line_id = s.transit.lines[idx].id;
            s.grow_map().unwrap();
            let line = s.transit.line(line_id).unwrap();
            assert_eq!(coords(&s, line.tiles.as_ref().unwrap()), path);
            for sid in &line.stations {
                let st = &s.transit.stations[*sid];
                assert_eq!(s.world.station[st.tile as usize], st.id as i32);
                assert_eq!(s.world.tile_at(st.x, st.z), Some(st.tile as usize));
            }
            let now: Vec<(f64, f64)> = s
                .world
                .plots
                .iter()
                .filter(|p| p.blocked)
                .map(|p| (p.x, p.z))
                .collect();
            assert_eq!(now, blocked);
        }

        #[test]
        fn grown_city_saves_and_loads() {
            let mut s = sim(6);
            s.grow_map().unwrap();
            s.grow_map().unwrap();
            let saved = s.serialize();
            assert_eq!(saved.blocks, 14);
            let json = serde_json::to_string(&saved).unwrap();
            let mut t = crate::sim::testutil::quiet_sim(crate::sim::testutil::cfg(6));
            t.init(Some(serde_json::from_str(&json).unwrap()));
            assert_eq!(t.blocks, 14);
            assert_eq!(t.buildings.len(), s.buildings.len());
            assert_eq!(t.world.road_active, s.world.road_active);
        }
    }

    mod grown {
        use super::*;

        #[test]
        fn pollution_moves_one_cell_inwards() {
            let mut s = sim(7);
            let oc = s.cells;
            s.pollution = vec![0.0; oc * oc];
            s.pollution[2 * oc + 3] = 42.0;
            let saved = grown(s.serialize(), &s.world).unwrap();
            let nc = oc + 2;
            assert_eq!(saved.pollution.len(), nc * nc);
            assert_eq!(saved.pollution[3 * nc + 4], 42.0);
            assert_eq!(saved.pollution.iter().filter(|v| **v != 0.0).count(), 1);
        }

        #[test]
        fn a_state_of_another_map_is_refused() {
            let s = sim(7);
            let mut saved = s.serialize();
            saved.blocks = 8;
            assert!(grown(saved, &s.world).is_err());
        }
    }

    /// Breite des Randes für die Ringbahn in Kacheln
    const MARGIN_TILES: f64 = crate::sim::world::MARGIN as f64;
}
