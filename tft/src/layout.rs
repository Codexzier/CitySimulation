//! Aufteilung der Zeichenfläche: links die Werte, rechts die Karte mit Legende darunter.
//! Bei 480 × 320 ist die Textspalte 211 Bildpunkte breit, die Karte bis zu 257 × 257.

use crate::canvas::{rgb, Farbe};

/// Abstand zum Rand und zwischen den Bereichen
pub const RAND: u32 = 6;
/// Höhe der Legende unter der Karte (zwei Zeilen)
pub const LEGENDE_H: u32 = 26;
/// Kopf: Stadtname (20 px) und Unterzeile (10 px)
pub const KOPF_H: u32 = 44;
/// Breite eines Zeichens der Wert-Schrift (8 × 13)
pub const WERT_ZEICHEN_B: u32 = 8;
pub const NAME_ZEICHEN_B: u32 = 10;
pub const KLEIN_ZEICHEN_B: u32 = 6;
pub const ZEILEN: u32 = 8;

pub const HINTERGRUND: Farbe = rgb(0x10, 0x14, 0x18);
pub const TRENNLINIE: Farbe = rgb(0x2a, 0x31, 0x38);
pub const TEXT: Farbe = rgb(0xf2, 0xf4, 0xf6);
pub const TEXT_LEISE: Farbe = rgb(0x8a, 0x96, 0xa3);
pub const GUT: Farbe = rgb(0x6c, 0xc9, 0x7a);
pub const WARNUNG: Farbe = rgb(0xf0, 0xb4, 0x3c);
pub const KRITISCH: Farbe = rgb(0xf0, 0x5a, 0x4f);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl Rect {
    pub fn rechts(&self) -> u32 {
        self.x + self.w
    }
    pub fn unten(&self) -> u32 {
        self.y + self.h
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    pub breite: u32,
    pub hoehe: u32,
    /// linke Spalte mit Name und Werten
    pub text: Rect,
    /// quadratische Karte
    pub karte: Rect,
    pub legende: Rect,
    /// Kacheln je Kartenseite
    pub kacheln: usize,
    /// Kanten der Kacheln (Länge `kacheln + 1`), relativ zur linken/oberen Kartenecke
    pub kanten: Vec<u32>,
}

impl Layout {
    pub fn new(breite: u32, hoehe: u32, kacheln: usize) -> Self {
        let text_b = (breite * 44 / 100).clamp(180, breite.saturating_sub(120).max(180));
        let text = Rect {
            x: 0,
            y: 0,
            w: text_b,
            h: hoehe,
        };
        let frei_x = text_b + RAND;
        let frei_b = breite.saturating_sub(frei_x + RAND);
        let frei_h = hoehe.saturating_sub(LEGENDE_H + 2 * RAND);
        let seite = frei_b.min(frei_h);
        let karte = Rect {
            x: frei_x + (frei_b - seite) / 2,
            y: RAND + (frei_h - seite) / 2,
            w: seite,
            h: seite,
        };
        let legende = Rect {
            x: frei_x,
            y: hoehe.saturating_sub(LEGENDE_H),
            w: frei_b,
            h: LEGENDE_H,
        };
        Self {
            breite,
            hoehe,
            text,
            karte,
            legende,
            kacheln,
            kanten: kanten(seite, kacheln),
        }
    }

    /// Bildpunkte der Kachel (i, j) als Rechteck auf der Zeichenfläche.
    pub fn kachel(&self, i: usize, j: usize) -> Rect {
        let (x0, x1) = (self.kanten[i], self.kanten[i + 1]);
        let (y0, y1) = (self.kanten[j], self.kanten[j + 1]);
        Rect {
            x: self.karte.x + x0,
            y: self.karte.y + y0,
            w: x1 - x0,
            h: y1 - y0,
        }
    }

    /// Oberkante der Zeile `n` (0–7) unter dem Kopf.
    pub fn zeile_y(&self, n: u32) -> u32 {
        KOPF_H + n * self.zeilen_h()
    }

    pub fn zeilen_h(&self) -> u32 {
        self.hoehe.saturating_sub(KOPF_H + RAND) / ZEILEN
    }

    /// So viele Zeichen der Wert-Schrift passen in die Textspalte.
    pub fn wert_zeichen(&self) -> usize {
        (self.text.w.saturating_sub(2 * RAND) / WERT_ZEICHEN_B) as usize
    }

    pub fn name_zeichen(&self) -> usize {
        (self.text.w.saturating_sub(2 * RAND) / NAME_ZEICHEN_B) as usize
    }

    pub fn klein_zeichen(&self) -> usize {
        (self.text.w.saturating_sub(2 * RAND) / KLEIN_ZEICHEN_B) as usize
    }
}

/// Kachelkanten bei `seite` Bildpunkten für `n` Kacheln: gleichmäßig verteilt, damit
/// auch große Karten die ganze Fläche füllen (Kacheln abwechselnd 2 und 3 Punkte breit).
pub fn kanten(seite: u32, n: usize) -> Vec<u32> {
    if n == 0 {
        return vec![0];
    }
    (0..=n as u64)
        .map(|i| (i * seite as u64 / n as u64) as u32)
        .collect()
}

/// Farbe einer Kachel nach dem Zeichen im Raster von `/anzeige`.
pub fn farbe_kachel(c: char) -> Farbe {
    match c {
        'S' => rgb(0x5c, 0x62, 0x6a), // Straße
        'B' => rgb(0x2b, 0x3a, 0x2d), // freies Grundstück
        'P' => rgb(0x3f, 0x8f, 0x4a), // Park
        'G' => rgb(0x9a, 0x7b, 0x55), // Gleis
        'H' => rgb(0xe8, 0xc5, 0x7a), // Bahnhof, Haltestelle
        'W' => rgb(0xe0, 0x8a, 0x5c), // Wohnen
        'I' => rgb(0x9c, 0x8f, 0xb8), // Industrie
        'V' => rgb(0x5f, 0xb0, 0xd6), // Versorgung
        'O' => rgb(0xf2, 0xd8, 0x5e), // Öffentlich
        _ => rgb(0x1a, 0x24, 0x1c),   // Land
    }
}

/// Einträge der Legende (Zeichen, Name) in zwei Zeilen.
pub const LEGENDE: [&[(char, &str)]; 2] = [
    &[('W', "Wohnen"), ('I', "Industrie"), ('V', "Versorgung")],
    &[
        ('O', "Öffentlich"),
        ('P', "Park"),
        ('S', "Straße"),
        ('G', "Bahn"),
    ],
];

#[cfg(test)]
mod tests {
    use super::*;

    mod new {
        use super::*;

        #[test]
        fn map_is_square_right_of_the_text_and_inside_the_screen() {
            for (b, h, n) in [
                (480, 320, 59),
                (480, 320, 89),
                (480, 320, 39),
                (800, 480, 59),
            ] {
                let l = Layout::new(b, h, n);
                assert_eq!(l.karte.w, l.karte.h);
                assert!(l.karte.x >= l.text.rechts() + RAND, "{b}x{h}");
                assert!(l.karte.rechts() <= b - RAND + 1);
                assert!(l.karte.unten() <= l.legende.y, "Karte über der Legende");
                assert!(l.legende.unten() <= h);
            }
        }

        #[test]
        fn tft_size_gives_a_large_map_and_24_value_characters() {
            let l = Layout::new(480, 320, 59);
            assert_eq!(l.text.w, 211);
            assert_eq!(l.karte.w, 257);
            assert_eq!(l.wert_zeichen(), 24);
            assert_eq!(l.name_zeichen(), 19);
        }

        #[test]
        fn rows_fit_below_the_head() {
            let l = Layout::new(480, 320, 59);
            assert_eq!(l.zeile_y(0), KOPF_H);
            assert!(l.zeilen_h() >= 26, "Bezeichnung und Wert passen");
            assert!(l.zeile_y(ZEILEN) <= 320);
        }
    }

    mod kanten {
        use super::*;

        #[test]
        fn cover_the_whole_side_evenly() {
            let k = kanten(257, 89);
            assert_eq!(k.len(), 90);
            assert_eq!((k[0], k[89]), (0, 257));
            assert!(k.windows(2).all(|w| (2..=3).contains(&(w[1] - w[0]))));
        }

        #[test]
        fn empty_map_has_one_edge() {
            assert_eq!(kanten(100, 0), vec![0]);
            assert_eq!(kanten(10, 5), vec![0, 2, 4, 6, 8, 10]);
        }
    }

    mod kachel {
        use super::*;

        #[test]
        fn first_and_last_tile_touch_the_map_corners() {
            let l = Layout::new(480, 320, 59);
            let a = l.kachel(0, 0);
            assert_eq!((a.x, a.y), (l.karte.x, l.karte.y));
            let z = l.kachel(58, 58);
            assert_eq!((z.rechts(), z.unten()), (l.karte.rechts(), l.karte.unten()));
        }

        #[test]
        fn neighbours_do_not_overlap() {
            let l = Layout::new(480, 320, 59);
            let a = l.kachel(3, 7);
            let b = l.kachel(4, 7);
            assert_eq!(a.rechts(), b.x);
            assert_eq!(a.y, b.y);
        }
    }

    mod farbe_kachel {
        use super::*;

        #[test]
        fn building_kinds_have_their_own_colours() {
            let f: Vec<Farbe> = "WIVOPSG".chars().map(farbe_kachel).collect();
            let mut u = f.clone();
            u.sort_unstable();
            u.dedup();
            assert_eq!(u.len(), f.len());
        }

        #[test]
        fn unknown_characters_are_land() {
            assert_eq!(farbe_kachel('.'), farbe_kachel('x'));
            assert_ne!(farbe_kachel('.'), HINTERGRUND);
        }
    }
}
