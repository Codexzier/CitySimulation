//! Touch über evdev (`/dev/input/eventN`). Für die Anzeige zählt nur, dass getippt
//! wurde, nicht wo; deshalb muss der Touch dafür nicht kalibriert sein.

use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

const EV_KEY: u16 = 0x01;
const EV_ABS: u16 = 0x03;
const BTN_LEFT: u16 = 0x110;
const BTN_TOUCH: u16 = 0x14a;
const ABS_PRESSURE: u16 = 0x18;
const ABS_MT_TRACKING_ID: u16 = 0x39;
/// zwei Tipps kurz hintereinander zählen als einer
const ENTPRELLEN: Duration = Duration::from_millis(400);

/// Größe von `struct input_event`: Zeitstempel aus zwei `long` (32 Bit: 16 Byte, 64 Bit: 24).
pub const EVENT_GROESSE: usize = 2 * std::mem::size_of::<libc::c_ulong>() + 8;

const _: () = assert!(EVENT_GROESSE == 16 || EVENT_GROESSE == 24);

/// Typ, Code und Wert aus einem Ereignis lesen.
pub fn ereignis(b: &[u8]) -> Option<(u16, u16, i32)> {
    let o = 2 * std::mem::size_of::<libc::c_ulong>();
    let b = b.get(o..o + 8)?;
    Some((
        u16::from_ne_bytes([b[0], b[1]]),
        u16::from_ne_bytes([b[2], b[3]]),
        i32::from_ne_bytes([b[4], b[5], b[6], b[7]]),
    ))
}

/// Sucht in `/proc/bus/input/devices` den Touch (Name mit „touch“, ADS7846 oder
/// XPT2046) und gibt dessen `eventN` zurück.
pub fn finde_touch(geraete: &str) -> Option<String> {
    for block in geraete.split("\n\n") {
        let name = block
            .lines()
            .find_map(|l| l.strip_prefix("N: Name="))
            .unwrap_or("")
            .to_ascii_lowercase();
        let passt = ["touch", "ads7846", "xpt2046"]
            .iter()
            .any(|w| name.contains(w));
        if !passt {
            continue;
        }
        let event = block
            .lines()
            .find_map(|l| l.strip_prefix("H: Handlers="))
            .and_then(|h| h.split_whitespace().find(|w| w.starts_with("event")));
        if let Some(e) = event {
            return Some(e.to_string());
        }
    }
    None
}

/// Touch-Gerät: eingestellter Pfad oder automatisch gesucht.
pub fn geraet(eingestellt: Option<&Path>) -> Option<PathBuf> {
    if let Some(p) = eingestellt {
        return Some(p.to_path_buf());
    }
    let liste = std::fs::read_to_string("/proc/bus/input/devices").ok()?;
    finde_touch(&liste).map(|e| PathBuf::from("/dev/input").join(e))
}

/// Erkennt den Beginn einer Berührung aus den Ereignissen.
#[derive(Debug, Default)]
pub struct Tipperkennung {
    gedrueckt: bool,
    letzter: Option<Instant>,
}

impl Tipperkennung {
    /// `true`, wenn mit diesem Ereignis ein neuer Tipp beginnt.
    pub fn ereignis(&mut self, typ: u16, code: u16, wert: i32, now: Instant) -> bool {
        let druck = match (typ, code) {
            (EV_KEY, BTN_TOUCH | BTN_LEFT) => Some(wert != 0),
            (EV_ABS, ABS_PRESSURE) => Some(wert > 0),
            (EV_ABS, ABS_MT_TRACKING_ID) => Some(wert >= 0),
            _ => None,
        };
        match druck {
            Some(true) if !self.gedrueckt => {
                self.gedrueckt = true;
                let neu = self
                    .letzter
                    .is_none_or(|t| now.duration_since(t) >= ENTPRELLEN);
                if neu {
                    self.letzter = Some(now);
                }
                neu
            }
            Some(false) => {
                self.gedrueckt = false;
                false
            }
            _ => false,
        }
    }
}

/// Liest den Touch in einem eigenen Thread und schickt für jeden Tipp `nachricht`.
/// Fällt das Gerät weg, wird es alle 5 Sekunden neu geöffnet.
pub fn starten<T: Clone + Send + 'static>(pfad: PathBuf, tx: Sender<T>, nachricht: T) {
    std::thread::Builder::new()
        .name("touch".into())
        .spawn(move || {
            let mut letzter = String::new();
            loop {
                match lesen(&pfad, &tx, &nachricht) {
                    Ok(()) => return, // Empfänger beendet
                    Err(e) => {
                        // gleiche Meldung nur einmal ins Log
                        if e.to_string() != letzter {
                            eprintln!("tft-anzeige: Touch {}: {e}", pfad.display());
                            letzter = e.to_string();
                        }
                        std::thread::sleep(Duration::from_secs(5));
                    }
                }
            }
        })
        .expect("Touch-Thread");
}

