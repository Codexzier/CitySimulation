//! Kleiner deterministischer Zufallsgenerator (mulberry32), Zustand speicherbar.
//! Liefert dieselben Zahlen wie die bisherige JavaScript-Fassung.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rng {
    pub state: u32,
}

impl Rng {
    pub fn new(seed: u32) -> Self {
        Self { state: seed }
    }

    /// Gleichverteilte Zahl in [0, 1).
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> f64 {
        self.state = self.state.wrapping_add(0x6d2b_79f5);
        let mut t = self.state;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        f64::from(t ^ (t >> 14)) / 4_294_967_296.0
    }

    pub fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.next()
    }

    /// Ganze Zahl in [a, b] (beide Grenzen eingeschlossen).
    pub fn int(&mut self, a: i64, b: i64) -> i64 {
        self.range(a as f64, (b + 1) as f64).floor() as i64
    }

    pub fn index(&mut self, len: usize) -> usize {
        ((self.next() * len as f64).floor() as usize).min(len.saturating_sub(1))
    }

    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.index(items.len())]
    }

    pub fn chance(&mut self, p: f64) -> bool {
        self.next() < p
    }

    /// Gewichtete Auswahl: `items` = [(wert, gewicht), ...]. Ohne positives Gewicht `None`.
    pub fn weighted<T: Clone>(&mut self, items: &[(T, f64)]) -> Option<T> {
        let sum: f64 = items.iter().map(|(_, w)| w.max(0.0)).sum();
        if sum <= 0.0 {
            return None;
        }
        let mut r = self.next() * sum;
        for (v, w) in items {
            r -= w.max(0.0);
            if r <= 0.0 {
                return Some(v.clone());
            }
        }
        items.last().map(|(v, _)| v.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    mod next {
        use super::*;

        #[test]
        fn next_seed1_matches_javascript_sequence() {
            let mut r = Rng::new(1);
            let expected = [
                0.6270739405881613,
                0.002735721180215478,
                0.5274470399599522,
                0.9810509674716741,
                0.9683778982143849,
            ];
            for e in expected {
                assert_eq!(r.next(), e);
            }
            assert_eq!(r.state, 567_894_474);
        }

        #[test]
        fn next_always_in_unit_interval() {
            let mut r = Rng::new(u32::MAX);
            for _ in 0..10_000 {
                let v = r.next();
                assert!((0.0..1.0).contains(&v));
            }
        }
    }

    mod helpers {
        use super::*;

        #[test]
        fn int_range_chance_match_javascript() {
            let mut r = Rng::new(0x5bd1_e995 ^ 42);
            assert_eq!(r.next(), 0.8452568033244461);
            assert_eq!(r.int(0, 5), 0);
            assert_eq!(r.range(2.0, 3.0), 2.2201247685588896);
            assert!(!r.chance(0.5));
            assert_eq!(r.state, 276_812_179);
        }

        #[test]
        fn int_stays_within_bounds() {
            let mut r = Rng::new(9);
            for _ in 0..1000 {
                let v = r.int(6, 11);
                assert!((6..=11).contains(&v));
            }
        }
    }

    mod weighted {
        use super::*;

        #[test]
        fn weighted_without_positive_weight_returns_none() {
            let mut r = Rng::new(3);
            assert_eq!(r.weighted(&[("a", 0.0), ("b", -1.0)]), None);
            assert_eq!(r.weighted::<&str>(&[]), None);
        }

        #[test]
        fn weighted_never_picks_zero_weight() {
            let mut r = Rng::new(5);
            for _ in 0..500 {
                assert_eq!(r.weighted(&[("a", 0.0), ("b", 2.0)]), Some("b"));
            }
        }
    }
}
