//! Wegsuche (A*) für Fußgänger und Autos sowie Hilfsfunktionen für Polylinien.

use crate::sim::world::{World, PARK, PLOT, ROAD};
use crate::util::heap::MinHeap;
use crate::util::r2;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

pub type Pt = [f64; 2];
pub type TilePath = Arc<Vec<usize>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mode {
    Walk,
    Car,
}

const CACHE_MAX: usize = 6000;

/// A*-Suche mit wiederverwendeten Puffern und einem kleinen LRU-Cache.
#[derive(Debug, Clone)]
pub struct PathFinder {
    g: Vec<f32>,
    came: Vec<i32>,
    stamp: Vec<u32>,
    closed: Vec<u32>,
    gen: u32,
    heap: MinHeap<usize>,
    cache: HashMap<(Mode, usize, usize), (Option<TilePath>, u64)>,
    order: VecDeque<((Mode, usize, usize), u64)>,
    tick: u64,
    cache_version: u64,
}

impl PathFinder {
    pub fn new(world: &World) -> Self {
        let n = world.tile_count();
        Self {
            g: vec![0.0; n],
            came: vec![-1; n],
            stamp: vec![0; n],
            closed: vec![0; n],
            gen: 1,
            heap: MinHeap::new(),
            cache: HashMap::new(),
            order: VecDeque::new(),
            tick: 0,
            cache_version: world.version,
        }
    }

    pub fn walk_cost(world: &World, k: usize) -> f32 {
        if world.station[k] >= 0 {
            return 1.0;
        }
        let t = world.typ[k];
        if t == ROAD {
            return if world.road_active[k] != 0 { 1.0 } else { 1.4 };
        }
        if world.rail[k] != 0 {
            return 0.0; // Gleise nur an Bahnübergängen/Haltestellen queren
        }
        if t == PARK {
            return 1.1;
        }
        if t == PLOT {
            return match world.plot_at(k) {
                Some(p) if p.building_id.is_some() => 0.0,
                _ => 1.5,
            };
        }
        1.6
    }

    pub fn car_cost(world: &World, k: usize) -> f32 {
        if world.road_active[k] != 0 {
            1.0
        } else {
            0.0
        }
    }

    pub fn cache_len(&self) -> usize {
        self.cache.len()
    }

    /// Liefert die Kachelfolge oder `None`.
    pub fn find(
        &mut self,
        world: &World,
        from: Option<usize>,
        to: Option<usize>,
        mode: Mode,
    ) -> Option<TilePath> {
        let (from, to) = (from?, to?);
        if self.cache_version != world.version {
            self.cache.clear();
            self.order.clear();
            self.cache_version = world.version;
        }
        self.tick += 1;
        let key = (mode, from, to);
        if let Some(entry) = self.cache.get_mut(&key) {
            entry.1 = self.tick;
            let hit = entry.0.clone();
            self.order.push_back((key, self.tick));
            self.compact();
            return hit;
        }
        let path = self.search(world, from, to, mode).map(Arc::new);
        self.cache.insert(key, (path.clone(), self.tick));
        self.order.push_back((key, self.tick));
        while self.cache.len() > CACHE_MAX {
            let Some((old, t)) = self.order.pop_front() else {
                break;
            };
            if self.cache.get(&old).map(|e| e.1) == Some(t) {
                self.cache.remove(&old);
            }
        }
        self.compact();
        path
    }

    fn compact(&mut self) {
        if self.order.len() > CACHE_MAX * 4 {
            let cache = &self.cache;
            self.order
                .retain(|(k, t)| cache.get(k).map(|e| e.1) == Some(*t));
        }
    }

    fn search(&mut self, w: &World, from: usize, to: usize, mode: Mode) -> Option<Vec<usize>> {
        if from == to {
            return Some(vec![from]);
        }
        let s = w.size;
        let n = s * s;
        self.gen = self.gen.wrapping_add(1).max(1);
        let gen = self.gen;
        self.heap.clear();
        let (tx, tz) = ((to % s) as i64, (to / s) as i64);
        let h = |k: usize| ((k % s) as i64 - tx).abs() as f32 + ((k / s) as i64 - tz).abs() as f32;
        self.stamp[from] = gen;
        self.g[from] = 0.0;
        self.came[from] = -1;
        self.heap.push(f64::from(h(from)), from);
        while let Some((_, k)) = self.heap.pop() {
            if self.closed[k] == gen {
                continue;
            }
            self.closed[k] = gen;
            if k == to {
                break;
            }
            let i = k % s;
            let nbs = [
                if i > 0 { Some(k - 1) } else { None },
                if i < s - 1 { Some(k + 1) } else { None },
                if k >= s { Some(k - s) } else { None },
                if k < s * (s - 1) && k + s < n {
                    Some(k + s)
                } else {
                    None
                },
            ];
            for nb in nbs.into_iter().flatten() {
                if self.closed[nb] == gen {
                    continue;
                }
                let cost = if nb == to {
                    1.0
                } else {
                    match mode {
                        Mode::Walk => Self::walk_cost(w, nb),
                        Mode::Car => Self::car_cost(w, nb),
                    }
                };
                if cost <= 0.0 {
                    continue;
                }
                let ng = self.g[k] + cost;
                if self.stamp[nb] != gen || ng < self.g[nb] {
                    self.stamp[nb] = gen;
                    self.g[nb] = ng;
                    self.came[nb] = k as i32;
                    self.heap.push(f64::from(ng + h(nb)), nb);
                }
            }
        }
        if self.closed[to] != gen {
            return None;
        }
        let mut path = Vec::new();
        let mut k = to as i32;
        while k != -1 {
            path.push(k as usize);
            k = self.came[k as usize];
        }
        path.reverse();
        Some(path)
    }
}

