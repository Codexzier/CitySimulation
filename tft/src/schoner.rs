//! Bildschirmschoner: die Karte einer Stadt vergrößert über den ganzen Bildschirm, die
//! Kamera fährt langsam auf einer Schleifenbahn darüber. Gezeichnet werden nur die
//! sichtbaren Kacheln (bei 16 Punkten je Kachel etwa 30 × 20), das kostet auf dem Pi 3
//! wenige Millisekunden je Bild.

use crate::api::Anzeige;
use crate::canvas::{rgb, zu_rgb888, Canvas, Farbe};
use crate::layout::{self, RAND};
use crate::text::{kuerzen, latin1, tausender};
use embedded_graphics::mono_font::iso_8859_1::FONT_8X13_BOLD;
use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Circle, PrimitiveStyle};
use embedded_graphics::text::{Baseline, Text};
use std::f64::consts::{PI, TAU};

/// höchste Geschwindigkeit der Kamera in Bildpunkten je Sekunde
pub const TEMPO: f64 = 10.0;
/// eine Runde auf einer Achse dauert mindestens so lange (Sekunden)
pub const MIN_RUNDE: f64 = 60.0;
/// Verhältnis der Rundenzeiten von y zu x: keine einfache Zahl, damit sich die Bahn
/// kaum wiederholt
const VERHAELTNIS_Y: f64 = 1.37;

/// außerhalb der Karte (nur bei kleinen Karten sichtbar)
pub const AUSSEN: Farbe = rgb(0x0b, 0x0f, 0x12);
const MARKIERUNG: Farbe = rgb(0xc8, 0xcc, 0xd0);
const SCHIENE: Farbe = rgb(0x3a, 0x34, 0x30);
const BAUM: Farbe = rgb(0x2a, 0x6a, 0x34);
const BAUM_LICHT: Farbe = rgb(0x4e, 0xa0, 0x58);

/// Lage einer Achse: linke bzw. obere Kante des Ausschnitts in Kartenpunkten, `t`
/// Sekunden nach dem Beginn. Ist die Karte kleiner als der Bildschirm, steht sie mittig.
pub fn achse(karte: u32, sicht: u32, t: f64, phase: f64, faktor: f64) -> i32 {
    if karte <= sicht {
        return -(((sicht - karte) / 2) as i32);
    }
    let weg = (karte - sicht) as f64;
    // Kosinus: höchstes Tempo = π · weg / runde; die Runde ist so lang, dass es
    // höchstens TEMPO ist
    let runde = (PI * weg / TEMPO).max(MIN_RUNDE) * faktor;
    let w = TAU * t / runde + phase;
    (weg * (1.0 - w.cos()) / 2.0).round() as i32
}

/// Ausschnitt (linke obere Ecke) für eine quadratische Karte mit `karte` Bildpunkten je
/// Seite. Jede Stadt beginnt an einer anderen Stelle.
pub fn kamera(karte: u32, sicht: (u32, u32), t: f64, id: u32) -> (i32, i32) {
    let p = id as f64;
    (
        achse(karte, sicht.0, t, p * 1.7, 1.0),
        achse(karte, sicht.1, t, p * 0.9 + 0.5, VERHAELTNIS_Y),
    )
}

/// Seitenlänge der Karte in Kacheln.
pub fn kacheln(a: &Anzeige) -> usize {
    a.karte.groesse.max(a.karte.raster.len())
}

/// Farbe mit `faktor` aufhellen (> 1) oder abdunkeln (< 1).
pub fn tonen(f: Farbe, faktor: f32) -> Farbe {
    let k = |v: u32| ((v & 0xff) as f32 * faktor).round().clamp(0.0, 255.0) as u8;
    rgb(k(f >> 16), k(f >> 8), k(f))
}

/// fester Zufallswert je Kachel (für Bäume und Grasflecken)
fn streuung(i: i32, j: i32) -> u32 {
    let mut h = (i as u32).wrapping_mul(0x9e37_79b1) ^ (j as u32).wrapping_mul(0x85eb_ca77);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^ (h >> 12)
}

struct Raster<'a> {
    zeilen: Vec<&'a [u8]>,
}

impl Raster<'_> {
    fn at(&self, i: i32, j: i32) -> u8 {
        if i < 0 || j < 0 {
            return b'.';
        }
        self.zeilen
            .get(j as usize)
            .and_then(|z| z.get(i as usize))
            .copied()
            .unwrap_or(b'.')
    }
}

