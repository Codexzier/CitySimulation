//! Zeichnet eine Stadt (Werte links, Karte rechts) oder eine Meldung auf die
//! Zeichenfläche. Nur Rechtecke und Bitmap-Schrift: das kostet auf dem Pi 3 wenige
//! Millisekunden je Bild.

use crate::api::Anzeige;
use crate::canvas::{zu_rgb888, Canvas, Farbe};
use crate::layout::{self, Layout, Rect, LEGENDE, RAND};
use crate::text::{self, kuerzen, latin1, Ton};
use embedded_graphics::mono_font::iso_8859_1::{FONT_10X20, FONT_6X10, FONT_8X13_BOLD};
use embedded_graphics::mono_font::{MonoFont, MonoTextStyle};
use embedded_graphics::prelude::*;
use embedded_graphics::text::{Baseline, Text};

fn schreibe(c: &mut Canvas, s: &str, x: u32, y: u32, font: &MonoFont<'_>, farbe: Farbe) {
    let stil = MonoTextStyle::new(font, zu_rgb888(farbe));
    let _ = Text::with_baseline(s, Point::new(x as i32, y as i32), stil, Baseline::Top).draw(c);
}

fn ton_farbe(t: Ton) -> Farbe {
    match t {
        Ton::Normal => layout::TEXT,
        Ton::Gut => layout::GUT,
        Ton::Warnung => layout::WARNUNG,
        Ton::Kritisch => layout::KRITISCH,
    }
}

/// Ganze Ansicht einer Stadt. `pos` = (Position ab 1, Zahl der Städte).
pub fn zeichne_stadt(c: &mut Canvas, a: &Anzeige, pos: (usize, usize)) -> Layout {
    let l = Layout::new(c.breite, c.hoehe, a.karte.groesse.max(a.karte.raster.len()));
    c.fuellen(layout::HINTERGRUND);
    zeichne_werte(c, &l, a, pos);
    zeichne_karte(c, &l, &a.karte.raster);
    zeichne_legende(c, &l);
    l
}

fn zeichne_werte(c: &mut Canvas, l: &Layout, a: &Anzeige, pos: (usize, usize)) {
    let name = kuerzen(&latin1(&a.stadt), l.name_zeichen());
    schreibe(c, &name, RAND, RAND, &FONT_10X20, layout::TEXT);
    let unter = kuerzen(&latin1(&text::unterzeile(a, pos)), l.klein_zeichen());
    schreibe(c, &unter, RAND, RAND + 22, &FONT_6X10, layout::TEXT_LEISE);
    // Trennlinien unter dem Kopf und neben der Karte
    c.rechteck(
        RAND as i32,
        (layout::KOPF_H - 6) as i32,
        l.text.w - 2 * RAND,
        1,
        layout::TRENNLINIE,
    );
    c.rechteck(
        l.text.rechts() as i32,
        RAND as i32,
        1,
        l.hoehe - 2 * RAND,
        layout::TRENNLINIE,
    );
    for (n, z) in text::zeilen(a, l.wert_zeichen()).iter().enumerate() {
        let y = l.zeile_y(n as u32);
        schreibe(
            c,
            &latin1(z.bezeichnung),
            RAND,
            y,
            &FONT_6X10,
            layout::TEXT_LEISE,
        );
        schreibe(c, &z.wert, RAND, y + 11, &FONT_8X13_BOLD, ton_farbe(z.ton));
    }
}

/// Karte Kachel für Kachel von oben; fehlende Zeilen oder Zeichen bleiben Land.
pub fn zeichne_karte(c: &mut Canvas, l: &Layout, raster: &[String]) {
    if l.kacheln == 0 {
        return;
    }
    let land = layout::farbe_kachel('.');
    let k = l.karte;
    c.rechteck(k.x as i32, k.y as i32, k.w, k.h, land);
    for (j, zeile) in raster.iter().take(l.kacheln).enumerate() {
        for (i, ch) in zeile.chars().take(l.kacheln).enumerate() {
            let f = layout::farbe_kachel(ch);
            if f == land {
                continue;
            }
            let r = l.kachel(i, j);
            c.rechteck(r.x as i32, r.y as i32, r.w, r.h, f);
        }
    }
}

