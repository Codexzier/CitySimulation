//! Test-Tempo: beschleunigt die laufende Simulation zusätzlich zu `ZEITRAFFER`
//! in den Stufen x1 bis x100.000 (Schalter unten rechts in der Ansicht).
//!
//! Ab einer Rate von 5.000 werden keine Bewegungen mehr an die Browser geschickt:
//! ein Weg dauert dann nur Millisekunden, die Datenmenge würde Pi, WLAN und Browser
//! überlasten. Wie schnell die Stadt wirklich läuft, begrenzt der Takt über das
//! CPU-Budget (`server::ticker`).
//!
//! Der Schalter ist nur für Tests der einzelnen Stadt gedacht. Sobald die
//! Einrichtungsseite mit mehreren Städten kommt (Baustein B8), wird er mit
//! `TEST_TEMPO=aus` abgestellt. Die Stufe wird nicht gespeichert: nach einem
//! Neustart läuft die Stadt wieder mit x1.

use super::model::{Event, Kat};
use super::Simulation;
use serde::Serialize;

/// Wählbare Stufen des Test-Tempos.
pub const STUFEN: [u32; 7] = [1, 10, 50, 100, 1_000, 10_000, 100_000];

/// Ab dieser Rate (Simulationsmillisekunden je echter Millisekunde) keine Figuren mehr.
pub const FIGUREN_BIS_RATE: f64 = 5_000.0;

/// Ab dieser Rate steht das Licht fest auf `FESTE_STUNDE` (Rückfrage R26): der Wechsel
/// von Tag und Nacht wäre nur noch ein Flackern.
pub const FESTES_LICHT_AB_RATE: f64 = 5_000.0;
/// Uhrzeit des festen Lichts: 9 Uhr morgens (Vorgabe für den Schnelldurchlauf).
pub const FESTE_STUNDE: f64 = 9.0;

/// Ganze Zahl mit Tausenderpunkten (10000 → "10.000").
pub fn tausender(n: u32) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(c);
    }
    out
}

/// Stand des Schalters für Browser und API.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct TempoView {
    /// Schalter ist eingeschaltet (`TEST_TEMPO=an`)
    pub erlaubt: bool,
    /// gewählte Stufe
    pub faktor: u32,
    pub stufen: [u32; 7],
    /// Simulationsmillisekunden je echter Millisekunde (`ZEITRAFFER` × Stufe)
    pub rate: f64,
    /// Bewegungen werden an die Browser geschickt
    pub figuren: bool,
}

impl Simulation {
    /// Feste Stunde für das Licht: im Schnelldurchlauf (Tagesschritt) und ab einer
    /// Rate von 5.000; sonst folgt das Licht der Simulationszeit.
    pub fn feste_tageszeit(&self) -> Option<f64> {
        (self.tagesschritt || self.rate() >= FESTES_LICHT_AB_RATE).then_some(FESTE_STUNDE)
    }

    /// Uhr für Browser und API; mit festem Licht immer 9:00 Uhr und nie Nacht.
    pub fn clock_info(&self) -> super::calendar::ClockInfo {
        let mut c = self.cal.clock_info(self.sim_ms);
        if let Some(h) = self.feste_tageszeit() {
            c.uhr = format!("{:02}:00", h as u32);
            c.nacht = false;
            c.tageszeit = Some(h);
        }
        if self.tagesschritt {
            c.schnelldurchlauf = true;
            let tage = (self.cfg.jahr_ms / crate::config::DAY).round().max(1.0) as i64;
            c.jahrestag = Some((c.tag - 1).rem_euclid(tage) + 1);
        }
        c
    }

    /// Simulationsmillisekunden je echter Millisekunde.
    pub fn rate(&self) -> f64 {
        self.cfg.zeitraffer * f64::from(self.tempo)
    }

    /// Bewegungen und Gedankenblasen gehen an die Browser (unterhalb `FIGUREN_BIS_RATE`).
    pub fn figuren_sichtbar(&self) -> bool {
        self.rate() < FIGUREN_BIS_RATE
    }

