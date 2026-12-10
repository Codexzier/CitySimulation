//! Zufallswetter je Jahreszeit (ersetzt das echte Wetter von Open-Meteo).
//!
//! Das Wetter wird jede Simulationsstunde fortgeschrieben. Es hängt nur vom Seed und
//! der Simulationszeit ab und ist damit wiederholbar. Typische Lage je Jahreszeit:
//! Frühling Regen und mild, Sommer Sonne, Hitze und mögliche Trockenzeit,
//! Herbst Wind und Regen, Winter Schnee und Kälte.

use crate::config::DAY;
use crate::sim::calendar::{Calendar, Season};
use crate::util::rng::Rng;
use crate::util::{clamp, r1};
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WeatherType {
    Klar,
    Heiter,
    Bewoelkt,
    Bedeckt,
    Nebel,
    Niesel,
    Regen,
    Schnee,
    Gewitter,
}

impl WeatherType {
    pub fn code(self) -> u32 {
        match self {
            WeatherType::Klar => 0,
            WeatherType::Heiter => 1,
            WeatherType::Bewoelkt => 2,
            WeatherType::Bedeckt => 3,
            WeatherType::Nebel => 45,
            WeatherType::Niesel => 53,
            WeatherType::Regen => 63,
            WeatherType::Schnee => 73,
            WeatherType::Gewitter => 95,
        }
    }

    pub fn text(self) -> &'static str {
        match self {
            WeatherType::Klar => "Klar",
            WeatherType::Heiter => "Heiter",
            WeatherType::Bewoelkt => "Teilweise bewölkt",
            WeatherType::Bedeckt => "Bedeckt",
            WeatherType::Nebel => "Nebel",
            WeatherType::Niesel => "Nieselregen",
            WeatherType::Regen => "Regen",
            WeatherType::Schnee => "Schnee",
            WeatherType::Gewitter => "Gewitter",
        }
    }

    /// Schlechtes Wetter: weniger Freizeit draußen, mehr Besuche.
    pub fn is_bad(self) -> bool {
        matches!(
            self,
            WeatherType::Regen | WeatherType::Gewitter | WeatherType::Schnee
        )
    }

    /// Niederschlag reinigt die Luft.
    pub fn is_wet(self) -> bool {
        matches!(
            self,
            WeatherType::Regen | WeatherType::Gewitter | WeatherType::Schnee | WeatherType::Niesel
        )
    }

    fn is_rain(self) -> bool {
        matches!(
            self,
            WeatherType::Regen | WeatherType::Niesel | WeatherType::Gewitter
        )
    }
}

/// Aktuelles Wetter, wie es an den Browser geht.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Weather {
    pub quelle: String,
    pub jahreszeit: String,
    pub temp: f64,
    pub code: u32,
    pub typ: WeatherType,
    pub text: String,
    pub wolken: f64,
    pub wind: f64,
    pub wind_richtung: f64,
    pub niederschlag: f64,
    pub feuchte: f64,
    pub trockenzeit: bool,
}

impl Default for Weather {
    fn default() -> Self {
        Self::of(
            WeatherType::Bewoelkt,
            14.0,
            10.0,
            240.0,
            Season::Fruehling,
            false,
        )
    }
}

impl Weather {
    fn of(typ: WeatherType, temp: f64, wind: f64, dir: f64, season: Season, drought: bool) -> Self {
        let wolken = match typ {
            WeatherType::Klar => 5.0,
            WeatherType::Heiter => 20.0,
            WeatherType::Bewoelkt => 50.0,
            WeatherType::Bedeckt => 90.0,
            WeatherType::Nebel => 100.0,
            WeatherType::Niesel => 85.0,
            WeatherType::Regen | WeatherType::Schnee => 90.0,
            WeatherType::Gewitter => 95.0,
        };
        let niederschlag = match typ {
            WeatherType::Regen => 1.5,
            WeatherType::Niesel => 0.3,
            WeatherType::Schnee => 1.0,
            WeatherType::Gewitter => 4.0,
            _ => 0.0,
        };
        let mut feuchte: f64 = 60.0;
        if typ.is_wet() {
            feuchte += 30.0;
        }
        if typ == WeatherType::Nebel {
            feuchte += 35.0;
        }
        if drought {
            feuchte -= 25.0;
        }
        Self {
            quelle: "zufall".into(),
            jahreszeit: season.name().into(),
            temp: r1(temp),
            code: typ.code(),
            typ,
            text: typ.text().into(),
            wolken,
            wind: wind.round(),
            wind_richtung: dir.round(),
            niederschlag,
            feuchte: clamp(feuchte, 20.0, 100.0),
            trockenzeit: drought,
        }
    }
}

