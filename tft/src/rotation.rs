//! Stadtwechsel: nach jeder Wechselzeit kommt die nächste Stadt (nach Nummer, am Ende
//! wieder die erste). Neue Städte kommen in die Runde, verschwundene fallen heraus.

use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct Rotation {
    ids: Vec<u32>,
    aktuell: Option<u32>,
    faellig: Instant,
    intervall: Duration,
}

/// Nächste Nummer nach `aktuell` in `ids` (aufsteigend sortiert), am Ende wieder vorn.
/// Ist `aktuell` nicht mehr dabei, kommt die nächstgrößere.
pub fn naechste(ids: &[u32], aktuell: Option<u32>) -> Option<u32> {
    let erste = *ids.first()?;
    match aktuell {
        None => Some(erste),
        Some(a) => Some(ids.iter().copied().find(|&i| i > a).unwrap_or(erste)),
    }
}

impl Rotation {
    pub fn new(intervall: Duration, now: Instant) -> Self {
        Self {
            ids: Vec::new(),
            aktuell: None,
            faellig: now + intervall,
            intervall,
        }
    }

    /// Neue Liste der laufenden Städte. Ist die angezeigte Stadt weg, kommt sofort die
    /// nächste (die Wechselzeit beginnt dann neu).
    pub fn setze_liste(&mut self, mut ids: Vec<u32>, now: Instant) {
        ids.sort_unstable();
        ids.dedup();
        self.ids = ids;
        match self.aktuell {
            Some(a) if self.ids.contains(&a) => {}
            alt => {
                self.aktuell = match alt {
                    // die nächstgrößere, sonst die erste
                    Some(a) => naechste(&self.ids, Some(a)),
                    None => self.ids.first().copied(),
                };
                self.faellig = now + self.intervall;
            }
        }
    }

    pub fn aktuell(&self) -> Option<u32> {
        self.aktuell
    }

    /// Zeitpunkt des nächsten Wechsels.
    pub fn faellig(&self) -> Instant {
        self.faellig
    }

    pub fn ist_faellig(&self, now: Instant) -> bool {
        now >= self.faellig
    }

    /// Zur nächsten Stadt; bei nur einer Stadt bleibt sie stehen.
    pub fn weiter(&mut self, now: Instant) -> Option<u32> {
        self.aktuell = naechste(&self.ids, self.aktuell);
        self.faellig = now + self.intervall;
        self.aktuell
    }

    /// Wechselzeit neu beginnen (z. B. nach dem Einschalten des Bildschirms).
    pub fn neu_starten(&mut self, now: Instant) {
        self.faellig = now + self.intervall;
    }

    /// Position der angezeigten Stadt (ab 1) und Zahl der Städte.
    pub fn position(&self) -> (usize, usize) {
        let pos = self
            .aktuell
            .and_then(|a| self.ids.iter().position(|&i| i == a))
            .map_or(0, |p| p + 1);
        (pos, self.ids.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: Duration = Duration::from_secs(60);

    mod naechste {
        use super::*;

        #[test]
        fn goes_round_in_order() {
            let ids = [1, 2, 5];
            assert_eq!(naechste(&ids, None), Some(1));
            assert_eq!(naechste(&ids, Some(1)), Some(2));
            assert_eq!(naechste(&ids, Some(2)), Some(5));
            assert_eq!(naechste(&ids, Some(5)), Some(1));
        }

        #[test]
        fn vanished_city_moves_to_the_next_larger_one() {
            assert_eq!(naechste(&[1, 4], Some(2)), Some(4));
            assert_eq!(naechste(&[1, 4], Some(9)), Some(1));
        }

        #[test]
        fn no_cities_give_none() {
            assert_eq!(naechste(&[], Some(1)), None);
            assert_eq!(naechste(&[], None), None);
        }
    }

    mod setze_liste {
        use super::*;

        #[test]
        fn first_list_shows_the_first_city() {
            let t = Instant::now();
            let mut r = Rotation::new(MIN, t);
            r.setze_liste(vec![3, 1, 2], t);
            assert_eq!(r.aktuell(), Some(1));
            assert_eq!(r.position(), (1, 3));
        }

        #[test]
        fn shown_city_stays_and_keeps_its_time() {
            let t = Instant::now();
            let mut r = Rotation::new(MIN, t);
            r.setze_liste(vec![1, 2], t);
            r.weiter(t);
            let frist = r.faellig();
            r.setze_liste(vec![1, 2, 3], t + Duration::from_secs(30));
            assert_eq!(r.aktuell(), Some(2));
            assert_eq!(r.faellig(), frist);
            assert_eq!(r.position(), (2, 3));
        }

        #[test]
        fn vanished_city_is_replaced_at_once() {
            let t = Instant::now();
            let mut r = Rotation::new(MIN, t);
            r.setze_liste(vec![1, 2, 3], t);
            r.weiter(t);
            r.setze_liste(vec![1, 3], t + Duration::from_secs(10));
            assert_eq!(r.aktuell(), Some(3));
            assert_eq!(r.faellig(), t + Duration::from_secs(70));
        }

        #[test]
        fn empty_list_shows_nothing() {
            let t = Instant::now();
            let mut r = Rotation::new(MIN, t);
            r.setze_liste(vec![1], t);
            r.setze_liste(vec![], t);
            assert_eq!(r.aktuell(), None);
            assert_eq!(r.position(), (0, 0));
        }
    }

    mod weiter {
        use super::*;

        #[test]
        fn switches_every_interval() {
            let t = Instant::now();
            let mut r = Rotation::new(MIN, t);
            r.setze_liste(vec![1, 2], t);
            assert!(!r.ist_faellig(t + Duration::from_secs(59)));
            assert!(r.ist_faellig(t + MIN));
            assert_eq!(r.weiter(t + MIN), Some(2));
            assert_eq!(r.faellig(), t + 2 * MIN);
            assert_eq!(r.weiter(t + 2 * MIN), Some(1));
        }

        #[test]
        fn single_city_stays() {
            let t = Instant::now();
            let mut r = Rotation::new(MIN, t);
            r.setze_liste(vec![7], t);
            assert_eq!(r.weiter(t + MIN), Some(7));
            assert_eq!(r.position(), (1, 1));
        }
    }

    mod neu_starten {
        use super::*;

        #[test]
        fn starts_the_interval_again() {
            let t = Instant::now();
            let mut r = Rotation::new(MIN, t);
            r.neu_starten(t + Duration::from_secs(500));
            assert_eq!(r.faellig(), t + Duration::from_secs(560));
            assert!(!r.ist_faellig(t + Duration::from_secs(559)));
        }

        #[test]
        fn keeps_the_shown_city() {
            let t = Instant::now();
            let mut r = Rotation::new(MIN, t);
            r.setze_liste(vec![1, 2], t);
            r.weiter(t);
            r.neu_starten(t);
            assert_eq!(r.aktuell(), Some(2));
        }
    }
}
