//! Simulationstakt und Leistungswächter.
//!
//! Der Takt rechnet die vergangene Zeit nach, sammelt Änderungen und Kennzahlen
//! als fertige SSE-Nachrichten und meldet, wann gespeichert werden soll.
//! Der Leistungswächter misst die CPU-Zeit des Prozesses im Verhältnis zur
//! Rechenleistung des Rechners. Wird die Grenze erreicht, drosselt sich die
//! Simulation und es ziehen keine weiteren Einwohner zu.

use super::hub::{frame, PING};
use crate::sim::Simulation;
use crate::util::round;
use axum::body::Bytes;
use serde_json::json;

pub const SAVE_INTERVAL_MS: i64 = 5 * 60_000;
pub const STATS_INTERVAL_MS: i64 = 2_000;
pub const HEARTBEAT_MS: i64 = 15_000;
const MAX_GAP_MS: i64 = 60_000;
const MAX_STEP_MS: f64 = 30_000.0;

/// CPU-Zeit des eigenen Prozesses (Benutzer + System) in Mikrosekunden.
pub fn process_cpu_us() -> u64 {
    // SAFETY: getrusage schreibt nur in die übergebene Struktur.
    unsafe {
        let mut ru: libc::rusage = std::mem::zeroed();
        if libc::getrusage(libc::RUSAGE_SELF, &mut ru) != 0 {
            return 0;
        }
        let us = |t: libc::timeval| (t.tv_sec as u64) * 1_000_000 + (t.tv_usec as u64);
        us(ru.ru_utime) + us(ru.ru_stime)
    }
}

/// Leistungswächter.
#[derive(Debug, Clone)]
pub struct Governor {
    last_cpu_us: u64,
    last_wall_us: u64,
    /// geglätteter CPU-Anteil in % der gesamten Rechenleistung
    pub ema: f64,
    /// Pause zwischen zwei Takten
    pub tick_ms: u64,
}

impl Governor {
    pub fn new(cpu_us: u64, wall_us: u64) -> Self {
        Self {
            last_cpu_us: cpu_us,
            last_wall_us: wall_us,
            ema: 0.0,
            tick_ms: 500,
        }
    }

    /// Neue Messung: aktualisiert `sim.perf` (CPU, Drosselung, geschätzte Höchstzahl).
    pub fn measure(&mut self, cpu_us: u64, wall_us: u64, sim: &mut Simulation) {
        let cpu = cpu_us.saturating_sub(self.last_cpu_us) as f64;
        let wall = wall_us.saturating_sub(self.last_wall_us) as f64;
        self.last_cpu_us = cpu_us;
        self.last_wall_us = wall_us;
        if wall <= 0.0 {
            return;
        }
        let cores = sim.cfg.cpu_kerne.max(1) as f64;
        let share = cpu / wall / cores * 100.0;
        self.ema += (share - self.ema) * 0.1;
        let limit = sim.cfg.cpu_limit_prozent;
        let max = sim.cfg.max_einwohner;
        let pop = sim.residents.len() as f64;
        sim.perf.cpu = self.ema;
        sim.perf.gedrosselt = self.ema > limit * 0.85;
        self.tick_ms = if sim.perf.gedrosselt { 1000 } else { 500 };
        // geschätzte Einwohnerzahl, die noch in das Budget passt
        let mut est = max;
        if pop >= 30.0 && self.ema > 0.05 {
            est = max.min(pop * (limit * 0.8) / self.ema);
        }
        if sim.perf.gedrosselt {
            est = est.min(pop);
        }
        sim.perf.limit_einwohner += (est - sim.perf.limit_einwohner) * 0.05;
        if sim.perf.gedrosselt {
            sim.perf.limit_einwohner = sim.perf.limit_einwohner.min(pop);
        }
    }
}

/// Ergebnis eines Takts.
#[derive(Debug, Default)]
pub struct TickOut {
    /// fertige SSE-Nachrichten in Sendereihenfolge
    pub frames: Vec<Bytes>,
    /// Spielstand jetzt speichern
    pub save: bool,
}

/// Zeitsteuerung des Takts (Wanduhr in Millisekunden).
#[derive(Debug, Clone)]
pub struct Ticker {
    last_tick: i64,
    last_stats: i64,
    last_save: i64,
    last_heartbeat: i64,
    pub governor: Governor,
}