/// Ein Bild des Bildschirmschoners: Karte ab `kamera` (linke obere Ecke in
/// Kartenpunkten), `zoom` Bildpunkte je Kachel, unten links Stadtname und Einwohner.
pub fn zeichne(c: &mut Canvas, a: &Anzeige, zoom: u32, kamera: (i32, i32)) {
    let n = kacheln(a) as i32;
    let z = zoom.max(1) as i32;
    let (kx, ky) = kamera;
    c.fuellen(AUSSEN);
    let seite = (n * z) as u32;
    c.rechteck(-kx, -ky, seite, seite, layout::farbe_kachel('.'));
    let r = Raster {
        zeilen: a.karte.raster.iter().map(|s| s.as_bytes()).collect(),
    };
    let (b, h) = (c.breite as i32, c.hoehe as i32);
    let i0 = (kx.max(0) / z).min(n);
    let i1 = ((kx + b + z - 1).max(0) / z).min(n);
    let j0 = (ky.max(0) / z).min(n);
    let j1 = ((ky + h + z - 1).max(0) / z).min(n);
    for j in j0..j1 {
        for i in i0..i1 {
            kachel(c, &r, i, j, i * z - kx, j * z - ky, z);
        }
    }
    beschriftung(c, a);
}

fn rechteck(c: &mut Canvas, x: i32, y: i32, w: i32, h: i32, f: Farbe) {
    if w > 0 && h > 0 {
        c.rechteck(x, y, w as u32, h as u32, f);
    }
}

fn kachel(c: &mut Canvas, r: &Raster, i: i32, j: i32, x: i32, y: i32, z: i32) {
    let ch = r.at(i, j);
    let basis = layout::farbe_kachel(ch as char);
    let s = streuung(i, j);
    match ch {
        b'S' => {
            rechteck(c, x, y, z, z, basis);
            let waagrecht = r.at(i - 1, j) == b'S' || r.at(i + 1, j) == b'S';
            let senkrecht = r.at(i, j - 1) == b'S' || r.at(i, j + 1) == b'S';
            // Mittellinie nur auf geraden Stücken, nicht auf Kreuzungen
            if z >= 8 && waagrecht != senkrecht {
                if waagrecht {
                    rechteck(c, x + z / 4, y + z / 2, z / 2, 1, MARKIERUNG);
                } else {
                    rechteck(c, x + z / 2, y + z / 4, 1, z / 2, MARKIERUNG);
                }
            }
        }
        b'G' => {
            rechteck(c, x, y, z, z, basis);
            let gleis = |ch: u8| ch == b'G' || ch == b'H';
            let waagrecht = gleis(r.at(i - 1, j)) || gleis(r.at(i + 1, j));
            let schwelle = tonen(basis, 0.75);
            let d = (z / 16).max(1);
            for k in (1..z).step_by(4) {
                if waagrecht {
                    rechteck(c, x + k, y + z / 5, d, z - 2 * (z / 5), schwelle);
                } else {
                    rechteck(c, x + z / 5, y + k, z - 2 * (z / 5), d, schwelle);
                }
            }
            for a in [z * 3 / 10, z * 7 / 10 - d] {
                if waagrecht {
                    rechteck(c, x, y + a, z, d, SCHIENE);
                } else {
                    rechteck(c, x + a, y, d, z, SCHIENE);
                }
            }
        }
        b'P' => {
            rechteck(c, x, y, z, z, basis);
            if z >= 6 {
                for k in 0..2 {
                    let w = (s >> (k * 8)) as i32;
                    let d = (z * 2 / 5).max(3);
                    let px = x + (w & 0xff) % (z - d + 1);
                    let py = y + ((w >> 4) & 0xff) % (z - d + 1);
                    baum(c, px, py, d);
                }
            }
        }
        b'B' => {
            rechteck(c, x, y, z, z, tonen(basis, 0.8));
            rechteck(c, x + 1, y + 1, z - 2, z - 2, basis);
        }
        b'W' | b'I' | b'V' | b'O' | b'H' => gebaeude(c, r, i, j, x, y, z, ch, basis),
        _ => {
            // Land mit ein paar helleren Flecken
            if s.is_multiple_of(3) && z >= 8 {
                let d = (z / 8).max(1);
                let px = x + ((s >> 8) as i32 & 0xff) % (z - d);
                let py = y + ((s >> 16) as i32 & 0xff) % (z - d);
                rechteck(c, px, py, d, d, tonen(basis, 1.35));
            }
        }
    }
}

fn baum(c: &mut Canvas, x: i32, y: i32, d: i32) {
    let _ = Circle::new(Point::new(x, y), d as u32)
        .into_styled(PrimitiveStyle::with_fill(zu_rgb888(BAUM)))
        .draw(c);
    let l = (d / 3).max(1);
    let _ = Circle::new(Point::new(x + d / 4, y + d / 4), l as u32)
        .into_styled(PrimitiveStyle::with_fill(zu_rgb888(BAUM_LICHT)))
        .draw(c);
}

