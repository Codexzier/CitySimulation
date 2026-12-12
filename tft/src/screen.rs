//! Zeitschalter des Bildschirms: Beim Start und nach jedem Tipp ist der Bildschirm an,
//! nach der eingestellten Dauer (Standard 2 Stunden) geht er aus.

use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct Bildschirm {
    /// an bis zu diesem Zeitpunkt; `None` = aus
    an_bis: Option<Instant>,
    dauer: Duration,
    /// Dauer 0 oder kein Touch: nie abschalten (sonst ließe er sich nicht mehr wecken)
    immer_an: bool,
}

impl Bildschirm {
    pub fn new(dauer: Duration, touch_vorhanden: bool, now: Instant) -> Self {
        Self {
            an_bis: Some(now + dauer),
            dauer,
            immer_an: dauer.is_zero() || !touch_vorhanden,
        }
    }

    pub fn ist_an(&self) -> bool {
        self.an_bis.is_some()
    }

    pub fn immer_an(&self) -> bool {
        self.immer_an
    }

    /// Tipp auf den Bildschirm: an für die volle Dauer. `true`, wenn er vorher aus war
    /// (dann muss er eingeschaltet und neu gezeichnet werden).
    pub fn tipp(&mut self, now: Instant) -> bool {
        let war_aus = self.an_bis.is_none();
        self.an_bis = Some(now + self.dauer);
        war_aus
    }

    /// Prüft die Zeit. `true`, wenn der Bildschirm genau jetzt ausgehen soll.
    pub fn pruefen(&mut self, now: Instant) -> bool {
        match self.an_bis {
            Some(bis) if !self.immer_an && now >= bis => {
                self.an_bis = None;
                true
            }
            _ => false,
        }
    }

    /// Wann der Bildschirm ausgeht (`None`, solange er aus ist oder immer an bleibt).
    pub fn frist(&self) -> Option<Instant> {
        if self.immer_an {
            None
        } else {
            self.an_bis
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ZWEI_STUNDEN: Duration = Duration::from_secs(2 * 3600);

    mod pruefen {
        use super::*;

        #[test]
        fn switches_off_after_two_hours() {
            let t = Instant::now();
            let mut b = Bildschirm::new(ZWEI_STUNDEN, true, t);
            assert!(b.ist_an());
            assert!(!b.pruefen(t + ZWEI_STUNDEN - Duration::from_secs(1)));
            assert!(b.pruefen(t + ZWEI_STUNDEN));
            assert!(!b.ist_an());
            assert!(!b.pruefen(t + 2 * ZWEI_STUNDEN), "nur einmal ausschalten");
        }

        #[test]
        fn stays_on_without_touch_or_with_zero_duration() {
            let t = Instant::now();
            let mut ohne_touch = Bildschirm::new(ZWEI_STUNDEN, false, t);
            assert!(!ohne_touch.pruefen(t + 10 * ZWEI_STUNDEN));
            assert!(ohne_touch.ist_an() && ohne_touch.immer_an());
            let mut null = Bildschirm::new(Duration::ZERO, true, t);
            assert!(!null.pruefen(t + ZWEI_STUNDEN));
            assert_eq!(null.frist(), None);
        }
    }

    mod tipp {
        use super::*;

        #[test]
        fn wakes_the_screen_for_two_hours() {
            let t = Instant::now();
            let mut b = Bildschirm::new(ZWEI_STUNDEN, true, t);
            b.pruefen(t + ZWEI_STUNDEN);
            let spaeter = t + 3 * ZWEI_STUNDEN;
            assert!(b.tipp(spaeter), "war aus");
            assert!(b.ist_an());
            assert_eq!(b.frist(), Some(spaeter + ZWEI_STUNDEN));
        }

        #[test]
        fn tap_while_on_restarts_the_time() {
            let t = Instant::now();
            let mut b = Bildschirm::new(ZWEI_STUNDEN, true, t);
            let halb = t + ZWEI_STUNDEN / 2;
            assert!(!b.tipp(halb), "war schon an");
            assert!(!b.pruefen(t + ZWEI_STUNDEN));
            assert!(b.pruefen(halb + ZWEI_STUNDEN));
        }
    }

    mod frist {
        use super::*;

        #[test]
        fn is_start_plus_duration() {
            let t = Instant::now();
            let b = Bildschirm::new(ZWEI_STUNDEN, true, t);
            assert_eq!(b.frist(), Some(t + ZWEI_STUNDEN));
        }

        #[test]
        fn is_none_while_off() {
            let t = Instant::now();
            let mut b = Bildschirm::new(ZWEI_STUNDEN, true, t);
            b.pruefen(t + ZWEI_STUNDEN);
            assert_eq!(b.frist(), None);
        }
    }
}
