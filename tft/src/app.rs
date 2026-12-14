//! Ablaufsteuerung: wann Daten geholt, Städte gewechselt und Standby oder
//! Bildschirmschoner begonnen werden. Daten und Bildschirm sind über Traits austauschbar,
//! damit der Ablauf ohne Pi und ohne echte Zeit getestet werden kann.

use crate::api::{Anzeige, Quelle, Ruhe, RuheArt, StadtKurz};
use crate::canvas::Canvas;
use crate::config::Config;
use crate::http::Fehler;
use crate::render;
use crate::rotation::Rotation;
use crate::schoner;
use crate::screen::Bildschirm;
use std::io;
use std::time::{Duration, Instant};

/// Wartezeit nach einem Fehler, bevor es erneut versucht wird
pub const NEUER_VERSUCH: Duration = Duration::from_secs(10);
/// so oft werden die Einstellungen der Einrichtungsseite abgefragt
pub const EINSTELLUNGEN_TAKT: Duration = Duration::from_secs(60);

pub trait Daten {
    fn staedte(&self) -> Result<Vec<StadtKurz>, Fehler>;
    fn anzeige(&self, id: u32) -> Result<Anzeige, Fehler>;
    fn einstellungen(&self) -> Result<Ruhe, Fehler>;
}

impl Daten for Quelle {
    fn staedte(&self) -> Result<Vec<StadtKurz>, Fehler> {
        Quelle::staedte(self)
    }
    fn anzeige(&self, id: u32) -> Result<Anzeige, Fehler> {
        Quelle::anzeige(self, id)
    }
    fn einstellungen(&self) -> Result<Ruhe, Fehler> {
        Quelle::einstellungen(self)
    }
}

pub trait Ausgabe {
    fn zeigen(&mut self, c: &Canvas) -> io::Result<()>;
    /// Bildschirm ein- (`true`) oder abschalten (`false`), z. B. das HDMI-Signal
    fn schalten(&mut self, an: bool) -> io::Result<()>;
}

/// Was die Anzeige gerade zeigt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Modus {
    /// Werte und Karte der Städte im Wechsel
    Anzeige,
    /// schwarzes Bild
    Standby,
    /// Karte vergrößert mit Kamerafahrt
    Schoner,
}

pub struct Steuerung<D: Daten, A: Ausgabe> {
    daten: D,
    ausgabe: A,
    server: String,
    aktualisieren: Duration,
    rotation: Rotation,
    bildschirm: Bildschirm,
    canvas: Canvas,
    modus: Modus,
    ruhe: Ruhe,
    /// ist das Signal an (`Ausgabe::schalten`)?
    signal_an: bool,
    naechste_abfrage: Instant,
    naechste_einstellung: Instant,
    liste_veraltet: bool,
    letzter_fehler: Option<String>,
    /// zuletzt geholte Stadt (für den Bildschirmschoner)
    letzte: Option<Anzeige>,
    schoner_zoom: u32,
    bild_takt: Duration,
    naechstes_bild: Instant,
    /// Beginn der Kamerafahrt über die aktuelle Stadt
    fahrt_seit: Instant,
}

impl<D: Daten, A: Ausgabe> Steuerung<D, A> {
    pub fn new(cfg: &Config, daten: D, ausgabe: A, touch_vorhanden: bool, now: Instant) -> Self {
        let ruhe = Ruhe::default();
        Self {
            daten,
            ausgabe,
            server: cfg.server.clone(),
            aktualisieren: cfg.aktualisieren,
            rotation: Rotation::new(cfg.wechsel, now),
            bildschirm: Bildschirm::new(ruhe.aktiv, minuten(ruhe.minuten), touch_vorhanden, now),
            canvas: Canvas::new(cfg.breite, cfg.hoehe),
            modus: Modus::Anzeige,
            ruhe,
            signal_an: true,
            naechste_abfrage: now,
            naechste_einstellung: now,
            liste_veraltet: true,
            letzter_fehler: None,
            letzte: None,
            schoner_zoom: cfg.schoner_zoom,
            bild_takt: Duration::from_secs(1) / cfg.schoner_bilder.max(1),
            naechstes_bild: now,
            fahrt_seit: now,
        }
    }

