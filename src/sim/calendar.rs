//! Kalender: Tag-Nacht-Wechsel, Tage, Jahreszeiten und Jahre.
//!
//! Ein „Tag“ (Alter, Verlauf) dauert 24 Stunden Simulationszeit, der Tag-Nacht-Wechsel
//! ist schneller (Standard 6 Stunden). Ein Jahr hat 80 Tage, jede Jahreszeit 20 Tage.

use crate::config::DAY;
use crate::util::r2;
use serde::Serialize;

pub const SEASONS: [&str; 4] = ["Frühling", "Sommer", "Herbst", "Winter"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Season {
    Fruehling,
    Sommer,
    Herbst,
    Winter,
}

impl Season {
    pub fn from_index(i: usize) -> Self {
        match i % 4 {
            0 => Season::Fruehling,
            1 => Season::Sommer,
            2 => Season::Herbst,
            _ => Season::Winter,
        }
    }

    pub fn name(self) -> &'static str {
        SEASONS[self as usize]
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Calendar {
    /// Dauer eines Tag-Nacht-Zyklus (ms)
    pub cycle_ms: f64,
    /// Dauer eines Jahres (ms)
    pub year_ms: f64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ClockInfo {
    pub tag: i64,
    pub jahr: i64,
    pub jahreszeit: &'static str,
    pub jahres_anteil: f64,
    pub uhr: String,
    pub nacht: bool,
    /// Schnelldurchlauf (B12): ganze Tage ohne Uhrzeit, das Licht steht fest
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub schnelldurchlauf: bool,
    /// feste Stunde für das Licht (Schnelldurchlauf oder sehr hohes Test-Tempo)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tageszeit: Option<f64>,
    /// Tag im laufenden Jahr (1 bis Tage je Jahr), nur im Schnelldurchlauf
    #[serde(skip_serializing_if = "Option::is_none")]
    pub jahrestag: Option<i64>,
}

impl Calendar {
    pub fn new(cycle_ms: f64, year_ms: f64) -> Self {
        Self { cycle_ms, year_ms }
    }

    /// Uhrzeit im Tag-Nacht-Zyklus (0–24), Start um 6:00 Uhr.
    pub fn hod(&self, t: f64) -> f64 {
        ((t / self.cycle_ms + 0.25) % 1.0) * 24.0
    }

    /// Nächster Zeitpunkt ab `t`, an dem die Uhr `h` zeigt.
    pub fn next_hod(&self, t: f64, h: f64) -> f64 {
        let dh = (((h - self.hod(t)) % 24.0) + 24.0) % 24.0;
        t + (dh / 24.0) * self.cycle_ms
    }

    /// Dauer von `h` Zyklusstunden in ms.
    pub fn hod_ms(&self, h: f64) -> f64 {
        (h / 24.0) * self.cycle_ms
    }

    pub fn cycle_index(&self, t: f64) -> i64 {
        (t / self.cycle_ms + 0.25).floor() as i64
    }

    /// Tag seit Gründung, bei 0 beginnend.
    pub fn day_index(&self, t: f64) -> i64 {
        (t / DAY).floor() as i64
    }

    pub fn is_night(&self, t: f64) -> bool {
        let h = self.hod(t);
        !(6.0..18.0).contains(&h)
    }

    /// Jahr seit Gründung, bei 1 beginnend.
    pub fn year(&self, t: f64) -> i64 {
        (t / self.year_ms).floor() as i64 + 1
    }

    /// Anteil des laufenden Jahres (0 bis unter 1).
    pub fn year_fraction(&self, t: f64) -> f64 {
        (t % self.year_ms) / self.year_ms
    }

    pub fn season(&self, t: f64) -> Season {
        let season_ms = self.year_ms / 4.0;
        Season::from_index(((t % self.year_ms) / season_ms).floor() as usize)
    }

    pub fn clock_info(&self, t: f64) -> ClockInfo {
        let h = self.hod(t);
        let hh = h.floor();
        let mm = ((h - hh) * 60.0).floor();
        ClockInfo {
            tag: self.day_index(t) + 1,
            jahr: self.year(t),
            jahreszeit: self.season(t).name(),
            jahres_anteil: r2(self.year_fraction(t)),
            uhr: format!("{:02}:{:02}", hh as u32, mm as u32),
            nacht: self.is_night(t),
            schnelldurchlauf: false,
            tageszeit: None,
            jahrestag: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::HOUR;

    fn cal() -> Calendar {
        Calendar::new(6.0 * HOUR, 80.0 * DAY)
    }

    /// Beginn des Tages `n` (1-basiert, wie in der Anzeige)
    fn day(n: i64) -> f64 {
        (n - 1) as f64 * DAY
    }

    mod season {
        use super::*;

        #[test]
        fn day_21_is_summer() {
            assert_eq!(cal().season(day(21)), Season::Sommer);
            assert_eq!(cal().season(day(20)), Season::Fruehling);
        }

        #[test]
        fn seasons_last_20_days_each() {
            let c = cal();
            assert_eq!(c.season(day(1)), Season::Fruehling);
            assert_eq!(c.season(day(41)), Season::Herbst);
            assert_eq!(c.season(day(61)), Season::Winter);
            assert_eq!(c.season(day(81) - 1.0), Season::Winter);
            assert_eq!(c.season(day(81)), Season::Fruehling);
        }
    }

    mod year {
        use super::*;

        #[test]
        fn day_81_is_year_2() {
            assert_eq!(cal().year(day(81)), 2);
            assert_eq!(cal().year(day(80)), 1);
        }

        #[test]
        fn year_fraction_restarts_each_year() {
            let c = cal();
            assert_eq!(c.year_fraction(day(81)), 0.0);
            assert_eq!(c.year_fraction(day(41)), 0.5);
        }
    }

    mod clock_info {
        use super::*;

        #[test]
        fn start_is_6_oclock_day_1_spring() {
            let i = cal().clock_info(0.0);
            assert_eq!(i.uhr, "06:00");
            assert_eq!(
                (i.tag, i.jahr, i.jahreszeit, i.nacht),
                (1, 1, "Frühling", false)
            );
        }

        #[test]
        fn half_cycle_later_is_night() {
            let c = cal();
            let i = c.clock_info(3.0 * HOUR);
            assert_eq!(i.uhr, "18:00");
            assert!(i.nacht);
        }
    }

    mod next_hod {
        use super::*;

        #[test]
        fn next_hod_lies_ahead_within_one_cycle() {
            let c = cal();
            for t in [0.0, 1234.0, 5.5 * HOUR] {
                let n = c.next_hod(t, 8.0);
                assert!(n >= t && n < t + c.cycle_ms);
                assert!((c.hod(n) - 8.0).abs() < 1e-6);
            }
        }

        #[test]
        fn same_hour_returns_same_time() {
            let c = cal();
            assert_eq!(c.next_hod(0.0, 6.0), 0.0);
        }
    }
}