// --- Polylinien ---------------------------------------------------------------

pub fn tiles_to_points(world: &World, tiles: &[usize]) -> Vec<Pt> {
    tiles
        .iter()
        .map(|k| [world.tile_x(*k), world.tile_z(*k)])
        .collect()
}

/// Entfernt Punkte, die auf einer Geraden liegen.
pub fn simplify(pts: &[Pt]) -> Vec<Pt> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let mut out = vec![pts[0]];
    for i in 1..pts.len() - 1 {
        let a = out[out.len() - 1];
        let b = pts[i];
        let c = pts[i + 1];
        let cross = (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]);
        if cross.abs() > 1e-6 {
            out.push(b);
        }
    }
    out.push(pts[pts.len() - 1]);
    out
}

/// Versatz nach rechts (Rechtsverkehr / rechter Gehweg). rechts = (-dz, dx)
pub fn offset_right(pts: &[Pt], off: f64) -> Vec<Pt> {
    if pts.len() < 2 || off == 0.0 {
        return pts.to_vec();
    }
    let last = pts.len() - 1;
    let mut out = Vec::with_capacity(pts.len());
    for i in 0..pts.len() {
        let p = pts[i];
        let a = pts[i.saturating_sub(1)];
        let b = pts[(i + 1).min(last)];
        let (mut n1x, mut n1z, mut n2x, mut n2z) = (0.0, 0.0, 0.0, 0.0);
        if i > 0 {
            let (dx, dz) = (p[0] - a[0], p[1] - a[1]);
            let l = nz(dx.hypot(dz));
            n1x = -dz / l;
            n1z = dx / l;
        }
        if i < last {
            let (dx, dz) = (b[0] - p[0], b[1] - p[1]);
            let l = nz(dx.hypot(dz));
            n2x = -dz / l;
            n2z = dx / l;
        }
        if i == 0 {
            n1x = n2x;
            n1z = n2z;
        }
        if i == last {
            n2x = n1x;
            n2z = n1z;
        }
        let (mut mx, mut mz) = (n1x + n2x, n1z + n2z);
        let ml = mx.hypot(mz);
        if ml < 1e-6 {
            // Wende um 180°: einfach seitlich versetzen
            out.push([p[0] + n1x * off, p[1] + n1z * off]);
            continue;
        }
        mx /= ml;
        mz /= ml;
        let cos = mx * n1x + mz * n1z;
        let scale = off / cos.max(0.35);
        out.push([p[0] + mx * scale, p[1] + mz * scale]);
    }
    out
}

fn nz(l: f64) -> f64 {
    if l == 0.0 {
        1.0
    } else {
        l
    }
}

/// Rundet Ecken mit quadratischen Bézierkurven ab.
pub fn round_corners(pts: &[Pt], radius: f64, steps: usize) -> Vec<Pt> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let mut out = vec![pts[0]];
    for i in 1..pts.len() - 1 {
        let (a, p, b) = (pts[i - 1], pts[i], pts[i + 1]);
        let l1 = (p[0] - a[0]).hypot(p[1] - a[1]);
        let l2 = (b[0] - p[0]).hypot(b[1] - p[1]);
        let r = radius.min(l1 / 2.0).min(l2 / 2.0);
        if r < 0.02 {
            out.push(p);
            continue;
        }
        let s = [
            p[0] + (a[0] - p[0]) * (r / l1),
            p[1] + (a[1] - p[1]) * (r / l1),
        ];
        let e = [
            p[0] + (b[0] - p[0]) * (r / l2),
            p[1] + (b[1] - p[1]) * (r / l2),
        ];
        out.push(s);
        for q in 1..steps {
            let t = q as f64 / steps as f64;
            let u = 1.0 - t;
            out.push([
                u * u * s[0] + 2.0 * u * t * p[0] + t * t * e[0],
                u * u * s[1] + 2.0 * u * t * p[1] + t * t * e[1],
            ]);
        }
        out.push(e);
    }
    out.push(pts[pts.len() - 1]);
    out
}

pub fn poly_length(pts: &[Pt]) -> f64 {
    pts.windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .sum()
}