    pub fn ausgabe(&self) -> &A {
        &self.ausgabe
    }

    pub fn ausgabe_mut(&mut self) -> &mut A {
        &mut self.ausgabe
    }

    pub fn modus(&self) -> Modus {
        self.modus
    }

    pub fn ruhe(&self) -> Ruhe {
        self.ruhe
    }

    /// Nächster Zeitpunkt, zu dem `takt` etwas zu tun hat. Im Standby ist das nur die
    /// Abfrage der Einstellungen (einmal je Minute).
    pub fn naechste_frist(&self) -> Instant {
        let mut f = self.naechste_einstellung;
        match self.modus {
            Modus::Anzeige => {
                f = f.min(self.naechste_abfrage).min(self.rotation.faellig());
                if let Some(ruhe) = self.bildschirm.frist() {
                    f = f.min(ruhe);
                }
            }
            Modus::Standby => {}
            Modus::Schoner => {
                f = f.min(self.naechstes_bild).min(self.rotation.faellig());
                if self.letzte.is_none() {
                    f = f.min(self.naechste_abfrage);
                }
            }
        }
        f
    }

    /// Erledigt alles, was bis `now` fällig ist.
    pub fn takt(&mut self, now: Instant) {
        if now >= self.naechste_einstellung {
            self.einstellungen_holen(now);
        }
        if self.bildschirm.pruefen(now) {
            println!(
                "tft-anzeige: {} (kein Tipp seit {} Minuten)",
                name(self.ruhe.art),
                self.ruhe.minuten
            );
            self.ruhe_beginnen(now);
        }
        match self.modus {
            Modus::Anzeige => {
                let wechsel = self.rotation.ist_faellig(now);
                if wechsel || now >= self.naechste_abfrage {
                    self.aktualisieren(now, wechsel);
                }
            }
            Modus::Standby => {}
            Modus::Schoner => self.schoner_takt(now),
        }
    }

    /// Tipp auf den Bildschirm: Standby oder Bildschirmschoner beenden bzw. die
    /// Wartezeit neu starten.
    pub fn tipp(&mut self, now: Instant) {
        if self.bildschirm.tipp(now) {
            println!("tft-anzeige: Anzeige an (Tipp)");
            self.aufwachen(now);
        }
    }

    /// Beim Beenden: Signal wieder einschalten, damit die Konsole sichtbar ist.
    pub fn beenden(&mut self) {
        if !self.signal_an {
            let _ = self.ausgabe.schalten(true);
            self.signal_an = true;
        }
    }

    fn einstellungen_holen(&mut self, now: Instant) {
        self.naechste_einstellung = now + EINSTELLUNGEN_TAKT;
        // ohne Antwort (älterer Server, keine Verbindung) bleibt die bisherige Einstellung
        let Ok(neu) = self.daten.einstellungen() else {
            return;
        };
        let alt = self.ruhe;
        if neu == alt {
            return;
        }
        self.ruhe = neu;
        if neu.aktiv {
            println!(
                "tft-anzeige: Einstellung: {} nach {} Minuten ohne Berührung",
                name(neu.art),
                neu.minuten
            );
        } else {
            println!("tft-anzeige: Einstellung: Anzeige bleibt immer an");
        }
        if self
            .bildschirm
            .einstellen(neu.aktiv, minuten(neu.minuten), now)
        {
            self.aufwachen(now);
        } else if self.bildschirm.ruht() && neu.art != alt.art {
            self.ruhe_beginnen(now);
        }
    }