/// Gewichte der Wetterlagen und Grundwind je Jahreszeit.
fn climate(season: Season) -> (f64, [(WeatherType, f64); 9]) {
    use WeatherType::*;
    match season {
        Season::Fruehling => (
            12.0,
            [
                (Klar, 2.0),
                (Heiter, 3.0),
                (Bewoelkt, 3.0),
                (Bedeckt, 2.0),
                (Nebel, 1.0),
                (Niesel, 2.0),
                (Regen, 3.0),
                (Gewitter, 0.3),
                (Schnee, 0.2),
            ],
        ),
        Season::Sommer => (
            8.0,
            [
                (Klar, 5.0),
                (Heiter, 4.0),
                (Bewoelkt, 2.0),
                (Bedeckt, 1.0),
                (Nebel, 0.2),
                (Niesel, 0.5),
                (Regen, 1.0),
                (Gewitter, 1.0),
                (Schnee, 0.0),
            ],
        ),
        Season::Herbst => (
            22.0,
            [
                (Klar, 1.0),
                (Heiter, 1.0),
                (Bewoelkt, 2.0),
                (Bedeckt, 3.0),
                (Nebel, 2.0),
                (Niesel, 2.0),
                (Regen, 4.0),
                (Gewitter, 0.3),
                (Schnee, 0.3),
            ],
        ),
        Season::Winter => (
            15.0,
            [
                (Klar, 1.0),
                (Heiter, 1.0),
                (Bewoelkt, 2.0),
                (Bedeckt, 3.0),
                (Nebel, 2.0),
                (Niesel, 0.5),
                (Regen, 1.0),
                (Gewitter, 0.0),
                (Schnee, 4.0),
            ],
        ),
    }
}

/// Fortschreibung des Zufallswetters; Zustand wird im Spielstand gespeichert.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WeatherModel {
    pub rng: u32,
    /// Abweichung der Temperatur vom Jahresgang (°C)
    pub anomalie: f64,
    /// Ende einer Trockenzeit (Simulationszeit in ms), 0 = keine
    pub trocken_bis: f64,
    pub aktuell: Weather,
}

impl WeatherModel {
    pub fn new(seed: u32) -> Self {
        Self {
            rng: seed ^ 0x9e37_79b9,
            anomalie: 0.0,
            trocken_bis: 0.0,
            aktuell: Weather::default(),
        }
    }

    /// Mittlere Temperatur im Jahresgang: Frühling/Herbst 10 °C, Sommer 20 °C, Winter 0 °C.
    pub fn mean_temp(year_fraction: f64) -> f64 {
        10.0 + 10.0 * (2.0 * PI * (year_fraction - 0.125)).sin()
    }

