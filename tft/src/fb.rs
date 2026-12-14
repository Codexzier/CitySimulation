//! Framebuffer (`/dev/fb0`): Bild schreiben und Bildschirm ab- bzw. einschalten.
//!
//! Die Zeichenfläche (480 × 320) wird auf die Größe des Framebuffers gestreckt. Der
//! MPI3508 zeigt jedes HDMI-Bild auf seinen 480 × 320 Punkten an; läuft der Pi z. B. mit
//! 640 × 480, gleicht das Strecken die Verkleinerung im Bildschirm wieder aus.

use crate::canvas::Canvas;
use std::fs::{File, OpenOptions};
use std::io;
use std::os::unix::fs::FileExt;
use std::os::unix::io::AsRawFd;
use std::path::Path;

const FBIOGET_VSCREENINFO: libc::c_ulong = 0x4600;
const FBIOGET_FSCREENINFO: libc::c_ulong = 0x4602;
const FBIOBLANK: libc::c_ulong = 0x4611;
const FB_BLANK_UNBLANK: libc::c_int = 0;
const FB_BLANK_POWERDOWN: libc::c_int = 4;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct Bitfield {
    offset: u32,
    length: u32,
    msb_right: u32,
}

/// `struct fb_var_screeninfo` aus linux/fb.h
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct VarScreeninfo {
    xres: u32,
    yres: u32,
    xres_virtual: u32,
    yres_virtual: u32,
    xoffset: u32,
    yoffset: u32,
    bits_per_pixel: u32,
    grayscale: u32,
    red: Bitfield,
    green: Bitfield,
    blue: Bitfield,
    transp: Bitfield,
    nonstd: u32,
    activate: u32,
    height: u32,
    width: u32,
    accel_flags: u32,
    pixclock: u32,
    left_margin: u32,
    right_margin: u32,
    upper_margin: u32,
    lower_margin: u32,
    hsync_len: u32,
    vsync_len: u32,
    sync: u32,
    vmode: u32,
    rotate: u32,
    colorspace: u32,
    reserved: [u32; 4],
}

/// `struct fb_fix_screeninfo` aus linux/fb.h
#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct FixScreeninfo {
    id: [u8; 16],
    smem_start: libc::c_ulong,
    smem_len: u32,
    typ: u32,
    type_aux: u32,
    visual: u32,
    xpanstep: u16,
    ypanstep: u16,
    ywrapstep: u16,
    line_length: u32,
    mmio_start: libc::c_ulong,
    mmio_len: u32,
    accel: u32,
    capabilities: u16,
    reserved: [u16; 2],
}

// Größen wie im Kernel (armv7: 160 und 68 Byte, aarch64: 160 und 80 Byte); schon beim
// Übersetzen für den Pi geprüft
const _: () = assert!(std::mem::size_of::<VarScreeninfo>() == 160);
const FIX_GROESSE: usize = if std::mem::size_of::<libc::c_ulong>() == 8 {
    80
} else {
    68
};
const _: () = assert!(std::mem::size_of::<FixScreeninfo>() == FIX_GROESSE);

/// Aufbau eines Bildpunkts im Framebuffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Format {
    pub bytes: usize,
    /// (Versatz, Länge) in Bit für Rot, Grün, Blau
    pub rot: (u32, u32),
    pub gruen: (u32, u32),
    pub blau: (u32, u32),
}

impl Format {
    /// RGB565, wie ihn der Pi bei 16 Bit Farbtiefe liefert
    pub const RGB565: Format = Format {
        bytes: 2,
        rot: (11, 5),
        gruen: (5, 6),
        blau: (0, 5),
    };
    /// XRGB8888 bei 32 Bit
    pub const XRGB8888: Format = Format {
        bytes: 4,
        rot: (16, 8),
        gruen: (8, 8),
        blau: (0, 8),
    };
}

/// Farbe 0x00RRGGBB in das Format des Framebuffers umrechnen.
pub fn packen(farbe: u32, f: &Format) -> u32 {
    let kanal = |wert: u32, (versatz, laenge): (u32, u32)| -> u32 {
        if laenge == 0 {
            0
        } else {
            ((wert & 0xff) >> (8 - laenge.min(8))) << versatz
        }
    };
    kanal(farbe >> 16, f.rot) | kanal(farbe >> 8, f.gruen) | kanal(farbe, f.blau)
}

/// Für jeden Zielpunkt der nächstliegende Quellpunkt (Strecken ohne Glätten).
pub fn zuordnung(quelle: u32, ziel: u32) -> Vec<u32> {
    if quelle == 0 {
        return vec![0; ziel as usize];
    }
    (0..ziel as u64)
        .map(|i| ((i * quelle as u64) / ziel.max(1) as u64).min(quelle as u64 - 1) as u32)
        .collect()
}