    fn ruhe_beginnen(&mut self, now: Instant) {
        match self.ruhe.art {
            RuheArt::Standby => {
                self.modus = Modus::Standby;
                self.canvas.fuellen(0);
                let r = self.ausgabe_zeigen();
                self.melde(r);
                self.signal(false);
            }
            RuheArt::Bildschirmschoner => {
                self.signal(true);
                self.modus = Modus::Schoner;
                self.rotation.neu_starten(now);
                self.naechste_abfrage = now;
                self.naechstes_bild = now;
                self.fahrt_seit = now;
                // die zuletzt gezeigte Stadt gleich weiter nutzen
                if self.letzte.as_ref().map(|a| a.id) != self.rotation.aktuell() {
                    self.letzte = None;
                }
                self.schoner_takt(now);
            }
        }
    }

    fn aufwachen(&mut self, now: Instant) {
        self.signal(true);
        self.modus = Modus::Anzeige;
        self.rotation.neu_starten(now);
        self.naechste_abfrage = now;
    }

    fn signal(&mut self, an: bool) {
        if self.signal_an != an {
            let r = self.ausgabe.schalten(an);
            self.melde(r);
            self.signal_an = an;
        }
    }

    fn schoner_takt(&mut self, now: Instant) {
        let wechsel = self.rotation.ist_faellig(now);
        if wechsel || (self.letzte.is_none() && now >= self.naechste_abfrage) {
            self.schoner_stadt(now, wechsel);
        }
        if now < self.naechstes_bild {
            return;
        }
        self.naechstes_bild = now + self.bild_takt;
        match &self.letzte {
            Some(a) => {
                let seite = schoner::kacheln(a) as u32 * self.schoner_zoom;
                let t = now.saturating_duration_since(self.fahrt_seit).as_secs_f64();
                let k = schoner::kamera(seite, (self.canvas.breite, self.canvas.hoehe), t, a.id);
                schoner::zeichne(&mut self.canvas, a, self.schoner_zoom, k);
            }
            None => self.canvas.fuellen(0),
        }
        let r = self.ausgabe_zeigen();
        self.melde(r);
    }