    /// Schreibt das Wetter für den Zeitpunkt `t` fort (einmal je Simulationsstunde).
    pub fn update(&mut self, t: f64, cal: &Calendar) -> &Weather {
        let mut rng = Rng::new(self.rng);
        let season = cal.season(t);

        // Trockenzeit nur im Sommer: etwa jeder siebte Sommertag beginnt eine.
        if season != Season::Sommer || t >= self.trocken_bis {
            self.trocken_bis = 0.0;
        }
        if season == Season::Sommer && self.trocken_bis == 0.0 && rng.chance(0.15 / 24.0) {
            self.trocken_bis = t + rng.range(3.0, 6.0) * DAY;
        }
        let drought = self.trocken_bis > t;

        self.anomalie = clamp(self.anomalie * 0.9 + rng.range(-1.5, 1.5), -8.0, 8.0);
        let hod = cal.hod(t);
        let daily = -3.0 * (2.0 * PI * (hod - 3.0) / 24.0).cos();
        let mut temp = Self::mean_temp(cal.year_fraction(t)) + daily + self.anomalie;
        if drought {
            temp += 3.0;
        }

        let (base_wind, weights) = climate(season);
        let prev = self.aktuell.typ;
        let keep = prev != WeatherType::Gewitter && rng.chance(0.7);
        let mut typ = if keep {
            prev
        } else {
            rng.weighted(&weights).unwrap_or(WeatherType::Bewoelkt)
        };
        if drought && typ.is_rain() {
            typ = rng
                .weighted(&[
                    (WeatherType::Klar, 3.0),
                    (WeatherType::Heiter, 3.0),
                    (WeatherType::Bewoelkt, 1.0),
                ])
                .unwrap_or(WeatherType::Klar);
        }
        if typ.is_wet() {
            temp -= 1.5;
        }
        // Niederschlag passend zur Temperatur
        if typ == WeatherType::Schnee && temp > 2.0 {
            typ = WeatherType::Regen;
        } else if matches!(typ, WeatherType::Regen | WeatherType::Niesel) && temp < 0.0 {
            typ = WeatherType::Schnee;
        } else if typ == WeatherType::Gewitter && temp < 12.0 {
            typ = WeatherType::Regen;
        }

        let mut wind = base_wind + rng.range(-6.0, 8.0);
        if typ == WeatherType::Gewitter {
            wind += 15.0;
        }
        let dir = (self.aktuell.wind_richtung + rng.range(-30.0, 30.0)).rem_euclid(360.0);
        self.aktuell = Weather::of(typ, temp, wind.max(0.0), dir, season, drought);
        self.rng = rng.state;
        &self.aktuell
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::HOUR;

    fn cal() -> Calendar {
        Calendar::new(6.0 * HOUR, 80.0 * DAY)
    }

    /// Wetter je Stunde über `days` Tage ab `start_day` (0-basiert)
    fn run(seed: u32, start_day: f64, days: usize) -> Vec<Weather> {
        let c = cal();
        let mut m = WeatherModel::new(seed);
        (0..days * 24)
            .map(|h| m.update(start_day * DAY + h as f64 * HOUR, &c).clone())
            .collect()
    }

    mod update {
        use super::*;

        #[test]
        fn same_seed_gives_same_weather() {
            assert_eq!(run(42, 0.0, 80), run(42, 0.0, 80));
        }

        #[test]
        fn different_seed_gives_different_weather() {
            assert_ne!(run(1, 0.0, 20), run(2, 0.0, 20));
        }

        #[test]
        fn winter_is_colder_than_summer_and_brings_snow() {
            let year = run(7, 0.0, 80);
            let avg = |from: usize, to: usize| {
                year[from * 24..to * 24].iter().map(|w| w.temp).sum::<f64>()
                    / ((to - from) * 24) as f64
            };
            assert!(avg(60, 80) < avg(20, 40) - 10.0);
            assert!(year[60 * 24..].iter().any(|w| w.typ == WeatherType::Schnee));
            assert!(year[60 * 24..].iter().all(|w| w.jahreszeit == "Winter"));
        }

        #[test]
        fn snow_only_when_cold_and_thunder_only_when_warm() {
            for w in run(11, 0.0, 160) {
                if w.typ == WeatherType::Schnee {
                    assert!(w.temp <= 2.0, "Schnee bei {} °C", w.temp);
                }
                if w.typ == WeatherType::Gewitter {
                    assert!(w.temp >= 12.0, "Gewitter bei {} °C", w.temp);
                }
                assert_eq!(w.quelle, "zufall");
            }
        }

        #[test]
        fn drought_happens_only_in_summer_and_stops_rain() {
            let years = run(3, 0.0, 80 * 4);
            assert!(
                years.iter().any(|w| w.trockenzeit),
                "in vier Jahren mindestens eine Trockenzeit"
            );
            for w in &years {
                if w.trockenzeit {
                    assert_eq!(w.jahreszeit, "Sommer");
                    assert!(!w.typ.is_rain());
                }
            }
        }
    }

    mod mean_temp {
        use super::*;

        #[test]
        fn mean_temp_peaks_mid_summer() {
            assert!((WeatherModel::mean_temp(0.375) - 20.0).abs() < 1e-9);
            assert!((WeatherModel::mean_temp(0.875) - 0.0).abs() < 1e-9);
        }

        #[test]
        fn spring_and_autumn_are_mild() {
            assert!((WeatherModel::mean_temp(0.125) - 10.0).abs() < 1e-9);
            assert!((WeatherModel::mean_temp(0.625) - 10.0).abs() < 1e-9);
        }
    }
}
