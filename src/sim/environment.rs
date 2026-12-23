//! Umwelt: Schadstoffe von Verkehr, Industrie und Heizungen, Ausbreitung und Luftqualität.

use super::model::*;
use super::tech::Ziel;
use super::Simulation;
use crate::config::HOUR;
use crate::util::{clamp, round};
use serde::Serialize;

/// Schadstoffmenge je Zelle, bei der die Luftqualität auf 37 % fällt
const P0: f64 = 40.0;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct AirQuality {
    pub index: f64,
    pub text: &'static str,
}

impl Simulation {
    pub(crate) fn cell_of(&self, k: usize) -> usize {
        let s = self.world.size;
        ((k / s) / 5) * self.cells + (k % s) / 5
    }

    pub(crate) fn add_pollution(&mut self, k: usize, kg: f64) {
        let c = self.cell_of(k);
        self.pollution[c] += kg as f32;
        self.emission_window += kg;
        self.day_acc.emission_kg += kg;
    }

    /// Luftqualität 0–100 an einer Kachel (ohne Kachel 100). Stadtbegrünung und
    /// Bio-Kunst senken die wirksame Belastung um je 5 %.
    pub fn aqi_at(&self, k: Option<usize>) -> f64 {
        match k {
            None => 100.0,
            Some(k) => {
                let p = f64::from(self.pollution[self.cell_of(k)])
                    * (1.0 - self.effect(Ziel::Luft)).max(0.1);
                100.0 * (-p / P0).exp()
            }
        }
    }

    /// Emissionsfaktor einer Fabrik nach Forschung (Dampfmaschine +10 %, Filter −20 %,
    /// Bio-Fertigung im Chemiepark −25 %, Erneuerbare Energie beim Kraftwerk −30 % …).
    pub fn emission_factor(&self, b: &Building) -> f64 {
        let mut f = 1.0 + self.effect(Ziel::FabrikEmission);
        if b.branche.as_deref() == Some("Chemie") {
            f *= 1.0 + self.effect(Ziel::ChemieEmission);
        }
        if b.key == super::supply::POWER_PLANT {
            f *= 1.0 + self.effect(Ziel::KraftwerkEmission);
        }
        // Wirtschaftssystem: Kapitalismus ohne Regulierung, Bedarfsbau sparsam
        (f * self.system_emission_factor()).max(0.05)
    }

    pub(crate) fn environment(&mut self, dt_sim: f64) {
        let dt_h = dt_sim / HOUR;
        if dt_h <= 0.0 {
            return;
        }
        let w = self.weather.aktuell.clone();
        // Industrie und Heizungen
        let heat = clamp((18.0 - w.temp) / 10.0, 0.15, 2.5);
        let mut sources: Vec<(usize, f64)> = Vec::new();
        for b in self.buildings.values() {
            let front = self.world.plots[b.plot].front;
            if b.kind == BuildingKind::Industrie {
                if !b.arbeiter.is_empty() {
                    let kg = (2.0 + 1.2 * f64::from(b.anwesend)) * self.emission_factor(b);
                    sources.push((front, kg * dt_h));
                }
            } else {
                // im Tagesschritt sind alle zu Hause gemeldet: erwarteter Anteil statt Zählung
                let home = if self.tagesschritt {
                    b.bewohner.len() as f64 * self.zuhause_anteil
                } else {
                    b.bewohner
                        .iter()
                        .filter(|id| {
                            self.residents
                                .get(id)
                                .map(|r| r.ort == Ort::Home)
                                .unwrap_or(false)
                        })
                        .count() as f64
                };
                if home > 0.0 {
                    sources.push((front, home * 0.08 * heat * dt_h));
                }
            }
        }
        for (k, kg) in sources {
            self.add_pollution(k, kg);
        }
        // Ausbreitung und Abbau (Wind und Regen reinigen die Luft)
        let wet = if w.typ.is_wet() { 0.5 } else { 0.0 };
        let lambda = 0.25 + 0.035 * w.wind + wet;
        // lange Schritte (Tagesschritt: eine Stunde) in Teilschritte zerlegen, damit sich
        // der Rauch so weit ausbreitet wie in vielen kurzen Schritten
        let teile = (dt_h * 2.0 / 0.18).ceil().max(1.0);
        let dt_teil = dt_h / teile;
        let decay = (-lambda * dt_teil).exp() as f32;
        let a = clamp(dt_teil * 2.0, 0.0, 0.18) as f32;
        let n = self.cells;
        for _ in 0..teile as usize {
            let p = &self.pollution;
            let mut next = vec![0f32; p.len()];
            for j in 0..n {
                for i in 0..n {
                    let c = j * n + i;
                    let mut sum = 0.0;
                    if i > 0 {
                        sum += p[c - 1];
                    }
                    if i < n - 1 {
                        sum += p[c + 1];
                    }
                    if j > 0 {
                        sum += p[c - n];
                    }
                    if j < n - 1 {
                        sum += p[c + n];
                    }
                    next[c] = (p[c] * (1.0 - 4.0 * a) + a * sum) * decay;
                }
            }
            self.pollution = next;
        }
        // Emissionsrate (kg/h) gleitend mitteln
        let rate = self.emission_window / dt_h;
        let k = clamp(dt_h, 0.002, 1.0);
        self.emission_rate += (rate - self.emission_rate) * k;
        self.emission_window = 0.0;
    }