/// Schreibt die Zeichenfläche gestreckt in einen Zeilenpuffer des Framebuffers.
pub fn umrechnen(
    c: &Canvas,
    f: &Format,
    xres: u32,
    yres: u32,
    zeilenlaenge: usize,
    xoffset: u32,
    puffer: &mut Vec<u8>,
) {
    let s = Streckung::new(c, xres, yres);
    s.umrechnen(c, f, zeilenlaenge, xoffset, puffer);
}

/// Zuordnung Ziel- zu Quellpunkten; bleibt gleich, solange sich die Größen nicht ändern
/// (der Bildschirmschoner zeichnet bis zu 30 Bilder je Sekunde).
#[derive(Debug, Clone, Default)]
struct Streckung {
    quelle: (u32, u32),
    xmap: Vec<u32>,
    ymap: Vec<u32>,
}

impl Streckung {
    fn new(c: &Canvas, xres: u32, yres: u32) -> Self {
        Self {
            quelle: (c.breite, c.hoehe),
            xmap: zuordnung(c.breite, xres),
            ymap: zuordnung(c.hoehe, yres),
        }
    }

    fn passt(&self, c: &Canvas, xres: u32, yres: u32) -> bool {
        self.quelle == (c.breite, c.hoehe)
            && self.xmap.len() == xres as usize
            && self.ymap.len() == yres as usize
    }

    fn umrechnen(
        &self,
        c: &Canvas,
        f: &Format,
        zeilenlaenge: usize,
        xoffset: u32,
        puffer: &mut Vec<u8>,
    ) {
        // nur beim ersten Mal (oder neuer Größe) anlegen; der Rand bleibt dann leer
        let laenge = zeilenlaenge * self.ymap.len();
        if puffer.len() != laenge {
            puffer.clear();
            puffer.resize(laenge, 0);
        }
        let start_x = xoffset as usize * f.bytes;
        for (y, &qy) in self.ymap.iter().enumerate() {
            let zeile = &c.px[(qy * c.breite) as usize..((qy + 1) * c.breite) as usize];
            let ziel = &mut puffer[y * zeilenlaenge..(y + 1) * zeilenlaenge];
            let mut letzte = (u32::MAX, 0u32);
            for (x, &qx) in self.xmap.iter().enumerate() {
                let farbe = zeile[qx as usize];
                // benachbarte Punkte haben meist dieselbe Farbe
                if farbe != letzte.0 {
                    letzte = (farbe, packen(farbe, f));
                }
                let o = start_x + x * f.bytes;
                if o + f.bytes <= ziel.len() {
                    ziel[o..o + f.bytes].copy_from_slice(&letzte.1.to_le_bytes()[..f.bytes]);
                }
            }
        }
    }
}

pub struct Framebuffer {
    datei: File,
    pub xres: u32,
    pub yres: u32,
    pub format: Format,
    zeilenlaenge: usize,
    xoffset: u32,
    yoffset: u32,
    puffer: Vec<u8>,
    streckung: Streckung,
}