impl Ticker {
    pub fn new(now_ms: i64, cpu_us: u64, wall_us: u64) -> Self {
        Self {
            last_tick: now_ms,
            last_stats: 0,
            last_save: now_ms,
            last_heartbeat: now_ms,
            governor: Governor::new(cpu_us, wall_us),
        }
    }

    pub fn tick_ms(&self) -> u64 {
        self.governor.tick_ms
    }

    /// Ein Takt. `cpu_us`/`wall_us` sind die aktuellen Messwerte für den Leistungswächter.
    pub fn tick(&mut self, sim: &mut Simulation, now: i64, cpu_us: u64, wall_us: u64) -> TickOut {
        let mut out = TickOut::default();
        let mut dt = (now - self.last_tick).clamp(0, MAX_GAP_MS) as f64 * sim.rate();
        self.last_tick = now;
        // große Zeitsprünge in Teilschritten rechnen; ein Fehler darf den Takt nicht beenden
        let stepped = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            while dt > 0.0 {
                let step = dt.min(MAX_STEP_MS);
                sim.step(step);
                dt -= step;
            }
        }));
        if stepped.is_err() {
            (sim.log)("[sim] Fehler im Takt");
        }
        if sim.weather_changed {
            sim.weather_changed = false;
            out.frames.push(json_frame("w", sim.current_weather()));
        }
        if !sim.outbox.is_empty() {
            let events = std::mem::take(&mut sim.outbox);
            let data = json!({ "sim": round(sim.sim_ms) as i64, "real": now, "ev": events });
            out.frames.push(json_frame("d", &data));
            self.last_heartbeat = now;
        }
        if now - self.last_stats >= STATS_INTERVAL_MS {
            self.last_stats = now;
            self.governor.measure(cpu_us, wall_us, sim);
            let data = json!({ "sim": round(sim.sim_ms) as i64, "real": now, "stats": sim.compute_stats() });
            out.frames.push(json_frame("s", &data));
            self.last_heartbeat = now;
        }
        if now - self.last_heartbeat > HEARTBEAT_MS {
            out.frames.push(Bytes::from_static(PING.as_bytes()));
            self.last_heartbeat = now;
        }
        if now - self.last_save > SAVE_INTERVAL_MS {
            self.last_save = now;
            out.save = true;
        }
        out
    }
}

