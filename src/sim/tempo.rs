//! Test-Tempo: beschleunigt die laufende Simulation zusätzlich zu `ZEITRAFFER`
//! in den Stufen x1, x10, x50 und x100 (Schalter unten rechts in der Ansicht).
//!
//! Der Schalter ist nur für Tests der einzelnen Stadt gedacht. Sobald die
//! Einrichtungsseite mit mehreren Städten kommt (Baustein B8), wird er mit
//! `TEST_TEMPO=aus` abgestellt. Die Stufe wird nicht gespeichert: nach einem
//! Neustart läuft die Stadt wieder mit x1.

use super::model::Event;
use super::Simulation;
use serde::Serialize;

/// Wählbare Stufen des Test-Tempos.
pub const STUFEN: [u32; 4] = [1, 10, 50, 100];

/// Stand des Schalters für Browser und API.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct TempoView {
    /// Schalter ist eingeschaltet (`TEST_TEMPO=an`)
    pub erlaubt: bool,
    /// gewählte Stufe
    pub faktor: u32,
    pub stufen: [u32; 4],
    /// Simulationsmillisekunden je echter Millisekunde (`ZEITRAFFER` × Stufe)
    pub rate: f64,
}

impl Simulation {
    /// Simulationsmillisekunden je echter Millisekunde.
    pub fn rate(&self) -> f64 {
        self.cfg.zeitraffer * f64::from(self.tempo)
    }

    pub fn tempo_view(&self) -> TempoView {
        TempoView {
            erlaubt: self.cfg.test_tempo,
            faktor: self.tempo,
            stufen: STUFEN,
            rate: self.rate(),
        }
    }

    /// Stellt das Test-Tempo um und meldet es allen Browsern.
    pub fn set_tempo(&mut self, faktor: u32) -> Result<(), String> {
        if !self.cfg.test_tempo {
            return Err("Das Test-Tempo ist abgeschaltet (TEST_TEMPO=aus)".into());
        }
        if !STUFEN.contains(&faktor) {
            return Err("Erlaubt sind die Stufen 1, 10, 50 und 100".into());
        }
        if self.tempo == faktor {
            return Ok(());
        }
        self.tempo = faktor;
        (self.log)(&format!("[sim] Test-Tempo x{faktor}"));
        let tempo = self.tempo_view();
        self.emit(Event::Tempo { tempo });
        self.announce(if faktor == 1 {
            "Test-Tempo aus: die Stadt läuft wieder normal".into()
        } else {
            format!("Test-Tempo: die Stadt läuft {faktor}-mal so schnell")
        });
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

    mod set_tempo {
        use super::*;

        #[test]
        fn accepts_each_step_and_tells_the_browsers() {
            let mut s = sim(1);
            s.outbox.clear();
            for f in [10, 100, 1] {
                s.set_tempo(f).unwrap();
                assert_eq!(s.tempo, f);
            }
            assert_eq!(tempo_events(&s), vec![10, 100, 1]);
            assert!(s.news.iter().any(|n| n.text.contains("100-mal")));
        }

        #[test]
        fn rejects_other_steps_and_keeps_the_current_one() {
            let mut s = sim(1);
            s.set_tempo(10).unwrap();
            s.outbox.clear();
            assert!(s.set_tempo(1000).is_err());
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
}