impl Framebuffer {
    pub fn oeffnen(pfad: &Path) -> io::Result<Self> {
        let datei = OpenOptions::new().read(true).write(true).open(pfad)?;
        let fd = datei.as_raw_fd();
        let mut var = VarScreeninfo::default();
        // SAFETY: fd ist offen, var hat das Layout von fb_var_screeninfo
        if unsafe { libc::ioctl(fd, FBIOGET_VSCREENINFO as _, &mut var) } < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: FixScreeninfo besteht nur aus Zahlen; Nullen sind ein gültiger Wert
        let mut fix: FixScreeninfo = unsafe { std::mem::zeroed() };
        // SAFETY: fd ist offen, fix hat das Layout von fb_fix_screeninfo
        if unsafe { libc::ioctl(fd, FBIOGET_FSCREENINFO as _, &mut fix) } < 0 {
            return Err(io::Error::last_os_error());
        }
        let format = match var.bits_per_pixel {
            16 | 24 | 32 if var.red.length > 0 => Format {
                bytes: var.bits_per_pixel as usize / 8,
                rot: (var.red.offset, var.red.length),
                gruen: (var.green.offset, var.green.length),
                blau: (var.blue.offset, var.blue.length),
            },
            16 => Format::RGB565,
            32 => Format::XRGB8888,
            b => {
                return Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    format!("Farbtiefe {b} Bit wird nicht unterstützt (16, 24 oder 32)"),
                ))
            }
        };
        Ok(Self {
            datei,
            xres: var.xres,
            yres: var.yres,
            format,
            zeilenlaenge: fix.line_length as usize,
            xoffset: var.xoffset,
            yoffset: var.yoffset,
            puffer: Vec::new(),
            streckung: Streckung::default(),
        })
    }

    /// Zeichenfläche anzeigen.
    pub fn zeigen(&mut self, c: &Canvas) -> io::Result<()> {
        if !self.streckung.passt(c, self.xres, self.yres) {
            self.streckung = Streckung::new(c, self.xres, self.yres);
        }
        self.streckung.umrechnen(
            c,
            &self.format,
            self.zeilenlaenge,
            self.xoffset,
            &mut self.puffer,
        );
        self.datei
            .write_all_at(&self.puffer, self.yoffset as u64 * self.zeilenlaenge as u64)
    }

    /// HDMI-Signal ab- (`false`) oder einschalten (`true`) über FBIOBLANK. Der MPI3508
    /// zeigt ohne Signal „No Signal“ bei voller Beleuchtung; deshalb nur mit `TFT_AUS=blank`.
    pub fn signal(&self, an: bool) -> io::Result<()> {
        let modus = if an {
            FB_BLANK_UNBLANK
        } else {
            FB_BLANK_POWERDOWN
        };
        // SAFETY: fd ist offen, FBIOBLANK erwartet den Modus als Zahl
        if unsafe { libc::ioctl(self.datei.as_raw_fd(), FBIOBLANK as _, modus) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    mod packen {
        use super::*;

        #[test]
        fn converts_to_rgb565() {
            assert_eq!(packen(0xffffff, &Format::RGB565), 0xffff);
            assert_eq!(packen(0xff0000, &Format::RGB565), 0xf800);
            assert_eq!(packen(0x00ff00, &Format::RGB565), 0x07e0);
            assert_eq!(packen(0x0000ff, &Format::RGB565), 0x001f);
        }

        #[test]
        fn keeps_xrgb8888_and_handles_bgr_order() {
            assert_eq!(packen(0x123456, &Format::XRGB8888), 0x123456);
            let bgr = Format {
                bytes: 4,
                rot: (0, 8),
                gruen: (8, 8),
                blau: (16, 8),
            };
            assert_eq!(packen(0x123456, &bgr), 0x563412);
        }
    }

    mod zuordnung {
        use super::*;

        #[test]
        fn same_size_is_identity() {
            assert_eq!(zuordnung(4, 4), vec![0, 1, 2, 3]);
        }

        #[test]
        fn stretches_and_shrinks_to_nearest_points() {
            assert_eq!(zuordnung(480, 640)[639], 479);
            assert_eq!(zuordnung(2, 4), vec![0, 0, 1, 1]);
            assert_eq!(zuordnung(4, 2), vec![0, 2]);
            assert_eq!(zuordnung(0, 2), vec![0, 0]);
        }
    }

    mod umrechnen {
        use super::*;

        #[test]
        fn writes_rgb565_little_endian_with_line_padding() {
            let mut c = Canvas::new(2, 1);
            c.px = vec![0xff0000, 0x0000ff];
            let mut p = Vec::new();
            umrechnen(&c, &Format::RGB565, 2, 1, 8, 0, &mut p);
            assert_eq!(p, vec![0x00, 0xf8, 0x1f, 0x00, 0, 0, 0, 0]);
        }

        #[test]
        fn doubles_a_small_canvas_on_a_larger_screen() {
            let mut c = Canvas::new(2, 1);
            c.px = vec![0x000001, 0x000002];
            let mut p = Vec::new();
            umrechnen(&c, &Format::XRGB8888, 4, 2, 16, 0, &mut p);
            let werte: Vec<u32> = p
                .chunks_exact(4)
                .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                .collect();
            assert_eq!(werte, vec![1, 1, 2, 2, 1, 1, 2, 2]);
        }
    }

    mod streckung {
        use super::*;

        #[test]
        fn fits_only_the_same_sizes() {
            let c = Canvas::new(480, 320);
            let s = Streckung::new(&c, 640, 480);
            assert!(s.passt(&c, 640, 480));
            assert!(!s.passt(&c, 480, 320));
            assert!(!s.passt(&Canvas::new(320, 240), 640, 480));
            assert!(!Streckung::default().passt(&c, 640, 480));
        }

        #[test]
        fn reused_buffer_gets_the_new_picture() {
            let mut c = Canvas::new(2, 1);
            let s = Streckung::new(&c, 2, 1);
            let mut p = Vec::new();
            c.px = vec![0xff0000, 0xff0000];
            s.umrechnen(&c, &Format::RGB565, 6, 0, &mut p);
            c.px = vec![0x0000ff, 0x0000ff];
            s.umrechnen(&c, &Format::RGB565, 6, 0, &mut p);
            assert_eq!(p, vec![0x1f, 0x00, 0x1f, 0x00, 0, 0]);
        }
    }

    mod layout_der_kernel_strukturen {
        use super::*;

        #[test]
        fn var_screeninfo_has_kernel_size() {
            assert_eq!(std::mem::size_of::<VarScreeninfo>(), 160);
        }

        #[test]
        fn fix_screeninfo_has_kernel_size() {
            let erwartet = if std::mem::size_of::<usize>() == 8 {
                80
            } else {
                68
            };
            assert_eq!(std::mem::size_of::<FixScreeninfo>(), erwartet);
        }
    }
}