/// SSE-Nachricht mit JSON-Inhalt.
pub fn json_frame<T: serde::Serialize + ?Sized>(event: &str, data: &T) -> Bytes {
    let text = serde_json::to_string(data).unwrap_or_else(|_| "null".into());
    frame(event, &text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::testutil::sim;

    fn text(b: &Bytes) -> String {
        String::from_utf8(b.to_vec()).unwrap()
    }

    mod measure {
        use super::*;

        #[test]
        fn smooths_cpu_share_over_all_cores() {
            let mut s = sim(1);
            s.cfg.cpu_kerne = 4;
            let mut g = Governor::new(0, 0);
            // 1 s Wandzeit, 0,4 s CPU auf 4 Kernen = 10 %
            g.measure(400_000, 1_000_000, &mut s);
            assert!((g.ema - 1.0).abs() < 1e-9, "EMA 0,1 · 10 % = 1 %");
            assert!((s.perf.cpu - 1.0).abs() < 1e-9);
            assert!(!s.perf.gedrosselt);
            assert_eq!(g.tick_ms, 500);
        }

        #[test]
        fn throttles_above_limit_and_caps_estimate_at_population() {
            let mut s = sim(1);
            s.cfg.cpu_kerne = 1;
            s.cfg.cpu_limit_prozent = 30.0;
            let mut g = Governor::new(0, 0);
            g.ema = 50.0;
            s.perf.limit_einwohner = 5000.0;
            g.measure(1_000_000, 1_000_000, &mut s);
            assert!(s.perf.gedrosselt);
            assert_eq!(g.tick_ms, 1000);
            assert!(s.perf.limit_einwohner <= s.residents.len() as f64);
        }

        #[test]
        fn ignores_zero_wall_time() {
            let mut s = sim(1);
            let mut g = Governor::new(10, 10);
            g.measure(20, 10, &mut s);
            assert_eq!(g.ema, 0.0);
        }
    }

    mod tick {
        use super::*;

        #[test]
        fn first_tick_sends_stats_and_advances_time() {
            let mut s = sim(3);
            let mut t = Ticker::new(1_000_000, 0, 0);
            let before = s.sim_ms;
            let out = t.tick(&mut s, 1_000_500, 0, 500_000);
            assert!(s.sim_ms > before);
            let all: Vec<String> = out.frames.iter().map(text).collect();
            assert!(
                all.iter().any(|f| f.starts_with("event: s\n")),
                "Kennzahlen im ersten Takt"
            );
            let s_frame = all.iter().find(|f| f.starts_with("event: s\n")).unwrap();
            let json: serde_json::Value =
                serde_json::from_str(s_frame.trim_start_matches("event: s\ndata: ").trim())
                    .unwrap();
            assert_eq!(json["real"], 1_000_500);
            assert!(json["stats"]["einwohner"].as_u64().unwrap() >= 8);
            assert!(!out.save);
        }

        #[test]
        fn sends_deltas_from_outbox_and_empties_it() {
            let mut s = sim(3);
            let mut t = Ticker::new(0, 0, 0);
            t.tick(&mut s, 0, 0, 0);
            // eine Stunde Simulationszeit erzeugt sicher Bewegungen
            let mut found = false;
            for i in 1..40 {
                let out = t.tick(&mut s, i * 30_000, 0, 0);
                if out
                    .frames
                    .iter()
                    .map(text)
                    .any(|f| f.starts_with("event: d\n"))
                {
                    found = true;
                    break;
                }
            }
            assert!(found, "Änderungen werden als d gesendet");
            assert!(s.outbox.is_empty());
        }

        #[test]
        fn caps_long_gaps_at_one_minute() {
            let mut s = sim(3);
            s.cfg.zeitraffer = 1.0;
            let mut t = Ticker::new(0, 0, 0);
            let before = s.sim_ms;
            t.tick(&mut s, 3_600_000, 0, 0);
            assert!((s.sim_ms - before - 60_000.0).abs() < 1e-6);
        }

        #[test]
        fn test_tempo_multiplies_the_elapsed_time() {
            let mut s = sim(3);
            s.cfg.zeitraffer = 2.0;
            let mut t = Ticker::new(0, 0, 0);
            let before = s.sim_ms;
            t.tick(&mut s, 500, 0, 0);
            assert!((s.sim_ms - before - 1_000.0).abs() < 1e-6, "x1: 500 ms · 2");
            s.set_tempo(100).unwrap();
            let before = s.sim_ms;
            t.tick(&mut s, 1_000, 0, 0);
            assert!(
                (s.sim_ms - before - 100_000.0).abs() < 1e-6,
                "x100: 500 ms · 2 · 100"
            );
        }

        #[test]
        fn requests_save_after_five_minutes_and_pings_when_idle() {
            let mut s = sim(3);
            let mut t = Ticker::new(0, 0, 0);
            t.tick(&mut s, 0, 0, 0);
            // Simulation leeren, damit kein d/s den Herzschlag ersetzt
            t.last_stats = i64::MAX / 2;
            s.outbox.clear();
            t.last_heartbeat = 0;
            let out = t.tick(&mut s, SAVE_INTERVAL_MS + 1, 0, 0);
            assert!(out.save);
            let has_ping = out.frames.iter().any(|f| f.as_ref() == PING.as_bytes());
            let has_d = out
                .frames
                .iter()
                .map(text)
                .any(|f| f.starts_with("event: d\n"));
            assert!(has_ping || has_d, "Herzschlag oder Daten nach 15 s Ruhe");
        }

        #[test]
        fn sends_weather_when_changed() {
            let mut s = sim(3);
            s.weather_changed = true;
            let mut t = Ticker::new(0, 0, 0);
            let out = t.tick(&mut s, 0, 0, 0);
            assert!(out
                .frames
                .iter()
                .map(text)
                .any(|f| f.starts_with("event: w\n")));
            assert!(!s.weather_changed);
        }
    }
}
