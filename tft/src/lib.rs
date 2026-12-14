//! TFT-Anzeige der Stadtsimulation für den 3,5-Zoll-TFT (MPI3508, 480 × 320) am
//! Raspberry Pi.
//!
//! Das Programm zeichnet ohne Desktop direkt in den Framebuffer (`/dev/fb0`): links die
//! wichtigsten Werte der Stadt, rechts eine einfache 2D-Karte von oben. Alle 60 Sekunden
//! wechselt es zur nächsten Stadt. Nach der Wartezeit ohne Berührung (Einrichtungsseite,
//! Standard 2 Stunden) kommt Standby (schwarzes Bild) oder der Bildschirmschoner (Karte
//! vergrößert mit langsamer Kamerafahrt); ein Tipp beendet beides.
//!
//! Die Logik (Stadtwechsel, Ruhe-Zeitschalter, Aufteilung, Zeichnen) ist von der
//! Hardware getrennt und ohne Pi testbar; `fb`, `touch`, `console` und `signals` sprechen
//! mit dem Linux-Kernel.

pub mod api;
pub mod app;
pub mod canvas;
pub mod config;
pub mod console;
pub mod fb;
pub mod http;
pub mod layout;
pub mod render;
pub mod rotation;
pub mod schoner;
pub mod screen;
pub mod signals;
pub mod text;
pub mod touch;