/// Flaches Array [x0, z0, x1, z1, …] mit zwei Nachkommastellen.
pub fn flatten(pts: &[Pt]) -> Vec<f64> {
    pts.iter().flat_map(|p| [r2(p[0]), r2(p[1])]).collect()
}

/// Kumulierte Längen einer Polylinie (flaches Array)
pub fn cumulative(flat: &[f64]) -> Vec<f64> {
    let n = flat.len() / 2;
    let mut cum = vec![0.0; n];
    for i in 1..n {
        cum[i] =
            cum[i - 1] + (flat[2 * i] - flat[2 * i - 2]).hypot(flat[2 * i + 1] - flat[2 * i - 1]);
    }
    cum
}

/// Nächster Punkt (Bogenlänge) auf einer Polylinie → (s, Abstand)
pub fn project_on_polyline(flat: &[f64], cum: &[f64], x: f64, z: f64) -> (f64, f64) {
    let mut best = f64::INFINITY;
    let mut best_s = 0.0;
    let n = flat.len() / 2;
    for i in 1..n {
        let (ax, az) = (flat[2 * i - 2], flat[2 * i - 1]);
        let (bx, bz) = (flat[2 * i], flat[2 * i + 1]);
        let (dx, dz) = (bx - ax, bz - az);
        let l2 = nz(dx * dx + dz * dz);
        let t = (((x - ax) * dx + (z - az) * dz) / l2).clamp(0.0, 1.0);
        let (px, pz) = (ax + dx * t, az + dz * t);
        let d = (px - x).powi(2) + (pz - z).powi(2);
        if d < best {
            best = d;
            best_s = cum[i - 1] + l2.sqrt() * t;
        }
    }
    (best_s, best.sqrt())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::rng::Rng;

    fn world() -> World {
        let mut w = World::new(8, &mut Rng::new(1));
        w.update_roads();
        w
    }

    mod find {
        use super::*;

        #[test]
        fn car_path_stays_on_active_roads_and_is_cached() {
            let w = world();
            let mut pf = PathFinder::new(&w);
            let roads: Vec<usize> = (0..w.tile_count())
                .filter(|k| w.road_active[*k] != 0)
                .collect();
            let (a, b) = (roads[0], roads[roads.len() - 1]);
            let p = pf.find(&w, Some(a), Some(b), Mode::Car).expect("Weg");
            assert_eq!(p[0], a);
            assert_eq!(*p.last().unwrap(), b);
            for k in p.iter() {
                assert!(w.road_active[*k] != 0);
            }
            for pair in p.windows(2) {
                let d = pair[0].abs_diff(pair[1]);
                assert!(d == 1 || d == w.size);
            }
            let again = pf.find(&w, Some(a), Some(b), Mode::Car).unwrap();
            assert!(Arc::ptr_eq(&p, &again));
            assert_eq!(pf.cache_len(), 1);
        }

        #[test]
        fn missing_tile_or_unreachable_gives_none() {
            let w = world();
            let mut pf = PathFinder::new(&w);
            assert!(pf.find(&w, None, Some(3), Mode::Walk).is_none());
            // Auto zu einer Kachel mitten im Rand ohne Straße
            let road = (0..w.tile_count())
                .find(|k| w.road_active[*k] != 0)
                .unwrap();
            assert!(pf.find(&w, Some(road), Some(0), Mode::Car).is_none() || w.road_active[0] != 0);
        }
    }

    mod polylines {
        use super::*;

        #[test]
        fn simplify_drops_collinear_points() {
            let pts = vec![[0.0, 0.0], [1.0, 0.0], [2.0, 0.0], [2.0, 1.0]];
            assert_eq!(simplify(&pts), vec![[0.0, 0.0], [2.0, 0.0], [2.0, 1.0]]);
        }

        #[test]
        fn offset_right_moves_straight_line_sideways() {
            let pts = vec![[0.0, 0.0], [10.0, 0.0]];
            let out = offset_right(&pts, 0.5);
            assert!((out[0][1] - 0.5).abs() < 1e-9);
            assert!((out[1][1] - 0.5).abs() < 1e-9);
        }

        #[test]
        fn round_corners_keeps_ends_and_adds_points() {
            let pts = vec![[0.0, 0.0], [5.0, 0.0], [5.0, 5.0]];
            let out = round_corners(&pts, 1.0, 3);
            assert_eq!(out.first(), Some(&[0.0, 0.0]));
            assert_eq!(out.last(), Some(&[5.0, 5.0]));
            assert_eq!(out.len(), 2 + 4);
            assert!(poly_length(&out) < poly_length(&pts));
        }

        #[test]
        fn cumulative_and_projection_agree() {
            let flat = flatten(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]]);
            let cum = cumulative(&flat);
            assert_eq!(cum, vec![0.0, 10.0, 20.0]);
            let (s, d) = project_on_polyline(&flat, &cum, 10.5, 5.0);
            assert!((s - 15.0).abs() < 1e-9);
            assert!((d - 0.5).abs() < 1e-9);
        }
    }
}
