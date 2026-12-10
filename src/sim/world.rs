//! Karte: Kachelraster mit Straßenblöcken, Grundstücken, Vierteln, Park und Bahnflächen.
//!
//! Aufbau: Jeder Block besteht aus 4x4 Kacheln (= 4 Grundstücke à 2x2) und ist von
//! einer Straße (1 Kachel) umgeben. Um die Stadt liegt ein Rand für die Ringbahn.
//! Weltkoordinaten: 1 Kachel = 1 Einheit, Mittelpunkt der Karte = (0, 0).

use crate::util::rng::Rng;
use crate::util::Num;
use serde::Serialize;
use std::f64::consts::PI;

pub const LAND: u8 = 0;
pub const ROAD: u8 = 1;
pub const PLOT: u8 = 2;
pub const PARK: u8 = 3;

pub const BLOCK: usize = 5; // Raster: 4 Kacheln Block + 1 Kachel Straße
pub const MARGIN: usize = 4; // Rand für die Ringbahn

#[derive(Debug, Clone, Copy, Serialize)]
pub struct District {
    pub id: usize,
    pub typ: &'static str,
    pub name: &'static str,
}

pub const DISTRICTS: [District; 6] = [
    District {
        id: 0,
        typ: "wohnen",
        name: "Lindenhof",
    },
    District {
        id: 1,
        typ: "industrie",
        name: "Eisenwerk",
    },
    District {
        id: 2,
        typ: "wohnen",
        name: "Sonnenfeld",
    },
    District {
        id: 3,
        typ: "industrie",
        name: "Chemiepark",
    },
    District {
        id: 4,
        typ: "wohnen",
        name: "Rosengarten",
    },
    District {
        id: 5,
        typ: "industrie",
        name: "Logistikpark",
    },
];

pub const RES_DISTRICTS: [usize; 3] = [0, 2, 4];
pub const IND_DISTRICTS: [usize; 3] = [1, 3, 5];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Facing {
    N,
    S,
}

#[derive(Debug, Clone)]
pub struct Plot {
    pub id: usize,
    pub district: usize,
    pub bi: usize,
    pub bj: usize,
    pub px: usize,
    pub py: usize,
    pub tiles: [usize; 4],
    pub x: f64,
    pub z: f64,
    pub facing: Facing,
    pub rot: f64,
    pub front: usize,
    pub door: (f64, f64),
    pub dist: f64,
    pub building_id: Option<u32>,
    /// durch Gleise belegt
    pub blocked: bool,
    pub order: f64,
}

impl Plot {
    pub fn is_free(&self) -> bool {
        self.building_id.is_none() && !self.blocked
    }
}

