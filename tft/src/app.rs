//! Ablaufsteuerung: wann Daten geholt, Städte gewechselt und der Bildschirm ab- oder
//! eingeschaltet wird. Daten und Bildschirm sind über Traits austauschbar, damit der
//! Ablauf ohne Pi und ohne echte Zeit getestet werden kann.

use crate::api::{Anzeige, Quelle, StadtKurz};
use crate::canvas::Canvas;
use crate::config::Config;
use crate::http::Fehler;
use crate::render;
use crate::rotation::Rotation;
use crate::screen::Bildschirm;
use std::io;
use std::time::{Duration, Instant};

/// Wartezeit nach einem Fehler, bevor es erneut versucht wird
pub const NEUER_VERSUCH: Duration = Duration::from_secs(10);

pub trait Daten {
    fn staedte(&self) -> Result<Vec<StadtKurz>, Fehler>;
    fn anzeige(&self, id: u32) -> Result<Anzeige, Fehler>;
}

impl Daten for Quelle {
    fn staedte(&self) -> Result<Vec<StadtKurz>, Fehler> {
        Quelle::staedte(self)
    }
    fn anzeige(&self, id: u32) -> Result<Anzeige, Fehler> {
        Quelle::anzeige(self, id)
    }
}

pub trait Ausgabe {
    fn zeigen(&mut self, c: &Canvas) -> io::Result<()>;
    /// Bildschirm ein- (`true`) oder abschalten (`false`)
    fn schalten(&mut self, an: bool) -> io::Result<()>;
}

pub struct Steuerung<D: Daten, A: Ausgabe> {
    daten: D,
    ausgabe: A,
    server: String,
    aktualisieren: Duration,
    rotation: Rotation,
    bildschirm: Bildschirm,
    canvas: Canvas,
    naechste_abfrage: Instant,
    liste_veraltet: bool,
    letzter_fehler: Option<String>,
}

impl<D: Daten, A: Ausgabe> Steuerung<D, A> {
    pub fn new(cfg: &Config, daten: D, ausgabe: A, touch_vorhanden: bool, now: Instant) -> Self {
        Self {
            daten,
            ausgabe,
            server: cfg.server.clone(),
            aktualisieren: cfg.aktualisieren,
            rotation: Rotation::new(cfg.wechsel, now),
            bildschirm: Bildschirm::new(cfg.an_dauer, touch_vorhanden, now),
            canvas: Canvas::new(cfg.breite, cfg.hoehe),
            naechste_abfrage: now,
            liste_veraltet: true,
            letzter_fehler: None,
        }
    }

    pub fn ausgabe(&self) -> &A {
        &self.ausgabe
    }

    pub fn ausgabe_mut(&mut self) -> &mut A {
        &mut self.ausgabe
    }

    pub fn bildschirm_an(&self) -> bool {
        self.bildschirm.ist_an()
    }

    /// Nächster Zeitpunkt, zu dem `takt` etwas zu tun hat; `None` = bis zum nächsten Tipp
    /// warten (Bildschirm aus).
    pub fn naechste_frist(&self) -> Option<Instant> {
        if !self.bildschirm.ist_an() {
            return None;
        }
        let mut f = self.naechste_abfrage.min(self.rotation.faellig());
        if let Some(aus) = self.bildschirm.frist() {
            f = f.min(aus);
        }
        Some(f)
    }

    /// Erledigt alles, was bis `now` fällig ist.
    pub fn takt(&mut self, now: Instant) {
        if self.bildschirm.pruefen(now) {
            println!("tft-anzeige: Bildschirm aus (kein Tipp seit der eingestellten Zeit)");
            self.canvas.fuellen(0);
            let r = self.ausgabe_zeigen();
            self.melde(r);
            let r = self.ausgabe.schalten(false);
            self.melde(r);
            return;
        }
        if !self.bildschirm.ist_an() {
            return;
        }
        let wechsel = self.rotation.ist_faellig(now);
        if wechsel || now >= self.naechste_abfrage {
            self.aktualisieren(now, wechsel);
        }
    }

