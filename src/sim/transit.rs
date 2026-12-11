//! Schienenverkehr: Ringbahn um die Stadt und Straßenbahnlinien („ideale Strecken“).
//!
//! Jede Linie ist eine geschlossene Schleife, auf der Fahrzeuge in gleichen Abständen
//! fahren und an Haltestellen halten. Der Fahrplan ist rein zeitbasiert und wird
//! identisch im Browser berechnet – der Server muss keine Positionen übertragen.

use crate::sim::paths::{
    cumulative, flatten, offset_right, project_on_polyline, round_corners, simplify, Pt,
};
use crate::sim::world::{Plot, World, MARGIN, PARK, PLOT, ROAD};
use crate::util::heap::MinHeap;
use crate::util::{r2, ser_num, ser_nums, Num};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;

/// Anfahren/Bremsen verlängert die Fahrzeit je Abschnitt
const EASE: f64 = 1.25;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LineKind {
    Ring,
    Tram,
}

pub struct LineType {
    pub speed: f64,
    pub dwell: f64,
    pub cars: &'static [&'static str],
    pub car_len: f64,
    pub capacity: u32,
}

pub fn line_type(kind: LineKind) -> &'static LineType {
    static RING: LineType = LineType {
        speed: 1.7,
        dwell: 8.0,
        cars: &[
            "train-electric-square-a",
            "train-electric-square-b",
            "train-electric-square-c",
        ],
        car_len: 1.12,
        capacity: 120,
    };
    static TRAM: LineType = LineType {
        speed: 1.1,
        dwell: 6.0,
        cars: &["train-tram-classic", "train-tram-classic"],
        car_len: 1.12,
        capacity: 60,
    };
    match kind {
        LineKind::Ring => &RING,
        LineKind::Tram => &TRAM,
    }
}

const STREETS: [&str; 28] = [
    "Lindenstraße",
    "Schillerplatz",
    "Goethestraße",
    "Am Markt",
    "Bahnhofstraße",
    "Mühlenweg",
    "Rathausplatz",
    "Parkallee",
    "Kirchgasse",
    "Hauptstraße",
    "Gartenweg",
    "Brunnenplatz",
    "Ahornweg",
    "Schulstraße",
    "Am Anger",
    "Kastanienallee",
    "Feldstraße",
    "Uhlandstraße",
    "Brückenstraße",
    "Am Wasserturm",
    "Werkstraße",
    "Hafenstraße",
    "Eichendorffweg",
    "Rosenstraße",
    "Birkenweg",
    "Am Stadtpark",
    "Kantstraße",
    "Mozartstraße",
];