fn lesen<T: Clone>(pfad: &Path, tx: &Sender<T>, nachricht: &T) -> io::Result<()> {
    let mut datei = File::open(pfad)?;
    let mut erkennung = Tipperkennung::default();
    let mut puffer = [0u8; EVENT_GROESSE * 16];
    loop {
        let n = datei.read(&mut puffer)?;
        if n == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "Gerät geschlossen",
            ));
        }
        let now = Instant::now();
        for e in puffer[..n].chunks_exact(EVENT_GROESSE) {
            if let Some((typ, code, wert)) = ereignis(e) {
                if erkennung.ereignis(typ, code, wert, now) && tx.send(nachricht.clone()).is_err() {
                    return Ok(());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GERAETE: &str = "I: Bus=0019 Vendor=0000 Product=0001 Version=0100\n\
N: Name=\"vc4-hdmi\"\n\
H: Handlers=kbd event0 \n\
B: EV=3\n\
\n\
I: Bus=0000 Vendor=0000 Product=0000 Version=0000\n\
N: Name=\"ADS7846 Touchscreen\"\n\
P: Phys=spi0.1/input0\n\
H: Handlers=mouse0 event1 \n\
B: EV=b\n";

    fn roh(typ: u16, code: u16, wert: i32) -> Vec<u8> {
        let mut b = vec![0u8; 2 * std::mem::size_of::<libc::c_ulong>()];
        b.extend_from_slice(&typ.to_ne_bytes());
        b.extend_from_slice(&code.to_ne_bytes());
        b.extend_from_slice(&wert.to_ne_bytes());
        b
    }

    mod finde_touch {
        use super::*;

        #[test]
        fn finds_the_ads7846_event_device() {
            assert_eq!(finde_touch(GERAETE).as_deref(), Some("event1"));
        }

        #[test]
        fn no_touch_device_gives_none() {
            let nur_hdmi = GERAETE.split("\n\n").next().unwrap();
            assert_eq!(finde_touch(nur_hdmi), None);
            assert_eq!(finde_touch(""), None);
        }
    }

    mod ereignis {
        use super::*;

        #[test]
        fn reads_type_code_and_value() {
            let b = roh(EV_KEY, BTN_TOUCH, 1);
            assert_eq!(b.len(), EVENT_GROESSE);
            assert_eq!(ereignis(&b), Some((EV_KEY, BTN_TOUCH, 1)));
        }

        #[test]
        fn short_buffer_gives_none() {
            assert_eq!(ereignis(&[0u8; 4]), None);
        }
    }

    mod tipperkennung {
        use super::*;

        #[test]
        fn touch_down_is_one_tap_until_release() {
            let t = Instant::now();
            let mut e = Tipperkennung::default();
            assert!(e.ereignis(EV_KEY, BTN_TOUCH, 1, t));
            assert!(
                !e.ereignis(EV_ABS, ABS_PRESSURE, 200, t),
                "gleiche Berührung"
            );
            assert!(!e.ereignis(EV_KEY, BTN_TOUCH, 0, t + Duration::from_millis(100)));
            assert!(e.ereignis(EV_KEY, BTN_TOUCH, 1, t + Duration::from_secs(1)));
        }

        #[test]
        fn quick_double_tap_counts_once() {
            let t = Instant::now();
            let mut e = Tipperkennung::default();
            assert!(e.ereignis(EV_KEY, BTN_TOUCH, 1, t));
            e.ereignis(EV_KEY, BTN_TOUCH, 0, t + Duration::from_millis(50));
            assert!(!e.ereignis(EV_KEY, BTN_TOUCH, 1, t + Duration::from_millis(150)));
        }

        #[test]
        fn pressure_or_tracking_id_without_buttons_also_count() {
            let t = Instant::now();
            let mut e = Tipperkennung::default();
            assert!(e.ereignis(EV_ABS, ABS_PRESSURE, 50, t));
            e.ereignis(EV_ABS, ABS_PRESSURE, 0, t);
            let mut m = Tipperkennung::default();
            assert!(m.ereignis(EV_ABS, ABS_MT_TRACKING_ID, 3, t));
            assert!(
                !m.ereignis(EV_ABS, 0x00, 1000, t),
                "Position allein ist kein Tipp"
            );
        }
    }
}