#[allow(clippy::too_many_arguments)]
fn gebaeude(c: &mut Canvas, r: &Raster, i: i32, j: i32, x: i32, y: i32, z: i32, ch: u8, f: Farbe) {
    rechteck(c, x, y, z, z, f);
    let q = z / 4;
    match ch {
        // Dach mit hellerem First
        b'W' if z >= 8 => rechteck(c, x + q, y + q, z - 2 * q, z - 2 * q, tonen(f, 1.12)),
        // Hallendach mit Streifen
        b'I' if z >= 8 => {
            for k in [z / 3, z * 2 / 3] {
                rechteck(c, x + 2, y + k, z - 4, 1, tonen(f, 0.75));
            }
        }
        // Tank
        b'V' if z >= 8 => rechteck(c, x + q, y + q, z - 2 * q, z - 2 * q, tonen(f, 0.8)),
        // Platz
        b'O' if z >= 8 => rechteck(
            c,
            x + z / 3,
            y + z / 3,
            z - 2 * (z / 3),
            z - 2 * (z / 3),
            tonen(f, 1.1),
        ),
        _ => {}
    }
    // Rand: kräftig zu anderen Flächen, fein zwischen gleichen Gebäuden
    let rand = (z / 12).max(1);
    let kraeftig = tonen(f, 0.6);
    let fein = tonen(f, 0.85);
    let links = r.at(i - 1, j) == ch;
    let rechts = r.at(i + 1, j) == ch;
    let oben = r.at(i, j - 1) == ch;
    let unten = r.at(i, j + 1) == ch;
    if !links {
        rechteck(c, x, y, rand, z, kraeftig);
    }
    if !oben {
        rechteck(c, x, y, z, rand, kraeftig);
    }
    if rechts {
        rechteck(c, x + z - 1, y, 1, z, fein);
    } else {
        rechteck(c, x + z - rand, y, rand, z, kraeftig);
    }
    if unten {
        rechteck(c, x, y + z - 1, z, 1, fein);
    } else {
        rechteck(c, x, y + z - rand, z, rand, kraeftig);
    }
}