#[derive(Debug, Clone)]
pub struct World {
    pub blocks: usize,
    pub inner: usize,
    pub size: usize,
    pub half: f64,
    pub typ: Vec<u8>,
    pub road_active: Vec<u8>,
    /// Anzahl Gleise auf der Kachel
    pub rail: Vec<u8>,
    pub station: Vec<i32>,
    pub plot_of: Vec<i32>,
    /// [bj][bi] -> Viertel-ID oder -1 (Park)
    pub block_zone: Vec<Vec<i32>>,
    pub plots: Vec<Plot>,
    /// erhöht sich bei jeder Änderung (Wege-Cache)
    pub version: u64,
    pub road_version: u64,
    pub district_plots: Vec<Vec<usize>>,
    pub park_tiles: Vec<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ClientWorld {
    pub size: usize,
    pub blocks: usize,
    pub margin: usize,
    pub block: usize,
    pub zones: String,
    pub roads: String,
    pub plots: Vec<(Num, Num, usize, u8)>,
}

impl World {
    pub fn new(blocks: usize, rng: &mut Rng) -> Self {
        let inner = blocks * BLOCK + 1;
        let size = inner + 2 * MARGIN;
        let n = size * size;
        let half = size as f64 / 2.0;
        let center = (inner as f64 - 1.0) / 2.0;
        let mut typ = vec![LAND; n];
        for j in 0..size {
            for i in 0..size {
                let k = j * size + i;
                let inside = i >= MARGIN && j >= MARGIN && i - MARGIN < inner && j - MARGIN < inner;
                typ[k] = if !inside {
                    LAND
                } else if (i - MARGIN).is_multiple_of(BLOCK) || (j - MARGIN).is_multiple_of(BLOCK) {
                    ROAD
                } else {
                    PLOT
                };
            }
        }

        // Viertel als Tortenstücke um den Park im Zentrum.
        let mut block_zone = Vec::with_capacity(blocks);
        for bj in 0..blocks {
            let mut row = Vec::with_capacity(blocks);
            for bi in 0..blocks {
                let cx = (bi * BLOCK) as f64 + 2.5 - center;
                let cz = (bj * BLOCK) as f64 + 2.5 - center;
                if cx.hypot(cz) < 4.2 {
                    row.push(-1);
                    continue;
                }
                let mut ang = cz.atan2(cx);
                if ang < 0.0 {
                    ang += PI * 2.0;
                }
                row.push(((ang / (PI / 3.0)).floor() as i32) % 6);
            }
            block_zone.push(row);
        }

        // Grundstücke anlegen
        let mut plots: Vec<Plot> = Vec::new();
        let mut plot_of = vec![-1i32; n];
        for (bj, zone_row) in block_zone.iter().enumerate() {
            for (bi, &zone) in zone_row.iter().enumerate() {
                for py in 0..2 {
                    for px in 0..2 {
                        let ti = MARGIN + bi * BLOCK + 1 + px * 2;
                        let tj = MARGIN + bj * BLOCK + 1 + py * 2;
                        let tiles = [
                            tj * size + ti,
                            tj * size + ti + 1,
                            (tj + 1) * size + ti,
                            (tj + 1) * size + ti + 1,
                        ];
                        if zone < 0 {
                            for t in tiles {
                                typ[t] = PARK;
                            }
                            continue;
                        }
                        // Front zur Nord- oder Südstraße (Häuserreihen mit Gärten innen)
                        let facing = if py == 0 { Facing::N } else { Facing::S };
                        let front_j = if py == 0 { tj - 1 } else { tj + 2 };
                        let front_tiles = [front_j * size + ti, front_j * size + ti + 1];
                        let x = (ti + 1) as f64 - half;
                        let z = (tj + 1) as f64 - half;
                        let id = plots.len();
                        for t in tiles {
                            plot_of[t] = id as i32;
                        }
                        plots.push(Plot {
                            id,
                            district: zone as usize,
                            bi,
                            bj,
                            px,
                            py,
                            tiles,
                            x,
                            z,
                            facing,
                            rot: if facing == Facing::S { 0.0 } else { PI },
                            front: front_tiles[if px == 0 { 1 } else { 0 }],
                            door: (x, z + if facing == Facing::S { 1.0 } else { -1.0 }),
                            dist: x.hypot(z),
                            building_id: None,
                            blocked: false,
                            order: 0.0,
                        });
                    }
                }
            }
        }

        // Bebauungsreihenfolge je Viertel: von innen nach außen mit etwas Zufall.
        let mut district_plots: Vec<Vec<usize>> = vec![Vec::new(); DISTRICTS.len()];
        for p in plots.iter_mut() {
            p.order = p.dist + rng.range(0.0, 3.5);
            district_plots[p.district].push(p.id);
        }
        for list in district_plots.iter_mut() {
            list.sort_by(|a, b| plots[*a].order.total_cmp(&plots[*b].order));
        }
        let park_tiles = (0..n).filter(|k| typ[*k] == PARK).collect();

        Self {
            blocks,
            inner,
            size,
            half,
            typ,
            road_active: vec![0; n],
            rail: vec![0; n],
            station: vec![-1; n],
            plot_of,
            block_zone,
            plots,
            version: 1,
            road_version: 1,
            district_plots,
            park_tiles,
        }
    }

    pub fn tile_count(&self) -> usize {
        self.size * self.size
    }

    pub fn tile_x(&self, k: usize) -> f64 {
        (k % self.size) as f64 - self.half + 0.5
    }

    pub fn tile_z(&self, k: usize) -> f64 {
        (k / self.size) as f64 - self.half + 0.5
    }

    pub fn tile_at(&self, x: f64, z: f64) -> Option<usize> {
        let i = (x + self.half).floor();
        let j = (z + self.half).floor();
        let s = self.size as f64;
        if i < 0.0 || j < 0.0 || i >= s || j >= s {
            return None;
        }
        Some(j as usize * self.size + i as usize)
    }

    pub fn plot_at(&self, k: usize) -> Option<&Plot> {
        let id = self.plot_of[k];
        if id < 0 {
            None
        } else {
            self.plots.get(id as usize)
        }
    }

    pub fn is_intersection(&self, k: usize) -> bool {
        let (i, j) = (k % self.size, k / self.size);
        self.typ[k] == ROAD
            && i >= MARGIN
            && j >= MARGIN
            && (i - MARGIN).is_multiple_of(BLOCK)
            && (j - MARGIN).is_multiple_of(BLOCK)
    }

    /// Straßenrichtung: `Some('x')` (verläuft in x-Richtung), `Some('z')` oder `None` (Kreuzung)
    pub fn road_axis(&self, k: usize) -> Option<char> {
        let (i, j) = (k % self.size, k / self.size);
        let xr = j >= MARGIN && (j - MARGIN).is_multiple_of(BLOCK);
        let zr = i >= MARGIN && (i - MARGIN).is_multiple_of(BLOCK);
        if xr && zr {
            None
        } else if xr {
            Some('x')
        } else {
            Some('z')
        }
    }