    pub fn air_quality(&self) -> AirQuality {
        let (mut sum, mut n) = (0.0, 0usize);
        for b in self.buildings.values() {
            if b.kind != BuildingKind::Wohnen || b.bewohner.is_empty() {
                continue;
            }
            sum += self.aqi_at(Some(self.world.plots[b.plot].front)) * b.bewohner.len() as f64;
            n += b.bewohner.len();
        }
        let index = if n > 0 { sum / n as f64 } else { 100.0 };
        let text = if index >= 80.0 {
            "sehr gut"
        } else if index >= 60.0 {
            "gut"
        } else if index >= 40.0 {
            "mäßig"
        } else if index >= 20.0 {
            "schlecht"
        } else {
            "sehr schlecht"
        };
        AirQuality {
            index: round(index),
            text,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::config::HOUR;
    use crate::sim::testutil::sim;

    mod pollution {
        use super::*;

        #[test]
        fn emission_lowers_air_quality_locally() {
            let mut s = sim(9);
            let k = s.world.plots[0].front;
            let before = s.aqi_at(Some(k));
            s.add_pollution(k, 100.0);
            assert!(s.aqi_at(Some(k)) < before * 0.2);
            assert_eq!(s.aqi_at(None), 100.0);
        }

        #[test]
        fn pollution_spreads_and_decays_over_time() {
            let mut s = sim(9);
            for v in s.pollution.iter_mut() {
                *v = 0.0;
            }
            let k = s.world.plots[0].front;
            let c = s.cell_of(k);
            s.pollution[c] = 100.0;
            let total0: f32 = s.pollution.iter().sum();
            s.buildings.clear();
            s.environment(HOUR);
            let total1: f32 = s.pollution.iter().sum();
            assert!(total1 < total0, "Abbau");
            assert!(s.pollution[c] < 100.0);
            assert!(
                s.pollution.iter().filter(|v| **v > 0.0).count() > 1,
                "Ausbreitung"
            );
        }
    }

    mod air_quality {
        use super::*;

        #[test]
        fn clean_city_has_very_good_air() {
            let mut s = sim(9);
            for v in s.pollution.iter_mut() {
                *v = 0.0;
            }
            let a = s.air_quality();
            assert_eq!((a.index, a.text), (100.0, "sehr gut"));
        }

        #[test]
        fn heavy_pollution_gives_bad_text() {
            let mut s = sim(9);
            for v in s.pollution.iter_mut() {
                *v = 200.0;
            }
            assert_eq!(s.air_quality().text, "sehr schlecht");
        }
    }

    mod emission_factor {
        use crate::sim::model::BuildingKind;
        use crate::sim::testutil::{learn, sim};

        #[test]
        fn filters_and_steam_engine_add_up() {
            let mut s = sim(31);
            let id = s
                .buildings
                .values()
                .find(|b| b.kind == BuildingKind::Industrie)
                .unwrap()
                .id;
            assert_eq!(s.emission_factor(&s.buildings[&id]), 1.0);
            learn(&mut s, &["T1", "U3"]);
            assert!((s.emission_factor(&s.buildings[&id]) - 0.9).abs() < 1e-9);
        }

        #[test]
        fn renewable_energy_only_cleans_power_plants() {
            let mut s = sim(31);
            learn(&mut s, &["U4"]);
            let plant = s
                .buildings
                .values()
                .find(|b| b.key == "fabrik_energie")
                .unwrap();
            assert!((s.emission_factor(plant) - 0.7).abs() < 1e-9);
            let other = s
                .buildings
                .values()
                .find(|b| b.kind == BuildingKind::Industrie && b.key != "fabrik_energie")
                .unwrap();
            assert_eq!(s.emission_factor(other), 1.0);
        }
    }

    mod aqi_at {
        use crate::sim::testutil::{learn, sim};

        #[test]
        fn greening_improves_air_at_the_same_pollution() {
            let mut s = sim(32);
            s.pollution[0] = 40.0;
            let k = Some(0);
            let before = s.aqi_at(k);
            learn(
                &mut s,
                &[
                    "K1", "U1", "M1", "U2", "U3", "T1", "T2", "T3", "T4", "T5", "U4", "I1", "I2",
                    "U5",
                ],
            );
            assert!(s.aqi_at(k) > before);
        }

        #[test]
        fn no_tile_means_clean_air() {
            let s = sim(32);
            assert_eq!(s.aqi_at(None), 100.0);
        }
    }
}