fn zeichne_legende(c: &mut Canvas, l: &Layout) {
    let Rect { x, y, w, .. } = l.legende;
    for (zeile, eintraege) in LEGENDE.iter().enumerate() {
        let mut xx = x;
        let yy = y + zeile as u32 * 13;
        for (ch, name) in eintraege.iter() {
            let breite = 12 + name.chars().count() as u32 * layout::KLEIN_ZEICHEN_B + 8;
            if xx + breite > x + w {
                break;
            }
            c.rechteck(xx as i32, yy as i32 + 1, 8, 8, layout::farbe_kachel(*ch));
            schreibe(
                c,
                &latin1(name),
                xx + 12,
                yy,
                &FONT_6X10,
                layout::TEXT_LEISE,
            );
            xx += breite;
        }
    }
}

/// Meldung statt einer Stadt (keine Verbindung, noch keine Stadt gegründet).
pub fn zeichne_meldung(c: &mut Canvas, titel: &str, zeilen: &[String]) {
    c.fuellen(layout::HINTERGRUND);
    let max_titel = (c.breite.saturating_sub(2 * RAND) / layout::NAME_ZEICHEN_B) as usize;
    let max_zeile = (c.breite.saturating_sub(2 * RAND) / layout::KLEIN_ZEICHEN_B) as usize;
    schreibe(
        c,
        &kuerzen(&latin1(titel), max_titel),
        RAND,
        RAND,
        &FONT_10X20,
        layout::TEXT,
    );
    for (n, z) in zeilen.iter().enumerate() {
        let y = RAND + 34 + n as u32 * 16;
        schreibe(
            c,
            &kuerzen(&latin1(z), max_zeile),
            RAND,
            y,
            &FONT_6X10,
            layout::TEXT_LEISE,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::beispiel;

    fn mitte(r: Rect) -> (u32, u32) {
        (r.x + r.w / 2, r.y + r.h / 2)
    }

    mod zeichne_stadt {
        use super::*;

        #[test]
        fn map_tiles_get_their_colour() {
            let mut c = Canvas::new(480, 320);
            let l = zeichne_stadt(&mut c, &beispiel(), (1, 2));
            // Raster ["SSS", "SWS", "SPS"]
            let (x, y) = mitte(l.kachel(1, 1));
            assert_eq!(c.punkt(x, y), layout::farbe_kachel('W'));
            let (x, y) = mitte(l.kachel(1, 2));
            assert_eq!(c.punkt(x, y), layout::farbe_kachel('P'));
            let (x, y) = mitte(l.kachel(0, 0));
            assert_eq!(c.punkt(x, y), layout::farbe_kachel('S'));
        }

        #[test]
        fn writes_text_in_the_left_column() {
            let mut c = Canvas::new(480, 320);
            let l = zeichne_stadt(&mut c, &beispiel(), (1, 1));
            let text_punkte = (0..l.hoehe)
                .flat_map(|y| (0..l.text.w).map(move |x| (x, y)))
                .filter(|&(x, y)| c.punkt(x, y) == layout::TEXT)
                .count();
            assert!(text_punkte > 500, "{text_punkte} helle Punkte");
            // negative Kasse in Rot
            assert!(c.px.contains(&layout::KRITISCH));
        }

        #[test]
        fn broken_raster_does_not_panic() {
            let mut a = beispiel();
            a.karte.groesse = 5;
            a.karte.raster = vec!["SWWWWWWWWWWWWW".into(), "".into()];
            let mut c = Canvas::new(480, 320);
            let l = zeichne_stadt(&mut c, &a, (1, 1));
            assert_eq!(l.kacheln, 5);
            a.karte.groesse = 0;
            a.karte.raster.clear();
            zeichne_stadt(&mut c, &a, (1, 1));
        }
    }

    mod zeichne_meldung {
        use super::*;

        #[test]
        fn shows_title_and_lines() {
            let mut c = Canvas::new(480, 320);
            zeichne_meldung(&mut c, "Keine Verbindung", &["http://stadt:8080".into()]);
            assert!(c.px.contains(&layout::TEXT));
            assert!(c.px.contains(&layout::TEXT_LEISE));
        }

        #[test]
        fn long_lines_are_cut_inside_the_screen() {
            let mut c = Canvas::new(480, 320);
            zeichne_meldung(&mut c, &"X".repeat(200), &["y".repeat(500)]);
            // rechter Rand bleibt frei
            assert!((0..320).all(|y| c.punkt(479, y) == layout::HINTERGRUND));
        }
    }
}