    pub fn blocks_between(ax: f64, az: f64, bx: f64, bz: f64) -> f64 {
        ((ax - bx).abs() + (az - bz).abs()) / BLOCK as f64
    }

    /// Straßen werden nur dort gebaut, wo Blöcke genutzt werden; danach wird das Netz
    /// zusammenhängend gemacht. Gibt `true` zurück, wenn sich etwas geändert hat.
    pub fn update_roads(&mut self) -> bool {
        let s = self.size;
        let mut next = vec![0u8; self.typ.len()];
        for bj in 0..self.blocks {
            for bi in 0..self.blocks {
                if !self.active_block(bi, bj) {
                    continue;
                }
                let i0 = MARGIN + bi * BLOCK;
                let j0 = MARGIN + bj * BLOCK;
                for d in 0..=BLOCK {
                    next[j0 * s + i0 + d] = 1;
                    next[(j0 + BLOCK) * s + i0 + d] = 1;
                    next[(j0 + d) * s + i0] = 1;
                    next[(j0 + d) * s + i0 + BLOCK] = 1;
                }
            }
        }
        // Einmal gebaute Straßen bleiben bestehen.
        for (k, v) in next.iter_mut().enumerate() {
            if self.road_active[k] != 0 {
                *v = 1;
            }
        }
        self.connect_roads(&mut next);
        if next != self.road_active {
            self.road_active = next;
            self.road_version += 1;
            self.version += 1;
            true
        } else {
            false
        }
    }

    fn active_block(&self, bi: usize, bj: usize) -> bool {
        if self.block_zone[bj][bi] < 0 {
            return true;
        }
        for py in 0..2 {
            for px in 0..2 {
                let ti = MARGIN + bi * BLOCK + 1 + px * 2;
                let tj = MARGIN + bj * BLOCK + 1 + py * 2;
                if let Some(p) = self.plot_at(tj * self.size + ti) {
                    if p.building_id.is_some() || p.blocked {
                        return true;
                    }
                }
            }
        }
        false
    }

    fn neighbours(&self, k: usize) -> impl Iterator<Item = usize> {
        let s = self.size;
        let n = s * s;
        let i = k % s;
        [
            if i > 0 { Some(k - 1) } else { None },
            if i + 1 < s { Some(k + 1) } else { None },
            if k >= s { Some(k - s) } else { None },
            if k + s < n { Some(k + s) } else { None },
        ]
        .into_iter()
        .flatten()
    }

    /// Verbindet alle Straßenstücke mit dem Netz um den Park (kürzester Weg über das Raster).
    fn connect_roads(&self, active: &mut [u8]) {
        let s = self.size;
        let c = MARGIN + (self.blocks / 2) * BLOCK;
        let mut start = c * s + c;
        if active[start] == 0 {
            match active.iter().position(|v| *v != 0) {
                Some(k) => start = k,
                None => return,
            }
        }
        let mut seen = vec![0u8; active.len()];
        let flood = |from: usize, seen: &mut Vec<u8>, active: &[u8]| {
            let mut stack = vec![from];
            seen[from] = 1;
            while let Some(k) = stack.pop() {
                for nb in self.neighbours(k) {
                    if active[nb] != 0 && seen[nb] == 0 {
                        seen[nb] = 1;
                        stack.push(nb);
                    }
                }
            }
        };
        flood(start, &mut seen, active);
        for _ in 0..200 {
            let Some(orphan) = (0..active.len()).find(|k| active[*k] != 0 && seen[*k] == 0) else {
                return;
            };
            // Breitensuche über alle möglichen Straßenkacheln bis zum Hauptnetz
            let mut prev = vec![-2i64; active.len()];
            let mut q = vec![orphan];
            prev[orphan] = -1;
            let mut hit: Option<usize> = None;
            let mut h = 0;
            while h < q.len() && hit.is_none() {
                let k = q[h];
                h += 1;
                for nb in self.neighbours(k) {
                    if prev[nb] != -2 || self.typ[nb] != ROAD {
                        continue;
                    }
                    prev[nb] = k as i64;
                    if seen[nb] != 0 {
                        hit = Some(nb);
                        break;
                    }
                    q.push(nb);
                }
            }
            if let Some(hit) = hit {
                let mut k = hit as i64;
                while k >= 0 {
                    active[k as usize] = 1;
                    k = prev[k as usize];
                }
            }
            // ohne Verbindung als eigenes Netz akzeptieren
            flood(orphan, &mut seen, active);
        }
    }