const RING_NAMES: [&str; 6] = [
    "Lindenhof",
    "Eisenwerk",
    "Sonnenfeld",
    "Chemiepark",
    "Rosengarten",
    "Logistikpark",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Station {
    pub id: usize,
    pub name: String,
    pub x: f64,
    pub z: f64,
    pub px: f64,
    pub pz: f64,
    pub rot: f64,
    pub kind: LineKind,
    pub tile: i64,
    #[serde(default)]
    pub lines: Vec<u32>,
}

#[derive(Debug, Clone)]
pub struct Stop {
    pub station: usize,
    pub s: f64,
}

#[derive(Debug, Clone)]
pub struct TableRow {
    pub arr: f64,
    pub dep: f64,
    pub s: f64,
    pub dist: f64,
    pub travel: f64,
}

#[derive(Debug, Clone)]
pub struct Line {
    pub id: u32,
    pub kind: LineKind,
    pub name: String,
    pub color: &'static str,
    pub pts: Vec<f64>,
    pub cum: Vec<f64>,
    pub length: f64,
    pub stops: Vec<Stop>,
    pub vehicles: usize,
    pub speed: f64,
    pub dwell: f64,
    pub epoch: f64,
    pub capacity: u32,
    pub tracks: Vec<Vec<f64>>,
    pub stations: Vec<usize>,
    /// Sekunden für eine Runde
    pub period: f64,
    pub table: Vec<TableRow>,
    pub tiles: Option<Vec<usize>>,
    pub rail_tiles: Vec<usize>,
}

#[derive(Debug, Clone, Copy)]
pub struct Near {
    pub station: usize,
    /// Gehdistanz in Kacheln
    pub walk: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct Departure {
    pub k: usize,
    pub dep: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct Connection {
    pub line: u32,
    pub i: usize,
    pub j: usize,
    pub k: usize,
    pub dep: f64,
    pub arr: f64,
    pub total: f64,
    pub a: Near,
    pub b: Near,
}

#[derive(Debug, Clone, Default)]
pub struct Transit {
    pub lines: Vec<Line>,
    pub stations: Vec<Station>,
    pub next_line_id: u32,
    pub street_idx: usize,
    /// Mitfahrende je Fahrzeug: (Linie, Fahrzeug) -> Einwohner
    pub passengers: HashMap<(u32, usize), Vec<u32>>,
    /// Tempozuschlag aus der Forschung (Elektrifizierung +15 %), nicht gespeichert
    pub tempo: f64,
}

// ---------------------------------------------------------------- Speicherformat

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedTransit {
    pub next_line_id: u32,
    #[serde(default)]
    pub street_idx: usize,
    pub stations: Vec<Station>,
    pub lines: Vec<SavedLine>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedLine {
    pub id: u32,
    pub kind: LineKind,
    pub name: String,
    #[serde(serialize_with = "ser_nums")]
    pub pts: Vec<f64>,
    pub stations: Vec<usize>,
    pub vehicles: usize,
    #[serde(serialize_with = "ser_num")]
    pub epoch: f64,
    pub tracks: Vec<Vec<f64>>,
    #[serde(default)]
    pub tiles: Option<Vec<usize>>,
}

// ---------------------------------------------------------------- Client-Format

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientLine<'a> {
    pub id: u32,
    pub kind: LineKind,
    pub name: &'a str,
    pub color: &'static str,
    #[serde(serialize_with = "ser_nums")]
    pub pts: &'a [f64],
    pub length: Num,
    pub vehicles: usize,
    pub epoch: Num,
    pub period: f64,
    pub cars: &'static [&'static str],
    pub car_len: f64,
    pub table: Vec<[Num; 5]>,
    pub tracks: Vec<Vec<Num>>,
    pub stations: &'a [usize],
}

#[derive(Debug, Clone, Serialize)]
pub struct ClientStation<'a> {
    pub id: usize,
    pub name: &'a str,
    pub x: Num,
    pub z: Num,
    pub px: Num,
    pub pz: Num,
    pub rot: Num,
    pub kind: LineKind,
}

fn js_sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// Startpunkt Mitte oben, im Uhrzeigersinn (Bildschirm: x rechts, z unten)
fn closed_rounded_rect(half: f64, radius: f64, clockwise: bool) -> Vec<Pt> {
    let steps = 8;
    let corners = [
        (half - radius, -half + radius, -PI / 2.0),
        (half - radius, half - radius, 0.0),
        (-half + radius, half - radius, PI / 2.0),
        (-half + radius, -half + radius, PI),
    ];
    let mut pts = vec![[0.0, -half]];
    for (cx, cz, a0) in corners {
        for q in 0..=steps {
            let a = a0 + (q as f64 / steps as f64) * (PI / 2.0);
            pts.push([cx + a.cos() * radius, cz + a.sin() * radius]);
        }
    }
    pts.push([0.0, -half]);
    if !clockwise {
        pts.reverse();
    }
    pts
}

impl Transit {
    pub fn new() -> Self {
        Self {
            next_line_id: 1,
            ..Default::default()
        }
    }

    /// Setzt den Tempozuschlag für alle Linien und rechnet die Fahrpläne neu.
    /// Liefert `true`, wenn sich etwas geändert hat.
    pub fn set_tempo(&mut self, tempo: f64) -> bool {
        if (tempo - self.tempo).abs() < 1e-9 {
            return false;
        }
        self.tempo = tempo;
        for line in &mut self.lines {
            line.speed = line_type(line.kind).speed * (1.0 + tempo);
            Self::build_timetable(line);
        }
        true
    }

    pub fn line(&self, id: u32) -> Option<&Line> {
        self.lines.iter().find(|l| l.id == id)
    }

    pub fn tram_count(&self) -> usize {
        self.lines
            .iter()
            .filter(|l| l.kind == LineKind::Tram)
            .count()
    }

    // ---------------------------------------------------------------- Aufbau
    pub fn build_ring(&mut self, world: &mut World, epoch: f64) {
        let r = (world.inner as f64 - 1.0) / 2.0 + 2.0; // Mittellinie des Rings
        let radius = 3.0;
        let outer = closed_rounded_rect(r + 0.3, radius + 0.3, true);
        let inner = closed_rounded_rect(r - 0.3, radius - 0.3, false);
        let mut station_ids = Vec::new();
        for (d, name) in RING_NAMES.iter().enumerate() {
            let a = (d as f64 * 60.0 + 30.0) * (PI / 180.0);
            let (c, s) = (a.cos(), a.sin());
            let t = r / c.abs().max(s.abs());
            let (mut x, mut z) = (c * t, s * t);
            let lim = r - radius - 1.5;
            if x.abs() >= r - 0.01 {
                z = z.clamp(-lim, lim);
            } else {
                x = x.clamp(-lim, lim);
            }
            // Bahnsteig auf der Stadtseite des Rings
            let nx = if x.abs() >= r - 0.01 { js_sign(x) } else { 0.0 };
            let nz = if nx == 0.0 { js_sign(z) } else { 0.0 };
            let (px, pz) = (x - nx * 0.95, z - nz * 0.95);
            let rot = if nx != 0.0 { 0.0 } else { PI / 2.0 };
            let id = self.add_station(
                world,
                format!("Bf {name}"),
                px,
                pz,
                rot,
                LineKind::Ring,
                0.0,
            );
            station_ids.push(id);
        }
        let ring_tracks = [flatten(&outer), flatten(&inner)];
        for tr in &ring_tracks {
            self.mark_track(world, tr);
        }
        let [t0, t1] = ring_tracks;
        self.add_line(
            LineKind::Ring,
            "Ringbahn (Uhrzeigersinn)".into(),
            t0.clone(),
            &station_ids,
            epoch,
            2,
            vec![t0],
        );
        self.add_line(
            LineKind::Ring,
            "Ringbahn (Gegenrichtung)".into(),
            t1.clone(),
            &station_ids,
            epoch + 37_000.0,
            2,
            vec![t1],
        );
    }

    /// `rot` = Fahrtrichtung der Gleise; der Bahnsteig liegt um `side` nach rechts versetzt.
    #[allow(clippy::too_many_arguments)]
    pub fn add_station(
        &mut self,
        world: &mut World,
        name: String,
        x: f64,
        z: f64,
        rot: f64,
        kind: LineKind,
        side: f64,
    ) -> usize {
        let px = x - rot.cos() * side;
        let pz = z + rot.sin() * side;
        let id = self.stations.len();
        let tile = world.tile_at(x, z);
        self.stations.push(Station {
            id,
            name,
            x: r2(x),
            z: r2(z),
            px: r2(px),
            pz: r2(pz),
            rot,
            kind,
            tile: tile.map(|t| t as i64).unwrap_or(-1),
            lines: Vec::new(),
        });
        if let Some(t) = tile {
            world.station[t] = id as i32;
        }
        world.version += 1;
        id
    }

    /// Markiert die Kacheln unter einem Gleis; liefert sie in Reihenfolge ohne Doppelte.
    pub fn mark_track(&self, world: &mut World, flat: &[f64]) -> Vec<usize> {
        let mut seen = HashSet::new();
        let mut order = Vec::new();
        let mut i = 0;
        while i + 3 < flat.len() {
            let (ax, az, bx, bz) = (flat[i], flat[i + 1], flat[i + 2], flat[i + 3]);
            let n = ((bx - ax).hypot(bz - az) / 0.3).ceil() as usize + 1;
            for q in 0..=n {
                let f = q as f64 / n as f64;
                if let Some(k) = world.tile_at(ax + (bx - ax) * f, az + (bz - az) * f) {
                    if seen.insert(k) {
                        order.push(k);
                        world.rail[k] = world.rail[k].saturating_add(1);
                    }
                }
            }
            i += 2;
        }
        world.version += 1;
        order
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_line(
        &mut self,
        kind: LineKind,
        name: String,
        loop_flat: Vec<f64>,
        station_ids: &[usize],
        epoch: f64,
        vehicles: usize,
        tracks: Vec<Vec<f64>>,
    ) -> usize {
        let ty = line_type(kind);
        let cum = cumulative(&loop_flat);
        let length = cum.last().copied().unwrap_or(0.0);
        // Haltepunkte: jede Station auf der Schleife (Straßenbahn: zweimal, je Richtung)
        let mut stops = Vec::new();
        for sid in station_ids {
            for s in self.station_positions(&loop_flat, &cum, *sid) {
                stops.push(Stop { station: *sid, s });
            }
        }
        stops.sort_by(|a, b| a.s.total_cmp(&b.s));
        let mut stations = Vec::new();
        for sid in station_ids {
            if !stations.contains(sid) {
                stations.push(*sid);
            }
        }
        let id = self.next_line_id;
        self.next_line_id += 1;
        let mut line = Line {
            id,
            kind,
            name,
            color: if kind == LineKind::Ring {
                "#3f74d6"
            } else {
                "#d2402f"
            },
            pts: loop_flat,
            cum,
            length,
            stops,
            vehicles,
            speed: ty.speed * (1.0 + self.tempo),
            dwell: ty.dwell,
            epoch,
            capacity: ty.capacity,
            tracks,
            stations,
            period: 0.0,
            table: Vec::new(),
            tiles: None,
            rail_tiles: Vec::new(),
        };
        Self::build_timetable(&mut line);
        for sid in &line.stations {
            let st = &mut self.stations[*sid];
            if !st.lines.contains(&id) {
                st.lines.push(id);
            }
        }
        self.lines.push(line);
        self.lines.len() - 1
    }

    /// Bogenlängen, an denen die Schleife an der Station vorbeiführt (eine je Durchfahrt).
    fn station_positions(&self, flat: &[f64], cum: &[f64], sid: usize) -> Vec<f64> {
        let st = &self.stations[sid];
        let l = cum.last().copied().unwrap_or(0.0);
        let n = flat.len() / 2;
        let mut runs: Vec<(f64, f64)> = Vec::new(); // (Abstand, s)
        let mut cur: Option<usize> = None;
        for i in 1..n {
            let (ax, az) = (flat[2 * i - 2], flat[2 * i - 1]);
            let (dx, dz) = (flat[2 * i] - ax, flat[2 * i + 1] - az);
            let mut l2 = dx * dx + dz * dz;
            if l2 == 0.0 {
                l2 = 1.0;
            }
            let t = (((st.x - ax) * dx + (st.z - az) * dz) / l2).clamp(0.0, 1.0);
            let d = (ax + dx * t - st.x).hypot(az + dz * t - st.z);
            if d < 1.6 {
                let s_pos = cum[i - 1] + l2.sqrt() * t;
                match cur {
                    None => {
                        runs.push((d, s_pos));
                        cur = Some(runs.len() - 1);
                    }
                    Some(c) if d < runs[c].0 => runs[c] = (d, s_pos),
                    _ => {}
                }
            } else {
                cur = None;
            }
        }
        // Lauf über Anfang/Ende der Schleife zusammenfassen
        if runs.len() > 1 {
            let first = runs[0];
            let last = runs[runs.len() - 1];
            if first.1 < 1.6 && last.1 > l - 1.6 {
                if last.0 < first.0 {
                    runs[0] = last;
                }
                runs.pop();
            }
        }
        if runs.is_empty() {
            runs.push((0.0, project_on_polyline(flat, cum, st.x, st.z).0));
        }
        runs.iter().map(|r| r.1.min(l - 0.01)).collect()
    }

    fn build_timetable(line: &mut Line) {
        let mut t = 0.0;
        let mut table = Vec::with_capacity(line.stops.len());
        let n = line.stops.len();
        for i in 0..n {
            let a = &line.stops[i];
            let b = &line.stops[(i + 1) % n];
            let mut dist = b.s - a.s;
            if dist <= 0.0 {
                dist += line.length;
            }
            let travel = (dist / line.speed) * EASE;
            table.push(TableRow {
                arr: t,
                dep: t + line.dwell,
                s: a.s,
                dist,
                travel,
            });
            t += line.dwell + travel;
        }
        line.period = t;
        line.table = table;
    }

    /// Fahrzeug k: Zykluszeit (s) zum Zeitpunkt t_sim (ms)
    pub fn phase(line: &Line, k: usize, t_sim: f64) -> f64 {
        let p = line.period;
        let x = ((t_sim - line.epoch) / 1000.0 + (k as f64 * p) / line.vehicles as f64) % p;
        if x < 0.0 {
            x + p
        } else {
            x
        }
    }

    /// Nächste Abfahrt an Haltepunkt i ab t_sim
    pub fn next_departure(line: &Line, i: usize, t_sim: f64) -> Departure {
        let p = line.period;
        let mut best: Option<(usize, f64)> = None;
        for k in 0..line.vehicles {
            let ph = Self::phase(line, k, t_sim);
            let mut wait = line.table[i].dep - ph;
            if wait < 0.5 {
                wait += p; // Tür geht gerade zu → nächster Zug
            }
            if best.map(|b| wait < b.1).unwrap_or(true) {
                best = Some((k, wait));
            }
        }
        let (k, wait) = best.unwrap_or((0, 0.0));
        Departure {
            k,
            dep: t_sim + wait * 1000.0,
        }
    }

    pub fn ride_seconds(line: &Line, i: usize, j: usize) -> f64 {
        let mut d = line.table[j].arr - line.table[i].dep;
        if d <= 0.0 {
            d += line.period;
        }
        d
    }

    /// Bester Weg mit einer Linie zwischen zwei Stationen in Laufweite.
    pub fn best_connection(
        &self,
        near_a: &[Near],
        near_b: &[Near],
        t_sim: f64,
        walk_speed: f64,
    ) -> Option<Connection> {
        let mut best: Option<Connection> = None;
        for a in near_a {
            for b in near_b {
                if a.station == b.station {
                    continue;
                }
                for line in &self.lines {
                    if !line.stations.contains(&a.station) || !line.stations.contains(&b.station) {
                        continue;
                    }
                    for i in 0..line.stops.len() {
                        if line.stops[i].station != a.station {
                            continue;
                        }
                        let arrive_at_stop = t_sim + (a.walk / walk_speed) * 1000.0;
                        let dep = Self::next_departure(line, i, arrive_at_stop);
                        for j in 0..line.stops.len() {
                            if line.stops[j].station != b.station {
                                continue;
                            }
                            let ride = Self::ride_seconds(line, i, j);
                            let total = (dep.dep - t_sim) / 1000.0 + ride + b.walk / walk_speed;
                            if best.map(|bb| total < bb.total).unwrap_or(true) {
                                best = Some(Connection {
                                    line: line.id,
                                    i,
                                    j,
                                    k: dep.k,
                                    dep: dep.dep,
                                    arr: dep.dep + ride * 1000.0,
                                    total,
                                    a: *a,
                                    b: *b,
                                });
                            }
                        }
                    }
                }
            }
        }
        best
    }

    pub fn stations_near(&self, x: f64, z: f64, max_dist: f64) -> Vec<Near> {
        self.stations
            .iter()
            .filter_map(|st| {
                let d = (st.x - x).abs() + (st.z - z).abs();
                (d <= max_dist).then_some(Near {
                    station: st.id,
                    walk: d * 1.15,
                })
            })
            .collect()
    }

    pub fn board(&mut self, line: u32, k: usize, rid: u32) {
        let set = self.passengers.entry((line, k)).or_default();
        if !set.contains(&rid) {
            set.push(rid);
        }
    }

    pub fn alight(&mut self, line: u32, k: usize, rid: u32) {
        if let Some(set) = self.passengers.get_mut(&(line, k)) {
            set.retain(|r| *r != rid);
        }
    }

    // ---------------------------------------------------------------- Straßenbahnbau
    /// Sucht die „ideale“ Strecke zwischen zwei Kacheln. Gleise dürfen Straßen nur
    /// rechtwinklig kreuzen; Gebäude im Weg sind teuer, aber möglich (Abriss).
    pub fn plan_tram_path(
        world: &World,
        from: usize,
        to: usize,
        demolition_cost: impl Fn(&Plot) -> f64,
    ) -> Option<Vec<usize>> {
        let w = world;
        let s = w.size;
        let n = s * s * 4;
        let mut g = vec![f32::INFINITY; n];
        let mut came = vec![-1i64; n];
        let mut closed = vec![false; n];
        let mut heap: MinHeap<usize> = MinHeap::new();
        const DX: [i64; 4] = [1, 0, -1, 0];
        const DZ: [i64; 4] = [0, 1, 0, -1];
        let (tx, tz) = ((to % s) as i64, (to / s) as i64);
        let lo = MARGIN as i64;
        let hi = (MARGIN + w.inner) as i64;
        let inside = |i: i64, j: i64| i >= lo && j >= lo && i < hi && j < hi;
        let h = |k: usize| ((k % s) as i64 - tx).abs() as f64 + ((k / s) as i64 - tz).abs() as f64;
        for d in 0..4 {
            g[from * 4 + d] = 0.0;
            heap.push(h(from), from * 4 + d);
        }
        let mut goal: Option<usize> = None;
        while let Some((_, st)) = heap.pop() {
            if closed[st] {
                continue;
            }
            closed[st] = true;
            let k = st >> 2;
            let dir = st & 3;
            if k == to {
                goal = Some(st);
                break;
            }
            let (i, j) = ((k % s) as i64, (k / s) as i64);
            let on_cross = w.typ[k] == ROAD || w.rail[k] > 0;
            for nd in 0..4usize {
                if (nd + 2) % 4 == dir && k != from {
                    continue; // nicht umkehren
                }
                if on_cross && k != from && nd != dir {
                    continue; // auf Kreuzungen geradeaus
                }
                let (ni, nj) = (i + DX[nd], j + DZ[nd]);
                if !inside(ni, nj) {
                    continue;
                }
                let nk = nj as usize * s + ni as usize;
                let mut cost = 1.0;
                if w.station[nk] >= 0 && nk != to {
                    continue;
                }
                if w.typ[nk] == ROAD {
                    if w.is_intersection(nk) {
                        continue;
                    }
                    let move_axis = if nd % 2 == 0 { 'x' } else { 'z' };
                    if w.road_axis(nk) == Some(move_axis) {
                        continue; // nicht längs auf der Straße
                    }
                    if w.rail[nk] != 0 {
                        continue;
                    }
                    cost += 0.6;
                } else if w.rail[nk] != 0 {
                    if w.rail[k] != 0 && w.typ[k] != ROAD {
                        continue; // nicht längs neben fremden Gleisen
                    }
                    cost += 1.5; // fremdes Gleis kreuzen
                } else if w.typ[nk] == PARK {
                    cost += 0.4;
                } else if w.typ[nk] == PLOT {
                    if let Some(p) = w.plot_at(nk) {
                        cost += demolition_cost(p);
                    }
                }
                if nd != dir && k != from {
                    cost += 1.2;
                }
                let ns = nk * 4 + nd;
                let ng = g[st] + cost as f32;
                if ng < g[ns] {
                    g[ns] = ng;
                    came[ns] = st as i64;
                    heap.push(f64::from(ng) + h(nk), ns);
                }
            }
        }
        let goal = goal?;
        let mut tiles: Vec<usize> = Vec::new();
        let mut st = goal as i64;
        while st != -1 {
            let k = (st as usize) >> 2;
            if tiles.last() != Some(&k) {
                tiles.push(k);
            }
            st = came[st as usize];
        }
        tiles.reverse();
        Some(tiles)
    }

    /// Baut eine Straßenbahnlinie entlang der Kachelstrecke; liefert den Index der Linie.
    pub fn build_tram(
        &mut self,
        world: &mut World,
        tiles: &[usize],
        name_a: &str,
        name_b: &str,
        epoch: f64,
    ) -> usize {
        // Haltestellen: Anfang, Ende und etwa alle 9 Kacheln (nicht auf Straßen/Kreuzungen)
        let mut stop_idx = vec![0usize];
        let mut last = 0;
        for q in 1..tiles.len().saturating_sub(1) {
            let k = tiles[q];
            if q - last >= 9
                && tiles.len() - 1 - q >= 5
                && world.typ[k] != ROAD
                && world.rail[k] == 0
            {
                stop_idx.push(q);
                last = q;
            }
        }
        stop_idx.push(tiles.len() - 1);

        let pts: Vec<Pt> = tiles
            .iter()
            .map(|k| [world.tile_x(*k), world.tile_z(*k)])
            .collect();
        let center = round_corners(&simplify(&pts), 0.55, 4);
        let fwd = offset_right(&center, 0.2);
        let rev: Vec<Pt> = center.iter().rev().copied().collect();
        let back = offset_right(&rev, 0.2);
        let mut loop_pts = fwd.clone();
        loop_pts.extend_from_slice(&back);
        loop_pts.push(fwd[0]);
        let loop_flat = flatten(&loop_pts);
        let tracks = vec![flatten(&fwd), flatten(&back)];
        let mut rail_tiles: Vec<usize> = Vec::new();
        let mut rail_seen = HashSet::new();
        for tr in &tracks {
            for k in self.mark_track(world, tr) {
                if rail_seen.insert(k) {
                    rail_tiles.push(k);
                }
            }
        }

        let mut station_ids = Vec::new();
        for (q, idx) in stop_idx.iter().enumerate() {
            let k = tiles[*idx];
            let name = if q == 0 {
                name_a.to_string()
            } else if q == stop_idx.len() - 1 {
                name_b.to_string()
            } else {
                let n = STREETS[self.street_idx % STREETS.len()].to_string();
                self.street_idx += 1;
                n
            };
            let a = tiles[idx.saturating_sub(1)];
            let b = tiles[(idx + 1).min(tiles.len() - 1)];
            let rot = (world.tile_x(b) - world.tile_x(a)).atan2(world.tile_z(b) - world.tile_z(a));
            let existing = self
                .stations
                .iter()
                .find(|st| st.tile == k as i64)
                .map(|st| st.id);
            let sid = match existing {
                Some(id) => id,
                None => {
                    let (x, z) = (world.tile_x(k), world.tile_z(k));
                    self.add_station(world, name, x, z, rot, LineKind::Tram, 0.5)
                }
            };
            station_ids.push(sid);
        }
        let vehicles = ((tiles.len() as f64 / 22.0 + 0.5).floor() as usize).clamp(1, 4);
        let idx = self.add_line(
            LineKind::Tram,
            format!("Tram {name_a} – {name_b}"),
            loop_flat,
            &station_ids,
            epoch,
            vehicles,
            tracks,
        );
        self.lines[idx].tiles = Some(tiles.to_vec());
        self.lines[idx].rail_tiles = rail_tiles;
        world.version += 1;
        idx
    }

    // ---------------------------------------------------------------- Speichern/Laden
    pub fn save(&self) -> SavedTransit {
        SavedTransit {
            next_line_id: self.next_line_id,
            street_idx: self.street_idx,
            stations: self.stations.clone(),
            lines: self
                .lines
                .iter()
                .map(|l| SavedLine {
                    id: l.id,
                    kind: l.kind,
                    name: l.name.clone(),
                    pts: l.pts.clone(),
                    stations: l.stations.clone(),
                    vehicles: l.vehicles,
                    epoch: l.epoch,
                    tracks: l.tracks.clone(),
                    tiles: l.tiles.clone(),
                })
                .collect(),
        }
    }

    pub fn restore(world: &mut World, data: &SavedTransit) -> Self {
        let mut t = Transit::new();
        t.street_idx = data.street_idx;
        t.stations = data.stations.clone();
        for st in t.stations.iter_mut() {
            st.lines.clear();
            if st.tile >= 0 && (st.tile as usize) < world.station.len() {
                world.station[st.tile as usize] = st.id as i32;
            }
        }
        for l in &data.lines {
            for tr in &l.tracks {
                t.mark_track(world, tr);
            }
            t.next_line_id = l.id;
            let idx = t.add_line(
                l.kind,
                l.name.clone(),
                l.pts.clone(),
                &l.stations,
                l.epoch,
                l.vehicles,
                l.tracks.clone(),
            );
            t.lines[idx].tiles = l.tiles.clone();
        }
        let max_id = t.lines.iter().map(|l| l.id + 1).max().unwrap_or(1);
        t.next_line_id = data.next_line_id.max(1).max(max_id);
        t
    }

    pub fn client_lines(&self) -> Vec<ClientLine<'_>> {
        self.lines
            .iter()
            .map(|l| ClientLine {
                id: l.id,
                kind: l.kind,
                name: &l.name,
                color: l.color,
                pts: &l.pts,
                length: Num(r2(l.length)),
                vehicles: l.vehicles,
                epoch: Num(l.epoch),
                period: l.period,
                cars: line_type(l.kind).cars,
                car_len: line_type(l.kind).car_len,
                table: l
                    .table
                    .iter()
                    .map(|t| {
                        [
                            Num(r2(t.arr)),
                            Num(r2(t.dep)),
                            Num(r2(t.s)),
                            Num(r2(t.dist)),
                            Num(r2(t.travel)),
                        ]
                    })
                    .collect(),
                tracks: l
                    .tracks
                    .iter()
                    .map(|tr| tr.iter().map(|v| Num(*v)).collect())
                    .collect(),
                stations: &l.stations,
            })
            .collect()
    }

    pub fn client_stations(&self) -> Vec<ClientStation<'_>> {
        self.stations
            .iter()
            .map(|s| ClientStation {
                id: s.id,
                name: &s.name,
                x: Num(s.x),
                z: Num(s.z),
                px: Num(s.px),
                pz: Num(s.pz),
                rot: Num(r2(s.rot)),
                kind: s.kind,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::rng::Rng;

    fn ring() -> (World, Transit) {
        let mut w = World::new(10, &mut Rng::new(42));
        let mut t = Transit::new();
        t.build_ring(&mut w, 0.0);
        (w, t)
    }

    mod build_ring {
        use super::*;

        #[test]
        fn ring_has_two_lines_six_stations_and_rails() {
            let (w, t) = ring();
            assert_eq!(t.lines.len(), 2);
            assert_eq!(t.stations.len(), 6);
            assert_eq!(t.lines[0].stops.len(), 6);
            assert!(t.lines[0].period > 0.0);
            assert!(w.rail.iter().any(|r| *r > 0));
            assert_eq!(t.stations[0].lines, vec![1, 2]);
        }

        #[test]
        fn ring_stations_match_javascript_positions() {
            let (_, t) = ring();
            let s = &t.stations[0];
            assert_eq!((s.x, s.z, s.tile), (26.05, 15.59, 2710));
            assert_eq!(s.name, "Bf Lindenhof");
        }
    }

    mod timetable {
        use super::*;

        #[test]
        fn next_departure_is_in_future() {
            let (_, t) = ring();
            let line = &t.lines[0];
            for ts in [0.0, 12_345.0, 9_999_999.0] {
                let dep = Transit::next_departure(line, 2, ts);
                assert!(dep.dep >= ts + 500.0);
                assert!(dep.dep <= ts + line.period * 1000.0 + 1000.0);
            }
        }

        #[test]
        fn ride_seconds_are_positive_and_wrap() {
            let (_, t) = ring();
            let line = &t.lines[0];
            assert!(Transit::ride_seconds(line, 0, 1) > 0.0);
            assert!(Transit::ride_seconds(line, 1, 0) > Transit::ride_seconds(line, 0, 1));
        }
    }

    mod connection {
        use super::*;

        #[test]
        fn best_connection_between_two_ring_stations() {
            let (_, t) = ring();
            let a = [Near {
                station: 0,
                walk: 2.0,
            }];
            let b = [Near {
                station: 3,
                walk: 1.0,
            }];
            let c = t.best_connection(&a, &b, 0.0, 0.32).expect("Verbindung");
            assert!(c.total > 0.0);
            assert!(c.arr > c.dep);
        }

        #[test]
        fn same_station_gives_no_connection() {
            let (_, t) = ring();
            let a = [Near {
                station: 1,
                walk: 0.0,
            }];
            assert!(t.best_connection(&a, &a, 0.0, 0.32).is_none());
        }
    }

    mod tram {
        use super::*;

        #[test]
        fn tram_path_connects_and_line_is_built() {
            let (mut w, mut t) = ring();
            let a = w.plots.iter().find(|p| p.district == 0).unwrap().tiles[0];
            let b = w.plots.iter().find(|p| p.district == 3).unwrap().tiles[0];
            let tiles = Transit::plan_tram_path(&w, a, b, |_| 0.3).expect("Strecke");
            assert_eq!(tiles[0], a);
            assert_eq!(*tiles.last().unwrap(), b);
            let idx = t.build_tram(&mut w, &tiles, "Lindenhof", "Chemiepark", 1000.0);
            let line = &t.lines[idx];
            assert_eq!(line.kind, LineKind::Tram);
            assert!(line.stations.len() >= 2);
            assert!(!line.rail_tiles.is_empty());
            assert_eq!(t.tram_count(), 1);
        }

        #[test]
        fn save_and_restore_keeps_lines_and_stations() {
            let (_, t) = ring();
            let saved = t.save();
            let mut w2 = World::new(10, &mut Rng::new(42));
            let t2 = Transit::restore(&mut w2, &saved);
            assert_eq!(t2.lines.len(), 2);
            assert_eq!(t2.stations.len(), 6);
            assert_eq!(t2.next_line_id, 3);
            assert_eq!(t2.lines[1].period, t.lines[1].period);
            assert!(w2.rail.iter().any(|r| *r > 0));
        }
    }

    mod set_tempo {
        use super::*;

        #[test]
        fn electrification_makes_trains_faster_and_shortens_the_period() {
            let (_, mut t) = ring();
            let before = t.lines[0].period;
            assert!(t.set_tempo(0.15));
            assert!((t.lines[0].speed - 1.7 * 1.15).abs() < 1e-9);
            assert!(t.lines[0].period < before);
        }

        #[test]
        fn same_tempo_changes_nothing() {
            let (_, mut t) = ring();
            assert!(!t.set_tempo(0.0));
            t.set_tempo(0.15);
            assert!(!t.set_tempo(0.15));
        }
    }
}
