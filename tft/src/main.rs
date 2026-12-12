//! Start der TFT-Anzeige: Framebuffer, Konsole, Touch und Signale einrichten, dann die
//! Hauptschleife. Zwischen zwei Aufgaben schläft das Programm (keine Dauerschleife).

use std::fs::File;
use std::io;
use std::process::Command;
use std::sync::mpsc;
use std::time::Instant;
use tft_anzeige::api::Quelle;
use tft_anzeige::app::{Ausgabe, Steuerung};
use tft_anzeige::canvas::Canvas;
use tft_anzeige::config::{Aus, Config};
use tft_anzeige::console::Grafikmodus;
use tft_anzeige::fb::Framebuffer;
use tft_anzeige::{signals, touch};

#[derive(Clone)]
enum Nachricht {
    Tipp,
    Ende,
}

/// Framebuffer mit der eingestellten Art, den Bildschirm abzuschalten.
struct Bildschirm {
    fb: Framebuffer,
    aus: Aus,
}

fn befehl(cmd: &str) -> io::Result<()> {
    let status = Command::new("sh").arg("-c").arg(cmd).status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("„{cmd}“ endete mit {status}")))
    }
}

impl Ausgabe for Bildschirm {
    fn zeigen(&mut self, c: &Canvas) -> io::Result<()> {
        self.fb.zeigen(c)
    }

    fn schalten(&mut self, an: bool) -> io::Result<()> {
        match &self.aus {
            Aus::Blank => self.fb.signal(an),
            Aus::Schwarz => Ok(()),
            Aus::Befehl { aus, an: ein } => befehl(if an { ein } else { aus }),
        }
    }
}

fn main() {
    let cfg = Config::from_env();
    let (tx, rx) = mpsc::channel();
    // vor allen anderen Threads, damit nur der Signal-Thread SIGTERM bekommt
    signals::starten(tx.clone(), Nachricht::Ende);

    let fb = match Framebuffer::oeffnen(&cfg.framebuffer) {
        Ok(fb) => fb,
        Err(e) => {
            eprintln!(
                "tft-anzeige: Framebuffer {} lässt sich nicht öffnen: {e}",
                cfg.framebuffer.display()
            );
            std::process::exit(1);
        }
    };
    println!(
        "tft-anzeige: {} mit {} × {} Punkten ({} Bit), Zeichenfläche {} × {}, Simulation {}",
        cfg.framebuffer.display(),
        fb.xres,
        fb.yres,
        fb.format.bytes * 8,
        cfg.breite,
        cfg.hoehe,
        cfg.server
    );
    let _grafik = cfg.konsole.as_ref().and_then(|tty| match Grafikmodus::an(tty) {
        Ok(g) => Some(g),
        Err(e) => {
            eprintln!(
                "tft-anzeige: Konsole {} bleibt im Textmodus ({e}); Text kann über dem Bild erscheinen",
                tty.display()
            );
            None
        }
    });
    // nur ein lesbarer Touch zählt: sonst ließe sich ein dunkler Bildschirm nie wecken
    let touch_pfad = touch::geraet(cfg.touch.as_deref()).filter(|p| match File::open(p) {
        Ok(_) => true,
        Err(e) => {
            eprintln!("tft-anzeige: Touch {} nicht lesbar: {e}", p.display());
            false
        }
    });
    match &touch_pfad {
        Some(p) => {
            println!("tft-anzeige: Touch {}", p.display());
            touch::starten(p.clone(), tx.clone(), Nachricht::Tipp);
        }
        None => eprintln!(
            "tft-anzeige: kein Touch gefunden (TFT_TOUCH setzen); der Bildschirm bleibt an"
        ),
    }
    let quelle = match Quelle::new(&cfg.server, cfg.api_schluessel.clone()) {
        Ok(q) => q,
        Err(e) => {
            eprintln!("tft-anzeige: TFT_SERVER: {e}");
            std::process::exit(1);
        }
    };
    let ausgabe = Bildschirm {
        fb,
        aus: cfg.aus.clone(),
    };
    let mut st = Steuerung::new(&cfg, quelle, ausgabe, touch_pfad.is_some(), Instant::now());
    // ein noch dunkler Bildschirm (z. B. nach einem Absturz) wird eingeschaltet
    let _ = st.ausgabe_mut().schalten(true);

    loop {
        st.takt(Instant::now());
        let nachricht = match st.naechste_frist() {
            Some(frist) => {
                let warten = frist.saturating_duration_since(Instant::now());
                match rx.recv_timeout(warten) {
                    Ok(n) => Some(n),
                    Err(mpsc::RecvTimeoutError::Timeout) => None,
                    Err(mpsc::RecvTimeoutError::Disconnected) => Some(Nachricht::Ende),
                }
            }
            None => Some(rx.recv().unwrap_or(Nachricht::Ende)),
        };
        match nachricht {
            Some(Nachricht::Tipp) => st.tipp(Instant::now()),
            Some(Nachricht::Ende) => break,
            None => {}
        }
    }
    println!("tft-anzeige: beendet");
    st.beenden();
}