    /// Tipp auf den Bildschirm: einschalten bzw. die Zeit bis zum Abschalten neu starten.
    pub fn tipp(&mut self, now: Instant) {
        if self.bildschirm.tipp(now) {
            println!("tft-anzeige: Bildschirm an (Tipp)");
            let r = self.ausgabe.schalten(true);
            self.melde(r);
            self.rotation.neu_starten(now);
            self.naechste_abfrage = now;
        }
    }

    /// Beim Beenden: Bildschirm wieder einschalten, damit die Konsole sichtbar ist.
    pub fn beenden(&mut self) {
        if !self.bildschirm.ist_an() {
            let _ = self.ausgabe.schalten(true);
        }
    }

    fn aktualisieren(&mut self, now: Instant, wechsel: bool) {
        if wechsel || self.liste_veraltet || self.rotation.aktuell().is_none() {
            match self.daten.staedte() {
                Ok(l) => {
                    self.rotation
                        .setze_liste(l.iter().map(|s| s.id).collect(), now);
                    self.liste_veraltet = false;
                    if wechsel {
                        self.rotation.weiter(now);
                    }
                }
                Err(e) => return self.fehler(now, &e),
            }
        }
        let Some(id) = self.rotation.aktuell() else {
            self.liste_veraltet = true;
            self.naechste_abfrage = now + self.aktualisieren;
            self.rotation.neu_starten(now);
            render::zeichne_meldung(
                &mut self.canvas,
                "Stadtsimulation",
                &[
                    "Noch keine Stadt gegründet.".into(),
                    "Bitte auf der Einrichtungsseite eine Stadt gründen:".into(),
                    format!("{}/einrichtung.html", self.server),
                ],
            );
            let r = self.ausgabe_zeigen();
            self.melde(r);
            return;
        };
        match self.daten.anzeige(id) {
            Ok(a) => {
                render::zeichne_stadt(&mut self.canvas, &a, self.rotation.position());
                let r = self.ausgabe_zeigen();
                self.melde(r);
                self.naechste_abfrage = now + self.aktualisieren;
                if self.letzter_fehler.take().is_some() {
                    println!("tft-anzeige: Verbindung wieder da");
                }
            }
            Err(Fehler::Status(404)) => {
                // Stadt nicht mehr da: Liste neu holen, gleich noch einmal
                self.liste_veraltet = true;
                self.naechste_abfrage = now + Duration::from_secs(1);
            }
            Err(e) => self.fehler(now, &e),
        }
    }

    fn fehler(&mut self, now: Instant, e: &Fehler) {
        let text = e.to_string();
        if self.letzter_fehler.as_deref() != Some(text.as_str()) {
            eprintln!("tft-anzeige: {} – {text}", self.server);
            self.letzter_fehler = Some(text.clone());
        }
        self.liste_veraltet = true;
        self.naechste_abfrage = now + NEUER_VERSUCH;
        self.rotation.neu_starten(now);
        let titel = if matches!(e, Fehler::Status(401)) {
            "API-Schlüssel fehlt"
        } else {
            "Keine Verbindung"
        };
        render::zeichne_meldung(
            &mut self.canvas,
            titel,
            &[
                "Die Simulation antwortet nicht:".into(),
                self.server.clone(),
                text,
                format!("Neuer Versuch in {} Sekunden.", NEUER_VERSUCH.as_secs()),
            ],
        );
        let r = self.ausgabe_zeigen();
        self.melde(r);
    }

    fn ausgabe_zeigen(&mut self) -> io::Result<()> {
        self.ausgabe.zeigen(&self.canvas)
    }

