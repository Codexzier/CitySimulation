//! Hilfsfunktionen: Zufall, Heap, Rundung, kompakte Zahlen im JSON.

pub mod heap;
pub mod rng;

use serde::Serializer;

/// Rundet wie `Math.round` in JavaScript (x,5 immer nach oben).
pub fn round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// Auf zwei Nachkommastellen runden.
pub fn r2(v: f64) -> f64 {
    round(v * 100.0) / 100.0
}

/// Auf eine Nachkommastelle runden.
pub fn r1(v: f64) -> f64 {
    round(v * 10.0) / 10.0
}

pub fn clamp(v: f64, a: f64, b: f64) -> f64 {
    v.min(b).max(a)
}

/// Schreibt ganzzahlige Werte ohne „.0“ (spart Bytes im Live-Datenstrom).
pub fn ser_num<S: Serializer>(v: &f64, s: S) -> Result<S::Ok, S::Error> {
    if v.fract() == 0.0 && v.abs() < 9.0e15 {
        s.serialize_i64(*v as i64)
    } else {
        s.serialize_f64(*v)
    }
}

pub fn ser_nums<S: Serializer>(v: &[f64], s: S) -> Result<S::Ok, S::Error> {
    use serde::ser::SerializeSeq;
    let mut seq = s.serialize_seq(Some(v.len()))?;
    for x in v {
        seq.serialize_element(&Num(*x))?;
    }
    seq.end()
}

pub fn ser_num_opt<S: Serializer>(v: &Option<f64>, s: S) -> Result<S::Ok, S::Error> {
    match v {
        Some(x) => ser_num(x, s),
        None => s.serialize_none(),
    }
}

/// Zahl, die ganzzahlig ohne Nachkommastellen geschrieben wird.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Num(pub f64);

impl serde::Serialize for Num {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        ser_num(&self.0, s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    mod round_fn {
        use super::*;

        #[test]
        fn round_half_goes_up_like_javascript() {
            assert_eq!(round(2.5), 3.0);
            assert_eq!(round(-2.5), -2.0);
            assert_eq!(round(-2.6), -3.0);
        }

        #[test]
        fn r2_keeps_two_decimals() {
            assert_eq!(r2(1.23456), 1.23);
            assert_eq!(r2(-0.005), 0.0);
        }
    }

    mod ser {
        use super::*;

        #[test]
        fn num_writes_integers_without_fraction() {
            assert_eq!(serde_json::to_string(&Num(3.0)).unwrap(), "3");
            assert_eq!(serde_json::to_string(&Num(-12.0)).unwrap(), "-12");
        }

        #[test]
        fn num_keeps_fractions() {
            assert_eq!(serde_json::to_string(&Num(1.25)).unwrap(), "1.25");
        }
    }
}