    pub fn tempo_view(&self) -> TempoView {
        TempoView {
            erlaubt: self.cfg.test_tempo,
            faktor: self.tempo,
            stufen: STUFEN,
            rate: self.rate(),
            figuren: self.figuren_sichtbar(),
        }
    }

    /// Stellt das Test-Tempo um und meldet es allen Browsern.
    pub fn set_tempo(&mut self, faktor: u32) -> Result<(), String> {
        if !self.cfg.test_tempo {
            return Err("Das Test-Tempo ist abgeschaltet (TEST_TEMPO=aus)".into());
        }
        if !STUFEN.contains(&faktor) {
            return Err("Erlaubt sind die Stufen 1, 10, 50, 100, 1000, 10000 und 100000".into());
        }
        if self.tempo == faktor {
            return Ok(());
        }
        let figuren_vorher = self.figuren_sichtbar();
        self.tempo = faktor;
        (self.log)(&format!("[sim] Test-Tempo x{faktor}"));
        let tempo = self.tempo_view();
        let figuren = tempo.figuren;
        self.emit(Event::Tempo { tempo });
        if figuren != figuren_vorher {
            // wieder sichtbar: alle gerade laufenden Wege neu schicken
            let agents = if figuren {
                self.visible.values().cloned().collect()
            } else {
                Vec::new()
            };
            self.emit(Event::Figuren {
                an: figuren,
                agents,
            });
        }
        self.announce(
            Kat::Stadt,
            match (faktor, figuren) {
                (1, _) => "Test-Tempo aus: die Stadt läuft wieder normal".into(),
                (_, true) => format!(
                    "Test-Tempo: die Stadt läuft {}-mal so schnell",
                    tausender(faktor)
                ),
                (_, false) => format!(
                    "Test-Tempo: die Stadt läuft bis zu {}-mal so schnell, Figuren ausgeblendet",
                    tausender(faktor)
                ),
            },
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::testutil::sim;

    fn tempo_events(s: &Simulation) -> Vec<u32> {
        s.outbox
            .iter()
            .filter_map(|e| match e {
                Event::Tempo { tempo } => Some(tempo.faktor),
                _ => None,
            })
            .collect()
    }

    mod rate {
        use super::*;

        #[test]
        fn starts_at_the_configured_time_lapse() {
            let mut s = sim(1);
            s.cfg.zeitraffer = 2.5;
            assert_eq!(s.tempo, 1);
            assert_eq!(s.rate(), 2.5);
        }

        #[test]
        fn multiplies_time_lapse_with_the_chosen_step() {
            let mut s = sim(1);
            s.cfg.zeitraffer = 2.0;
            s.set_tempo(50).unwrap();
            assert_eq!(s.rate(), 100.0);
            assert_eq!(s.tempo_view().rate, 100.0);
        }
    }

    mod tausender {
        use super::*;

        #[test]
        fn groups_thousands_with_dots() {
            assert_eq!(tausender(100_000), "100.000");
            assert_eq!(tausender(1_000), "1.000");
        }

        #[test]
        fn leaves_small_numbers_alone() {
            assert_eq!(tausender(100), "100");
            assert_eq!(tausender(1), "1");
        }
    }

    mod figuren_sichtbar {
        use super::*;

        fn figuren_events(s: &Simulation) -> Vec<(bool, usize)> {
            s.outbox
                .iter()
                .filter_map(|e| match e {
                    Event::Figuren { an, agents } => Some((*an, agents.len())),
                    _ => None,
                })
                .collect()
        }

        #[test]
        fn figures_stay_up_to_one_thousand() {
            let mut s = sim(1);
            s.set_tempo(1_000).unwrap();
            assert!(s.figuren_sichtbar());
            assert!(figuren_events(&s).is_empty());
        }

        #[test]
        fn figures_hide_from_ten_thousand_and_return_with_current_trips() {
            let mut s = sim(1);
            // eine Stunde rechnen, damit Wege unterwegs sind
            for _ in 0..240 {
                s.step(15_000.0);
            }
            s.outbox.clear();
            s.set_tempo(10_000).unwrap();
            assert!(!s.figuren_sichtbar());
            assert!(!s.tempo_view().figuren);
            assert_eq!(figuren_events(&s), vec![(false, 0)]);
            s.outbox.clear();
            s.set_tempo(100).unwrap();
            assert_eq!(figuren_events(&s), vec![(true, s.visible.len())]);
        }

        #[test]
        fn time_lapse_counts_too() {
            let mut s = sim(1);
            s.cfg.zeitraffer = 100.0;
            s.set_tempo(50).unwrap();
            assert!(!s.figuren_sichtbar(), "100 × 50 = 5.000");
        }
    }

    mod set_tempo {
        use super::*;

        #[test]
        fn accepts_each_step_and_tells_the_browsers() {
            let mut s = sim(1);
            s.outbox.clear();
            for f in [10, 100, 100_000, 1] {
                s.set_tempo(f).unwrap();
                assert_eq!(s.tempo, f);
            }
            assert_eq!(tempo_events(&s), vec![10, 100, 100_000, 1]);
            assert!(s.news.iter().any(|n| n.text.contains(" 100-mal")));
            assert!(s.news.iter().any(|n| n.text.contains("100.000-mal")));
        }

        #[test]
        fn rejects_other_steps_and_keeps_the_current_one() {
            let mut s = sim(1);
            s.set_tempo(10).unwrap();
            s.outbox.clear();
            assert!(s.set_tempo(1_000_000).is_err());
            assert!(s.set_tempo(500).is_err());
            assert!(s.set_tempo(0).is_err());
            assert_eq!(s.tempo, 10);
            assert!(tempo_events(&s).is_empty());
        }

        #[test]
        fn is_refused_when_switched_off() {
            let mut s = sim(1);
            s.cfg.test_tempo = false;
            let err = s.set_tempo(10).unwrap_err();
            assert!(err.contains("abgeschaltet"));
            assert_eq!(s.rate(), s.cfg.zeitraffer);
            assert!(!s.tempo_view().erlaubt);
        }

        #[test]
        fn same_step_again_sends_nothing() {
            let mut s = sim(1);
            s.set_tempo(50).unwrap();
            s.outbox.clear();
            s.set_tempo(50).unwrap();
            assert!(tempo_events(&s).is_empty());
        }
    }

    mod clock_info {
        use super::*;
        use crate::config::HOUR;

        #[test]
        fn follows_the_simulated_time_normally() {
            let mut s = sim(1);
            // 6:00 Uhr zum Start, ein Zyklus = 2 x TAG_NACHT_WECHSEL
            s.sim_ms = s.cycle_ms * 0.75;
            let c = s.clock_info();
            assert_eq!(c.uhr, "00:00");
            assert!(c.nacht);
            assert_eq!(c.tageszeit, None);
            assert!(!c.schnelldurchlauf);
        }

        #[test]
        fn day_steps_show_nine_in_the_morning_and_the_day_of_the_year() {
            let mut s = sim(1);
            s.tagesschritt = true;
            s.sim_ms = 85.0 * 24.0 * HOUR + s.cycle_ms * 0.75;
            let c = s.clock_info();
            assert_eq!(c.uhr, "09:00");
            assert!(!c.nacht);
            assert_eq!(c.tageszeit, Some(9.0));
            assert!(c.schnelldurchlauf);
            assert_eq!(c.jahrestag, Some(6), "Tag 86 ist Tag 6 im zweiten Jahr");
        }

        #[test]
        fn a_very_high_test_tempo_fixes_the_light_too() {
            let mut s = sim(1);
            s.sim_ms = s.cycle_ms * 0.75;
            s.set_tempo(10_000).unwrap();
            assert!(s.rate() >= FESTES_LICHT_AB_RATE);
            let c = s.clock_info();
            assert_eq!(c.uhr, "09:00");
            assert!(!c.nacht);
            assert!(!c.schnelldurchlauf, "nur das Licht, kein Schnelldurchlauf");
        }
    }
}