    /// Kompakte Darstellung für den Client
    pub fn client(&self) -> ClientWorld {
        ClientWorld {
            size: self.size,
            blocks: self.blocks,
            margin: MARGIN,
            block: BLOCK,
            zones: self
                .block_zone
                .iter()
                .flat_map(|r| {
                    r.iter().map(|z| {
                        if *z < 0 {
                            'p'
                        } else {
                            char::from(b'0' + *z as u8)
                        }
                    })
                })
                .collect(),
            roads: self.road_string(),
            plots: self
                .plots
                .iter()
                .map(|p| (Num(p.x), Num(p.z), p.district, u8::from(p.blocked)))
                .collect(),
        }
    }

    pub fn road_string(&self) -> String {
        self.road_active
            .iter()
            .map(|v| if *v != 0 { '1' } else { '0' })
            .collect()
    }

    pub fn set_roads_from_string(&mut self, roads: &str) {
        for (k, c) in roads.bytes().enumerate().take(self.road_active.len()) {
            self.road_active[k] = u8::from(c == b'1');
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world(blocks: usize) -> World {
        World::new(blocks, &mut Rng::new(42))
    }

    mod new {
        use super::*;

        #[test]
        fn ten_blocks_give_59_tiles_and_park_in_center() {
            let w = world(10);
            assert_eq!(w.size, 59);
            assert_eq!(w.inner, 51);
            assert!(!w.park_tiles.is_empty());
            // jedes Nicht-Park-Blockviertel hat 4 Grundstücke
            let park_blocks = w.block_zone.iter().flatten().filter(|z| **z < 0).count();
            assert_eq!(w.plots.len(), (100 - park_blocks) * 4);
            let k = w.tile_at(0.0, 0.0).unwrap();
            assert_ne!(w.typ[k], PLOT);
        }

        #[test]
        fn every_district_has_plots_sorted_by_order() {
            let w = world(6);
            for list in &w.district_plots {
                assert!(!list.is_empty());
                for pair in list.windows(2) {
                    assert!(w.plots[pair[0]].order <= w.plots[pair[1]].order);
                }
            }
        }
    }

    mod tile_at {
        use super::*;

        #[test]
        fn tile_center_maps_back_to_tile() {
            let w = world(10);
            for k in [0, 100, 1000, w.tile_count() - 1] {
                assert_eq!(w.tile_at(w.tile_x(k), w.tile_z(k)), Some(k));
            }
        }

        #[test]
        fn outside_map_is_none() {
            let w = world(10);
            assert_eq!(w.tile_at(-100.0, 0.0), None);
            assert_eq!(w.tile_at(0.0, 100.0), None);
        }
    }

    mod update_roads {
        use super::*;

        #[test]
        fn empty_city_builds_ring_around_park_only() {
            let mut w = world(10);
            assert!(w.update_roads());
            let roads = w.road_active.iter().filter(|v| **v != 0).count();
            assert!(roads > 0);
            assert!(!w.update_roads(), "zweiter Aufruf ändert nichts");
        }

        #[test]
        fn built_plot_far_away_gets_connected_road() {
            let mut w = world(10);
            w.update_roads();
            let before = w.road_active.iter().filter(|v| **v != 0).count();
            let far = w
                .plots
                .iter()
                .max_by(|a, b| a.dist.total_cmp(&b.dist))
                .unwrap()
                .id;
            w.plots[far].building_id = Some(1);
            assert!(w.update_roads());
            let after = w.road_active.iter().filter(|v| **v != 0).count();
            assert!(after > before + 20);
            // Netz zusammenhängend: alle aktiven Kacheln von der ersten erreichbar
            let start = w.road_active.iter().position(|v| *v != 0).unwrap();
            let mut seen = vec![false; w.road_active.len()];
            let mut stack = vec![start];
            seen[start] = true;
            while let Some(k) = stack.pop() {
                for nb in w.neighbours(k) {
                    if w.road_active[nb] != 0 && !seen[nb] {
                        seen[nb] = true;
                        stack.push(nb);
                    }
                }
            }
            assert_eq!(seen.iter().filter(|s| **s).count(), after);
        }
    }

    mod client {
        use super::*;

        #[test]
        fn client_world_has_zone_per_block_and_road_per_tile() {
            let w = world(8);
            let c = w.client();
            assert_eq!(c.zones.len(), 64);
            assert_eq!(c.roads.len(), w.tile_count());
            assert_eq!(c.plots.len(), w.plots.len());
        }

        #[test]
        fn roads_roundtrip_through_string() {
            let mut w = world(8);
            w.update_roads();
            let s = w.road_string();
            let mut w2 = world(8);
            w2.set_roads_from_string(&s);
            assert_eq!(w2.road_active, w.road_active);
        }
    }
}
