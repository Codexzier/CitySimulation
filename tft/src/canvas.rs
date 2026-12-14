//! Zeichenfläche im Arbeitsspeicher (0x00RRGGBB je Bildpunkt). Erst das fertige Bild
//! geht in den Framebuffer, so flackert nichts.

use embedded_graphics::pixelcolor::{Rgb888, RgbColor};
use embedded_graphics::prelude::{DrawTarget, OriginDimensions, Pixel, Size};

/// Farbe als 0x00RRGGBB.
pub type Farbe = u32;

pub const fn rgb(r: u8, g: u8, b: u8) -> Farbe {
    ((r as u32) << 16) | ((g as u32) << 8) | b as u32
}

pub fn zu_rgb888(f: Farbe) -> Rgb888 {
    Rgb888::new((f >> 16) as u8, (f >> 8) as u8, f as u8)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Canvas {
    pub breite: u32,
    pub hoehe: u32,
    pub px: Vec<Farbe>,
}

impl Canvas {
    pub fn new(breite: u32, hoehe: u32) -> Self {
        Self {
            breite,
            hoehe,
            px: vec![0; (breite * hoehe) as usize],
        }
    }

    pub fn fuellen(&mut self, f: Farbe) {
        self.px.fill(f);
    }

    /// Rechteck füllen; Teile außerhalb der Fläche werden abgeschnitten.
    pub fn rechteck(&mut self, x: i32, y: i32, w: u32, h: u32, f: Farbe) {
        let x0 = x.clamp(0, self.breite as i32) as u32;
        let y0 = y.clamp(0, self.hoehe as i32) as u32;
        let x1 = (x + w as i32).clamp(0, self.breite as i32) as u32;
        let y1 = (y + h as i32).clamp(0, self.hoehe as i32) as u32;
        for yy in y0..y1 {
            let start = (yy * self.breite + x0) as usize;
            let ende = (yy * self.breite + x1.max(x0)) as usize;
            self.px[start..ende].fill(f);
        }
    }

    pub fn punkt(&self, x: u32, y: u32) -> Farbe {
        self.px[(y * self.breite + x) as usize]
    }
}

impl OriginDimensions for Canvas {
    fn size(&self) -> Size {
        Size::new(self.breite, self.hoehe)
    }
}

impl DrawTarget for Canvas {
    type Color = Rgb888;
    type Error = core::convert::Infallible;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Self::Color>>,
    {
        for Pixel(p, c) in pixels {
            if p.x >= 0 && p.y >= 0 && (p.x as u32) < self.breite && (p.y as u32) < self.hoehe {
                self.px[(p.y as u32 * self.breite + p.x as u32) as usize] =
                    rgb(c.r(), c.g(), c.b());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    mod rechteck {
        use super::*;

        #[test]
        fn fills_exactly_the_area() {
            let mut c = Canvas::new(10, 10);
            c.rechteck(2, 3, 4, 2, 0xff0000);
            assert_eq!(c.punkt(2, 3), 0xff0000);
            assert_eq!(c.punkt(5, 4), 0xff0000);
            assert_eq!(c.punkt(6, 4), 0);
            assert_eq!(c.punkt(2, 5), 0);
            assert_eq!(c.px.iter().filter(|&&p| p != 0).count(), 8);
        }

        #[test]
        fn clips_at_the_border() {
            let mut c = Canvas::new(4, 4);
            c.rechteck(-2, -2, 4, 4, 1);
            c.rechteck(3, 3, 10, 10, 2);
            c.rechteck(9, 9, 2, 2, 3);
            assert_eq!(c.punkt(0, 0), 1);
            assert_eq!(c.punkt(1, 1), 1);
            assert_eq!(c.punkt(2, 2), 0);
            assert_eq!(c.punkt(3, 3), 2);
            assert!(!c.px.contains(&3));
        }

        #[test]
        fn starting_right_of_the_last_row_draws_nothing() {
            let mut c = Canvas::new(4, 4);
            c.rechteck(6, 3, 2, 1, 5);
            c.rechteck(1, 9, 2, 2, 5);
            assert!(c.px.iter().all(|&p| p == 0));
        }
    }

    mod draw_iter {
        use super::*;
        use embedded_graphics::prelude::Point;

        #[test]
        fn converts_the_colour() {
            let mut c = Canvas::new(2, 2);
            c.draw_iter([Pixel(Point::new(1, 0), Rgb888::new(1, 2, 3))])
                .unwrap();
            assert_eq!(c.punkt(1, 0), 0x010203);
            assert_eq!(zu_rgb888(0x010203), Rgb888::new(1, 2, 3));
        }

        #[test]
        fn ignores_points_outside() {
            let mut c = Canvas::new(2, 2);
            c.draw_iter([
                Pixel(Point::new(-1, 0), Rgb888::WHITE),
                Pixel(Point::new(2, 1), Rgb888::WHITE),
            ])
            .unwrap();
            assert!(c.px.iter().all(|&p| p == 0));
        }
    }
}