    /// Nächste Stadt für den Bildschirmschoner holen; bei Fehlern bleibt die alte Karte.
    fn schoner_stadt(&mut self, now: Instant, wechsel: bool) {
        self.rotation.neu_starten(now);
        self.naechste_abfrage = now + NEUER_VERSUCH;
        let Ok(liste) = self.daten.staedte() else {
            return;
        };
        self.rotation
            .setze_liste(liste.iter().map(|s| s.id).collect(), now);
        if wechsel {
            self.rotation.weiter(now);
        }
        let Some(id) = self.rotation.aktuell() else {
            self.letzte = None;
            return;
        };
        if let Ok(a) = self.daten.anzeige(id) {
            if self.letzte.as_ref().map(|l| l.id) != Some(a.id) {
                self.fahrt_seit = now;
            }
            self.letzte = Some(a);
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
            self.letzte = None;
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
                self.letzte = Some(a);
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

fn minuten(m: u32) -> Duration {
    Duration::from_secs(u64::from(m) * 60)
}

fn name(art: RuheArt) -> &'static str {
    match art {
        RuheArt::Standby => "Standby",
        RuheArt::Bildschirmschoner => "Bildschirmschoner",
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
        /// `None` = Server ohne `/api/v1/anzeige` (404)
        ruhe: Cell<Option<Ruhe>>,
        einstellungen: Cell<u32>,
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
        fn einstellungen(&self) -> Result<Ruhe, Fehler> {
            self.einstellungen.set(self.einstellungen.get() + 1);
            if self.offline.get() {
                return Err(Fehler::Verbindung("weg".into()));
            }
            self.ruhe.get().ok_or(Fehler::Status(404))
        }
    }

    #[derive(Default)]
    struct FakeAusgabe {
        /// je Bild der Punkt oben links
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
            schoner_bilder: 10,
            ..Config::default()
        }
    }

    fn sek(t: Instant, s: u64) -> Instant {
        t + Duration::from_secs(s)
    }

    fn schoner(minuten: u32) -> Ruhe {
        Ruhe {
            aktiv: true,
            art: RuheArt::Bildschirmschoner,
            minuten,
        }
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
            assert_eq!(s.naechste_frist(), sek(t, 15), "Werte nach 15 s neu");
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
        fn standby_after_two_hours_stops_fetching_cities() {
            let d = FakeDaten::default();
            d.ids.replace(vec![1]);
            let t = Instant::now();
            let mut s = Steuerung::new(&cfg(), &d, FakeAusgabe::default(), true, t);
            s.takt(t);
            s.takt(sek(t, 7200));
            assert_eq!(s.modus(), Modus::Standby);
            assert_eq!(s.ausgabe().schalten, [false]);
            assert_eq!(*s.ausgabe().bilder.last().unwrap(), 0, "zuletzt schwarz");
            let n = d.abfragen.borrow().len();
            s.takt(sek(t, 9000));
            assert_eq!(d.abfragen.borrow().len(), n, "Standby: keine Städte");
            assert_eq!(
                s.naechste_frist(),
                sek(t, 9060),
                "nur noch Einstellungen je Minute"
            );
        }

        #[test]
        fn server_down_shows_a_message_and_retries_later() {
            let d = FakeDaten::default();
            d.offline.set(true);
            let t = Instant::now();
            let mut s = Steuerung::new(&cfg(), &d, FakeAusgabe::default(), true, t);
            s.takt(t);
            assert_eq!(s.ausgabe().bilder.len(), 1, "Meldung gezeigt");
            assert_eq!(s.naechste_frist(), sek(t, 10));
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

        #[test]
        fn screensaver_draws_ten_frames_a_second_and_rotates_cities() {
            let d = FakeDaten::default();
            d.ids.replace(vec![1, 2]);
            d.ruhe.set(Some(schoner(5)));
            let t = Instant::now();
            let mut s = Steuerung::new(&cfg(), &d, FakeAusgabe::default(), true, t);
            s.takt(t);
            assert_eq!(s.ruhe(), schoner(5));
            assert_eq!(*d.abfragen.borrow(), [1]);
            s.takt(sek(t, 300));
            assert_eq!(s.modus(), Modus::Schoner);
            assert_eq!(
                *d.abfragen.borrow(),
                [1],
                "Karte der gezeigten Stadt weiter genutzt"
            );
            assert!(s.ausgabe().schalten.is_empty(), "Signal bleibt an");
            let vorher = s.ausgabe().bilder.len();
            let mut jetzt = sek(t, 300);
            while jetzt < sek(t, 301) {
                jetzt = s.naechste_frist();
                s.takt(jetzt);
            }
            assert_eq!(
                s.ausgabe().bilder.len() - vorher,
                10,
                "10 Bilder je Sekunde"
            );
            assert!(s.ausgabe().bilder[vorher..]
                .iter()
                .all(|&p| p != HINTERGRUND));
            s.takt(sek(t, 360));
            assert_eq!(
                *d.abfragen.borrow(),
                [1, 2],
                "nach einer Minute die nächste Stadt"
            );
        }

        #[test]
        fn settings_are_fetched_once_a_minute_and_kept_on_errors() {
            let d = FakeDaten::default();
            d.ids.replace(vec![1]);
            d.ruhe.set(Some(schoner(30)));
            let t = Instant::now();
            let mut s = Steuerung::new(&cfg(), &d, FakeAusgabe::default(), true, t);
            s.takt(t);
            s.takt(sek(t, 30));
            assert_eq!(d.einstellungen.get(), 1);
            d.offline.set(true);
            s.takt(sek(t, 60));
            assert_eq!(d.einstellungen.get(), 2);
            assert_eq!(s.ruhe(), schoner(30), "bei Fehlern bleibt die alte");
            d.offline.set(false);
            d.ruhe.set(None);
            s.takt(sek(t, 120));
            assert_eq!(s.ruhe(), schoner(30), "auch bei 404");
        }
    }

    mod tipp {
        use super::*;

        #[test]
        fn ends_the_standby_and_draws_at_once() {
            let d = FakeDaten::default();
            d.ids.replace(vec![1, 2]);
            let t = Instant::now();
            let mut s = Steuerung::new(&cfg(), &d, FakeAusgabe::default(), true, t);
            s.takt(t);
            s.takt(sek(t, 7200));
            let spaeter = sek(t, 10_000);
            s.tipp(spaeter);
            assert_eq!(s.modus(), Modus::Anzeige);
            assert_eq!(s.ausgabe().schalten, [false, true]);
            assert!(s.naechste_frist() <= spaeter, "gleich zeichnen");
            s.takt(spaeter);
            assert!(*s.ausgabe().bilder.last().unwrap() == HINTERGRUND);
            // zwei Stunden ab dem Tipp
            s.takt(sek(spaeter, 7199));
            assert_eq!(s.modus(), Modus::Anzeige);
            s.takt(sek(spaeter, 7200));
            assert_eq!(s.modus(), Modus::Standby);
        }

        #[test]
        fn ends_the_screensaver() {
            let d = FakeDaten::default();
            d.ids.replace(vec![1]);
            d.ruhe.set(Some(schoner(1)));
            let t = Instant::now();
            let mut s = Steuerung::new(&cfg(), &d, FakeAusgabe::default(), true, t);
            s.takt(t);
            s.takt(sek(t, 60));
            assert_eq!(s.modus(), Modus::Schoner);
            s.tipp(sek(t, 70));
            assert_eq!(s.modus(), Modus::Anzeige);
            s.takt(sek(t, 70));
            assert_eq!(*s.ausgabe().bilder.last().unwrap(), HINTERGRUND);
            assert_eq!(s.naechste_frist(), sek(t, 85), "wieder alle 15 s Werte");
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
            assert_eq!(s.modus(), Modus::Anzeige, "Zeit lief ab dem Tipp neu");
        }

        #[test]
        fn without_touch_the_screen_stays_on() {
            let d = FakeDaten::default();
            d.ids.replace(vec![1]);
            let t = Instant::now();
            let mut s = Steuerung::new(&cfg(), &d, FakeAusgabe::default(), false, t);
            s.takt(t);
            s.takt(sek(t, 100_000));
            assert_eq!(s.modus(), Modus::Anzeige);
            assert!(s.ausgabe().schalten.is_empty());
        }
    }

    mod einstellungen_holen {
        use super::*;

        #[test]
        fn switching_off_wakes_a_resting_screen() {
            let d = FakeDaten::default();
            d.ids.replace(vec![1]);
            d.ruhe.set(Some(Ruhe {
                aktiv: true,
                art: RuheArt::Standby,
                minuten: 1,
            }));
            let t = Instant::now();
            let mut s = Steuerung::new(&cfg(), &d, FakeAusgabe::default(), true, t);
            s.takt(t);
            s.takt(sek(t, 60));
            assert_eq!(s.modus(), Modus::Standby);
            d.ruhe.set(Some(Ruhe {
                aktiv: false,
                ..schoner(1)
            }));
            s.takt(sek(t, 120));
            assert_eq!(s.modus(), Modus::Anzeige);
            assert_eq!(s.ausgabe().schalten, [false, true]);
            s.takt(sek(t, 100_000));
            assert_eq!(s.modus(), Modus::Anzeige, "bleibt an");
        }

        #[test]
        fn changing_the_kind_while_resting_switches_at_once() {
            let d = FakeDaten::default();
            d.ids.replace(vec![1]);
            d.ruhe.set(Some(Ruhe {
                aktiv: true,
                art: RuheArt::Standby,
                minuten: 1,
            }));
            let t = Instant::now();
            let mut s = Steuerung::new(&cfg(), &d, FakeAusgabe::default(), true, t);
            s.takt(t);
            s.takt(sek(t, 60));
            assert_eq!(s.modus(), Modus::Standby);
            d.ruhe.set(Some(schoner(1)));
            s.takt(sek(t, 120));
            assert_eq!(s.modus(), Modus::Schoner);
            assert_eq!(s.ausgabe().schalten, [false, true], "Signal wieder an");
            assert_ne!(
                *s.ausgabe().bilder.last().unwrap(),
                0,
                "Karte statt schwarz"
            );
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
