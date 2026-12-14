//! Vorschau ohne Pi: zeichnet jede laufende Stadt so, wie sie auf dem TFT erscheint,
//! in eine Bilddatei (PPM, lässt sich z. B. mit GIMP öffnen), dazu ein Bild des
//! Bildschirmschoners je Stadt.
//!
//! cargo run --example vorschau -- http://<IP-des-Pi>:8080 [Zielordner]

use std::io::Write;
use tft_anzeige::api::Quelle;
use tft_anzeige::canvas::Canvas;
use tft_anzeige::{render, schoner};

fn speichern(c: &Canvas, pfad: &std::path::Path) -> std::io::Result<()> {
    let mut f = std::io::BufWriter::new(std::fs::File::create(pfad)?);
    write!(f, "P6\n{} {}\n255\n", c.breite, c.hoehe)?;
    for p in &c.px {
        f.write_all(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8])?;
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let server = args
        .next()
        .unwrap_or_else(|| "http://127.0.0.1:8080".into());
    let ordner = std::path::PathBuf::from(args.next().unwrap_or_else(|| ".".into()));
    let q = Quelle::new(&server, std::env::var("TFT_API_SCHLUESSEL").ok())?;
    let staedte = q.staedte()?;
    for (n, s) in staedte.iter().enumerate() {
        let a = q.anzeige(s.id)?;
        let mut c = Canvas::new(480, 320);
        render::zeichne_stadt(&mut c, &a, (n + 1, staedte.len()));
        let pfad = ordner.join(format!("tft-stadt-{}.ppm", s.id));
        speichern(&c, &pfad)?;
        let zoom = 16;
        let seite = schoner::kacheln(&a) as u32 * zoom;
        let k = schoner::kamera(seite, (480, 320), 20.0, a.id);
        schoner::zeichne(&mut c, &a, zoom, k);
        speichern(&c, &ordner.join(format!("tft-schoner-{}.ppm", s.id)))?;
        println!("{} ({})", pfad.display(), a.stadt);
    }
    Ok(())
}
