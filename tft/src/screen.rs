//! Zeitschalter für Standby und Bildschirmschoner: Nach der eingestellten Zeit ohne
//! Berührung ruht die Anzeige, ein Tipp weckt sie wieder. Die Zeit und ob überhaupt
//! geruht wird, kommen von der Einrichtungsseite und können sich jederzeit ändern.

use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct Bildschirm {
    /// letzter Tipp (oder Start)
    letzte_beruehrung: Instant,
    dauer: Duration,
    /// Einstellung: nach der Wartezeit ruhen
    aktiv: bool,
    /// ohne Touch nie ruhen, sonst ließe sich die Anzeige nicht mehr wecken
    touch: bool,
    ruht: bool,
}

impl Bildschirm {
    pub fn new(aktiv: bool, dauer: Duration, touch_vorhanden: bool, now: Instant) -> Self {
        Self {
            letzte_beruehrung: now,
            dauer,
            aktiv,
            touch: touch_vorhanden,
            ruht: false,
        }
    }

    pub fn ruht(&self) -> bool {
        self.ruht
    }

    /// Kann die Anzeige mit der aktuellen Einstellung überhaupt ruhen?
    pub fn kann_ruhen(&self) -> bool {
        self.aktiv && self.touch && !self.dauer.is_zero()
    }

    /// Tipp auf den Bildschirm: Wartezeit beginnt neu. `true`, wenn die Anzeige geruht
    /// hat (dann muss sie aufwachen und neu gezeichnet werden).
    pub fn tipp(&mut self, now: Instant) -> bool {
        let war_in_ruhe = self.ruht;
        self.ruht = false;
        self.letzte_beruehrung = now;
        war_in_ruhe
    }

    /// Prüft die Zeit. `true`, wenn die Anzeige genau jetzt ruhen soll.
    pub fn pruefen(&mut self, now: Instant) -> bool {
        match self.frist() {
            Some(ab) if now >= ab => {
                self.ruht = true;
                true
            }
            _ => false,
        }
    }

    /// Wann die Ruhe beginnt (`None`, solange sie schon ruht oder nie ruhen kann).
    pub fn frist(&self) -> Option<Instant> {
        if self.ruht || !self.kann_ruhen() {
            None
        } else {
            Some(self.letzte_beruehrung + self.dauer)
        }
    }

    /// Neue Einstellung. `true`, wenn die Anzeige deshalb aufwachen muss (Ruhe wurde
    /// ausgeschaltet). Die Wartezeit zählt weiter ab der letzten Berührung.
    pub fn einstellen(&mut self, aktiv: bool, dauer: Duration, now: Instant) -> bool {
        self.aktiv = aktiv;
        self.dauer = dauer;
        if self.ruht && !self.kann_ruhen() {
            self.ruht = false;
            self.letzte_beruehrung = now;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ZWEI_STUNDEN: Duration = Duration::from_secs(2 * 3600);
    const MINUTE: Duration = Duration::from_secs(60);

    mod pruefen {
        use super::*;

        #[test]
        fn rests_after_two_hours_once() {
            let t = Instant::now();
            let mut b = Bildschirm::new(true, ZWEI_STUNDEN, true, t);
            assert!(!b.ruht());
            assert!(!b.pruefen(t + ZWEI_STUNDEN - Duration::from_secs(1)));
            assert!(b.pruefen(t + ZWEI_STUNDEN));
            assert!(b.ruht());
            assert!(!b.pruefen(t + 2 * ZWEI_STUNDEN), "nur einmal");
        }

        #[test]
        fn never_rests_without_touch_when_switched_off_or_with_zero_time() {
            let t = Instant::now();
            let spaeter = t + 10 * ZWEI_STUNDEN;
            let mut ohne_touch = Bildschirm::new(true, ZWEI_STUNDEN, false, t);
            assert!(!ohne_touch.pruefen(spaeter));
            let mut aus = Bildschirm::new(false, ZWEI_STUNDEN, true, t);
            assert!(!aus.pruefen(spaeter));
            let mut null = Bildschirm::new(true, Duration::ZERO, true, t);
            assert!(!null.pruefen(spaeter));
            assert!(!ohne_touch.kann_ruhen() && !aus.kann_ruhen() && !null.kann_ruhen());
        }
    }

    mod tipp {
        use super::*;

        #[test]
        fn wakes_and_starts_the_waiting_time_again() {
            let t = Instant::now();
            let mut b = Bildschirm::new(true, ZWEI_STUNDEN, true, t);
            b.pruefen(t + ZWEI_STUNDEN);
            let spaeter = t + 3 * ZWEI_STUNDEN;
            assert!(b.tipp(spaeter), "hat geruht");
            assert!(!b.ruht());
            assert_eq!(b.frist(), Some(spaeter + ZWEI_STUNDEN));
        }

        #[test]
        fn tap_while_awake_restarts_the_time() {
            let t = Instant::now();
            let mut b = Bildschirm::new(true, ZWEI_STUNDEN, true, t);
            let halb = t + ZWEI_STUNDEN / 2;
            assert!(!b.tipp(halb), "war wach");
            assert!(!b.pruefen(t + ZWEI_STUNDEN));
            assert!(b.pruefen(halb + ZWEI_STUNDEN));
        }
    }

    mod frist {
        use super::*;

        #[test]
        fn is_last_touch_plus_waiting_time() {
            let t = Instant::now();
            let b = Bildschirm::new(true, ZWEI_STUNDEN, true, t);
            assert_eq!(b.frist(), Some(t + ZWEI_STUNDEN));
        }

        #[test]
        fn is_none_while_resting_or_switched_off() {
            let t = Instant::now();
            let mut b = Bildschirm::new(true, ZWEI_STUNDEN, true, t);
            b.pruefen(t + ZWEI_STUNDEN);
            assert_eq!(b.frist(), None);
            let aus = Bildschirm::new(false, ZWEI_STUNDEN, true, t);
            assert_eq!(aus.frist(), None);
        }
    }

    mod einstellen {
        use super::*;

        #[test]
        fn shorter_time_counts_from_the_last_touch() {
            let t = Instant::now();
            let mut b = Bildschirm::new(true, ZWEI_STUNDEN, true, t);
            assert!(!b.einstellen(true, MINUTE, t + 10 * MINUTE));
            assert_eq!(b.frist(), Some(t + MINUTE), "schon vorbei");
            assert!(b.pruefen(t + 10 * MINUTE));
        }

        #[test]
        fn switching_off_wakes_a_resting_screen() {
            let t = Instant::now();
            let mut b = Bildschirm::new(true, MINUTE, true, t);
            b.pruefen(t + MINUTE);
            assert!(b.einstellen(false, MINUTE, t + 5 * MINUTE));
            assert!(!b.ruht());
            assert!(!b.pruefen(t + 100 * MINUTE));
            assert!(
                !b.einstellen(true, MINUTE, t + 100 * MINUTE),
                "wach bleibt wach"
            );
        }
    }
}