    fn melde(&mut self, r: io::Result<()>) {
        if let Err(e) = r {
            let text = format!("Bildschirm: {e}");
            if self.letzter_fehler.as_deref() != Some(text.as_str()) {
                eprintln!("tft-anzeige: {text}");
                self.letzter_fehler = Some(text);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::beispiel;
    use crate::layout::HINTERGRUND;
    use std::cell::{Cell, RefCell};

    #[derive(Default)]
    struct FakeDaten {
        ids: RefCell<Vec<u32>>,
        offline: Cell<bool>,
        abfragen: RefCell<Vec<u32>>,
        listen: Cell<u32>,
    }

    impl Daten for &FakeDaten {
        fn staedte(&self) -> Result<Vec<StadtKurz>, Fehler> {
            self.listen.set(self.listen.get() + 1);
            if self.offline.get() {
                return Err(Fehler::Verbindung("weg".into()));
            }
            Ok(self
                .ids
                .borrow()
                .iter()
                .map(|&id| StadtKurz {
                    id,
                    name: format!("S{id}"),
                })
                .collect())
        }
        fn anzeige(&self, id: u32) -> Result<Anzeige, Fehler> {
            if self.offline.get() {
                return Err(Fehler::Verbindung("weg".into()));
            }
            if !self.ids.borrow().contains(&id) {
                return Err(Fehler::Status(404));
            }
            self.abfragen.borrow_mut().push(id);
            Ok(Anzeige { id, ..beispiel() })
        }
    }

    #[derive(Default)]
    struct FakeAusgabe {
        bilder: Vec<u32>,
        schalten: Vec<bool>,
    }

    impl Ausgabe for FakeAusgabe {
        fn zeigen(&mut self, c: &Canvas) -> io::Result<()> {
            self.bilder.push(c.px[0]);
            Ok(())
        }
        fn schalten(&mut self, an: bool) -> io::Result<()> {
            self.schalten.push(an);
            Ok(())
        }
    }

    fn cfg() -> Config {
        Config {
            wechsel: Duration::from_secs(60),
            aktualisieren: Duration::from_secs(15),
            an_dauer: Duration::from_secs(7200),
            ..Config::default()
        }
    }

    fn sek(t: Instant, s: u64) -> Instant {
        t + Duration::from_secs(s)
    }

    mod takt {
        use super::*;

        #[test]
        fn shows_the_first_city_and_switches_every_minute() {
            let d = FakeDaten::default();
            d.ids.replace(vec![1, 2, 3]);
            let t = Instant::now();
            let mut s = Steuerung::new(&cfg(), &d, FakeAusgabe::default(), true, t);
            s.takt(t);
            assert_eq!(*d.abfragen.borrow(), [1]);
            assert_eq!(s.naechste_frist(), Some(sek(t, 15)), "Werte nach 15 s neu");
            for x in [15, 30, 45] {
                s.takt(sek(t, x));
            }
            assert_eq!(*d.abfragen.borrow(), [1, 1, 1, 1]);
            s.takt(sek(t, 60));
            s.takt(sek(t, 120));
            s.takt(sek(t, 180));
            let abfragen = d.abfragen.borrow();
            assert_eq!(&abfragen[4..], [2, 3, 1]);
            assert!(s.ausgabe().bilder.iter().all(|&p| p == HINTERGRUND));
        }

        #[test]
        fn switches_off_after_two_hours_and_stops_fetching() {
            let d = FakeDaten::default();
            d.ids.replace(vec![1]);
            let t = Instant::now();
            let mut s = Steuerung::new(&cfg(), &d, FakeAusgabe::default(), true, t);
            s.takt(t);
            s.takt(sek(t, 7200));
            assert!(!s.bildschirm_an());
            assert_eq!(s.ausgabe().schalten, [false]);
            assert_eq!(*s.ausgabe().bilder.last().unwrap(), 0, "zuletzt schwarz");
            let n = d.abfragen.borrow().len();
            s.takt(sek(t, 9000));
            assert_eq!(d.abfragen.borrow().len(), n, "aus: keine Abfragen");
            assert_eq!(s.naechste_frist(), None, "wartet auf einen Tipp");
        }

        #[test]
        fn server_down_shows_a_message_and_retries_later() {
            let d = FakeDaten::default();
            d.offline.set(true);
            let t = Instant::now();
            let mut s = Steuerung::new(&cfg(), &d, FakeAusgabe::default(), true, t);
            s.takt(t);
            assert_eq!(s.ausgabe().bilder.len(), 1, "Meldung gezeigt");
            assert_eq!(s.naechste_frist(), Some(sek(t, 10)));
            s.takt(sek(t, 5));
            assert_eq!(d.listen.get(), 1, "kein neuer Versuch vor 10 s");
            d.offline.set(false);
            d.ids.replace(vec![4]);
            s.takt(sek(t, 10));
            assert_eq!(*d.abfragen.borrow(), [4]);
        }

        #[test]
        fn no_city_yet_shows_a_hint_and_asks_again() {
            let d = FakeDaten::default();
            let t = Instant::now();
            let mut s = Steuerung::new(&cfg(), &d, FakeAusgabe::default(), true, t);
            s.takt(t);
            assert_eq!(s.ausgabe().bilder.len(), 1);
            d.ids.replace(vec![1]);
            s.takt(sek(t, 15));
            assert_eq!(*d.abfragen.borrow(), [1]);
        }

        #[test]
        fn vanished_city_reloads_the_list() {
            let d = FakeDaten::default();
            d.ids.replace(vec![1, 2]);
            let t = Instant::now();
            let mut s = Steuerung::new(&cfg(), &d, FakeAusgabe::default(), true, t);
            s.takt(t);
            d.ids.replace(vec![2]);
            s.takt(sek(t, 15));
            assert_eq!(d.listen.get(), 1);
            s.takt(sek(t, 16));
            assert_eq!(d.listen.get(), 2);
            assert_eq!(*d.abfragen.borrow(), [1, 2]);
        }
    }

    mod tipp {
        use super::*;

        #[test]
        fn wakes_the_screen_and_draws_at_once() {
            let d = FakeDaten::default();
            d.ids.replace(vec![1, 2]);
            let t = Instant::now();
            let mut s = Steuerung::new(&cfg(), &d, FakeAusgabe::default(), true, t);
            s.takt(t);
            s.takt(sek(t, 7200));
            let spaeter = sek(t, 10_000);
            s.tipp(spaeter);
            assert!(s.bildschirm_an());
            assert_eq!(s.ausgabe().schalten, [false, true]);
            assert_eq!(s.naechste_frist(), Some(spaeter));
            s.takt(spaeter);
            assert!(*s.ausgabe().bilder.last().unwrap() == HINTERGRUND);
            // zwei Stunden ab dem Tipp
            s.takt(sek(spaeter, 7199));
            assert!(s.bildschirm_an());
            s.takt(sek(spaeter, 7200));
            assert!(!s.bildschirm_an());
        }

        #[test]
        fn tap_while_on_does_not_switch_the_screen() {
            let d = FakeDaten::default();
            d.ids.replace(vec![1]);
            let t = Instant::now();
            let mut s = Steuerung::new(&cfg(), &d, FakeAusgabe::default(), true, t);
            s.takt(t);
            s.tipp(sek(t, 3600));
            assert!(s.ausgabe().schalten.is_empty());
            s.takt(sek(t, 7200));
            assert!(s.bildschirm_an(), "Zeit lief ab dem Tipp neu");
        }

        #[test]
        fn without_touch_the_screen_stays_on() {
            let d = FakeDaten::default();
            d.ids.replace(vec![1]);
            let t = Instant::now();
            let mut s = Steuerung::new(&cfg(), &d, FakeAusgabe::default(), false, t);
            s.takt(t);
            s.takt(sek(t, 100_000));
            assert!(s.bildschirm_an());
            assert!(s.ausgabe().schalten.is_empty());
        }
    }

    mod beenden {
        use super::*;

        #[test]
        fn switches_a_dark_screen_back_on() {
            let d = FakeDaten::default();
            let t = Instant::now();
            let mut s = Steuerung::new(&cfg(), &d, FakeAusgabe::default(), true, t);
            s.takt(sek(t, 7200));
            s.beenden();
            assert_eq!(s.ausgabe().schalten, [false, true]);
        }

        #[test]
        fn leaves_a_lit_screen_alone() {
            let d = FakeDaten::default();
            let t = Instant::now();
            let mut s = Steuerung::new(&cfg(), &d, FakeAusgabe::default(), true, t);
            s.beenden();
            assert!(s.ausgabe().schalten.is_empty());
        }
    }
}