/// Unten links: Stadtname und Einwohner auf dunklem Grund.
fn beschriftung(c: &mut Canvas, a: &Anzeige) {
    const ZEICHEN_B: u32 = 8;
    const POLSTER: u32 = 6;
    let max = (c.breite.saturating_sub(2 * RAND + 2 * POLSTER) / ZEICHEN_B) as usize;
    let text = format!("{} · {} Einwohner", a.stadt, tausender(a.einwohner as i64));
    let text = kuerzen(&latin1(&text), max);
    let w = text.chars().count() as u32 * ZEICHEN_B + 2 * POLSTER;
    let h = 13 + 2 * 4;
    let y = c.hoehe.saturating_sub(RAND + h);
    c.rechteck(RAND as i32, y as i32, w, h, layout::HINTERGRUND);
    let stil = MonoTextStyle::new(&FONT_8X13_BOLD, zu_rgb888(layout::TEXT));
    let _ = Text::with_baseline(
        &text,
        Point::new((RAND + POLSTER) as i32, (y + 4) as i32),
        stil,
        Baseline::Top,
    )
    .draw(c);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::beispiel;

    mod achse {
        use super::*;

        #[test]
        fn stays_inside_the_map_and_moves_slowly() {
            let (karte, sicht) = (59 * 16, 480);
            let weg = (karte - sicht) as i32;
            let mut alt = achse(karte, sicht, 0.0, 0.0, 1.0);
            assert_eq!(alt, 0, "Beginn an der Kante");
            for n in 1..=6000 {
                let t = n as f64 * 0.1;
                let x = achse(karte, sicht, t, 0.0, 1.0);
                assert!((0..=weg).contains(&x), "t={t}: {x}");
                assert!((x - alt).abs() <= 2, "höchstens 10 px/s (+ Rundung)");
                alt = x;
            }
        }

        #[test]
        fn small_map_is_centred_and_still() {
            for t in [0.0, 17.0, 300.0] {
                assert_eq!(achse(48, 480, t, 1.0, 1.0), -216);
            }
        }

        #[test]
        fn reaches_the_far_edge_after_half_a_round() {
            // weg 100 → Runde min. 60 s; nach 30 s ganz drüben
            assert_eq!(achse(580, 480, 30.0, 0.0, 1.0), 100);
            assert_eq!(achse(580, 480, 60.0, 0.0, 1.0), 0);
        }
    }

    mod kamera {
        use super::*;

        #[test]
        fn cities_start_at_different_places() {
            let a = kamera(944, (480, 320), 0.0, 1);
            let b = kamera(944, (480, 320), 0.0, 2);
            assert_ne!(a, b);
        }

        #[test]
        fn x_and_y_follow_different_rounds() {
            // nach einer x-Runde ist x wieder am Anfang, y nicht
            let weg_x = 944.0 - 480.0;
            let runde = (PI * weg_x / TEMPO).max(MIN_RUNDE);
            let a = kamera(944, (480, 320), 0.0, 3);
            let b = kamera(944, (480, 320), runde, 3);
            assert!((a.0 - b.0).abs() <= 1);
            assert_ne!(a.1, b.1);
        }
    }

    mod tonen {
        use super::*;

        #[test]
        fn darkens_and_brightens_each_channel() {
            assert_eq!(tonen(rgb(100, 50, 200), 0.5), rgb(50, 25, 100));
            assert_eq!(tonen(rgb(200, 10, 0), 1.5), rgb(255, 15, 0));
        }

        #[test]
        fn factor_one_keeps_the_colour() {
            assert_eq!(tonen(0x123456, 1.0), 0x123456);
        }
    }

    mod zeichne {
        use super::*;

        #[test]
        fn small_map_sits_in_the_middle_with_its_tiles() {
            // Beispiel: 3 × 3 Kacheln ["SSS", "SWS", "SPS"]
            let a = beispiel();
            let mut c = Canvas::new(480, 320);
            let k = kamera(3 * 16, (480, 320), 5.0, a.id);
            assert_eq!(k, (-216, -136));
            zeichne(&mut c, &a, 16, k);
            assert_eq!(c.punkt(5, 5), AUSSEN);
            // Wohnhaus (1, 1): innen neben dem Rand die Grundfarbe
            assert_eq!(
                c.punkt(216 + 16 + 2, 136 + 16 + 2),
                layout::farbe_kachel('W')
            );
            // Straße (0, 0)
            assert_eq!(c.punkt(216 + 1, 136 + 1), layout::farbe_kachel('S'));
            // Park (1, 2): Grün oder Baum
            let p = c.punkt(216 + 16 + 1, 136 + 32 + 15);
            assert!([layout::farbe_kachel('P'), BAUM, BAUM_LICHT].contains(&p));
        }

        #[test]
        fn large_map_shows_only_the_part_under_the_camera() {
            let mut a = beispiel();
            let mut raster = vec!["W".repeat(100); 100];
            raster[50].replace_range(50..51, "V");
            a.karte.raster = raster;
            a.karte.groesse = 100;
            let mut c = Canvas::new(480, 320);
            zeichne(&mut c, &a, 16, (50 * 16, 50 * 16));
            assert_eq!(c.punkt(3, 3), layout::farbe_kachel('V'));
            assert_eq!(c.punkt(16 + 2, 2), layout::farbe_kachel('W'));
            assert!(!c.px.contains(&AUSSEN), "Karte füllt alles");
        }

        #[test]
        fn any_zoom_and_camera_stays_inside_the_canvas() {
            let mut a = beispiel();
            let zeichen = "SWIVOHPGB.";
            a.karte.raster = (0..37)
                .map(|j| {
                    (0..37)
                        .map(|i| zeichen.as_bytes()[(i * 7 + j * 3) % zeichen.len()] as char)
                        .collect()
                })
                .collect();
            a.karte.groesse = 37;
            for zoom in [4, 7, 16, 33, 48] {
                for (b, h) in [(480, 320), (320, 240)] {
                    let mut c = Canvas::new(b, h);
                    let seite = 37 * zoom;
                    for t in [0.0, 13.3, 77.7, 500.0] {
                        let k = kamera(seite, (b, h), t, 5);
                        zeichne(&mut c, &a, zoom, k);
                    }
                    for k in [(-50, -50), (seite as i32, 0), (0, seite as i32 + 9)] {
                        zeichne(&mut c, &a, zoom, k);
                    }
                }
            }
        }

        #[test]
        fn names_the_city_bottom_left() {
            let a = beispiel();
            let mut c = Canvas::new(480, 320);
            zeichne(&mut c, &a, 16, (0, 0));
            let unten_links = (300..314).any(|y| (6..200).any(|x| c.punkt(x, y) == layout::TEXT));
            assert!(unten_links);
            assert_eq!(c.punkt(RAND + 1, 320 - RAND - 2), layout::HINTERGRUND);
        }
    }
}
