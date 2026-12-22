//! Technologiebaum (Baustein B4): 8 Zweige mit 83 Stufen als Netz.
//!
//! Der Baum steht als feste Tabelle im Code, gespeichert wird nur, was erforscht ist.
//! Jede Stufe braucht ihre Vorgängerstufe in der eigenen Linie und darf zusätzlich
//! Stufen anderer Zweige voraussetzen (Querverknüpfung, 48 Stück). Zwei späte Stufen
//! haben eine Summenbedingung. Kosten: Grundkosten × Stufennummer, mit
//! Querverknüpfung 20 % mehr (Rückfrage R3-4). Gleiche Wirkungen addieren sich
//! (R3-3). Quelle: Spezifikation „Technologiebaum“.

use serde::Serialize;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Zweig {
    Technik,
    Soziales,
    Medizin,
    Kunst,
    Versorgung,
    Umwelt,
    Sicherheit,
    Verkehr,
}

pub const ZWEIGE: [Zweig; 8] = [
    Zweig::Technik,
    Zweig::Soziales,
    Zweig::Medizin,
    Zweig::Kunst,
    Zweig::Versorgung,
    Zweig::Umwelt,
    Zweig::Sicherheit,
    Zweig::Verkehr,
];

impl Zweig {
    pub fn name(self) -> &'static str {
        match self {
            Zweig::Technik => "Technik",
            Zweig::Soziales => "Soziales",
            Zweig::Medizin => "Medizin",
            Zweig::Kunst => "Kunst",
            Zweig::Versorgung => "Versorgung",
            Zweig::Umwelt => "Umwelt",
            Zweig::Sicherheit => "Sicherheit",
            Zweig::Verkehr => "Verkehr",
        }
    }

    pub fn farbe(self) -> &'static str {
        match self {
            Zweig::Technik => "#4a7fd6",
            Zweig::Soziales => "#4caf6a",
            Zweig::Medizin => "#d9534f",
            Zweig::Kunst => "#9b6bd1",
            Zweig::Versorgung => "#e8913a",
            Zweig::Umwelt => "#2bb3a5",
            Zweig::Sicherheit => "#8a8f98",
            Zweig::Verkehr => "#e3c03b",
        }
    }
}

/// Ziel einer Wirkung. Gleiche Ziele addieren sich.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum Ziel {
    // Forschung
    ForschungTempo,
    ForschungMedizin,
    ForschungKunst,
    // Fabriken
    FabrikJobs,
    LogistikJobs,
    FabrikEmission,
    ChemieEmission,
    KraftwerkEmission,
    BrancheTextil,
    Schichtdauer,
    // Wohnen
    HochhausPlaetze,
    // Zufriedenheit
    GlueckAlle,
    GlueckFabrik,
    GlueckArbeitnehmer,
    GlueckFrauen,
    GlueckPark,
    GlueckHochhaus,
    Sonne,
    WetterAerger,
    GlueckBoden,
    ArbeitslosAerger,
    AutomationAerger,
    UmzugAerger,
    PendelAerger,
    Ueberwachung,
    // Leben
    Lebensdauer,
    Mindestlebensdauer,
    Ruhestand,
    Zuzug,
    Emotes,
    Freizeitwege,
    // Verkehr und Umwelt
    BahnTempo,
    Stau,
    Autos,
    Bahnausbau,
    Luft,
    // Versorgung
    LagerFaktor,
    KraftwerkLeistung,
    Stromverbrauch,
    Muell,
    Duerre,
    // erst mit späteren Bausteinen wirksam
    Homeoffice,
    Nachtschicht,
    Bahnsteig,
    SchulPlaetze,
    Absolventen,
    Berufe,
    Freundschaften,
    SozialeMedien,
    Teilzeit,
    Abstimmung,
    Langsam,
    Krankheit,
    Impfprogramm,
    Quarantaene,
    KuenstlicheBefruchtung,
    Kino,
    Backstein,
    Kreativberufe,
    Verderb,
    Hitzetage,
    Rohstoffe,
    Entdeckung,
    Urteile,
    Vorwarnung,
    Rueckfall,
    Einsatz,
}

impl Ziel {
    /// `None` = wirkt schon; sonst der Baustein, mit dem das Ziel kommt.
    pub fn wartet_auf(self) -> Option<&'static str> {
        use Ziel::*;
        match self {
            SchulPlaetze | Absolventen | Berufe | Freundschaften | KuenstlicheBefruchtung => {
                Some("Einwohnerleben (B5)")
            }
            Kino | Kreativberufe => Some("einem späteren Ausbau (Gewerbe)"),
            Nachtschicht | Bahnsteig | Langsam | Backstein | Verderb | Hitzetage => {
                Some("einem späteren Ausbau")
            }
            _ => None,
        }
    }
}

/// Summenbedingung einer Stufe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Summe {
    /// mindestens n Stufen im genannten Zweig
    Zweig(Zweig, u8),
    /// mindestens n Stufen in jedem der 8 Zweige
    Jeder(u8),
}

#[derive(Debug, Clone, Serialize)]
pub struct Stage {
    pub id: &'static str,
    pub zweig: Zweig,
    /// Linie innerhalb des Zweigs; Versorgung hat „L“ (Landwirtschaft) und „I“ (Infrastruktur)
    pub linie: &'static str,
    pub nr: u8,
    pub name: &'static str,
    pub text: &'static str,
    /// Voraussetzungen außerhalb der eigenen Linie (Querverknüpfungen)
    pub braucht: &'static [&'static str],
    pub summe: Option<Summe>,
    #[serde(skip)]
    pub wirkung: &'static [(Ziel, f64)],
    /// schaltet dieses Gebäude frei (Katalogschlüssel)
    pub gebaeude: Option<&'static str>,
}

impl Stage {
    /// Vorgängerstufe in der eigenen Linie.
    pub fn vorgaenger(&self) -> Option<String> {
        (self.nr > 1).then(|| format!("{}{}", self.linie, self.nr - 1))
    }

    pub fn querverknuepft(&self) -> bool {
        !self.braucht.is_empty()
    }
}

use Ziel::*;
use Zweig::*;

#[allow(clippy::too_many_arguments)]
const fn s(
    id: &'static str,
    zweig: Zweig,
    linie: &'static str,
    nr: u8,
    name: &'static str,
    text: &'static str,
    braucht: &'static [&'static str],
    summe: Option<Summe>,
    wirkung: &'static [(Ziel, f64)],
    gebaeude: Option<&'static str>,
) -> Stage {
    Stage {
        id,
        zweig,
        linie,
        nr,
        name,
        text,
        braucht,
        summe,
        wirkung,
        gebaeude,
    }
}

/// Alle 83 Stufen. Ids: Zweigkürzel + Nummer (T Technik, S Soziales, M Medizin,
/// K Kunst, L Landwirtschaft, I Infrastruktur, U Umwelt, SI Sicherheit, V Verkehr).
#[rustfmt::skip]
pub const STAGES: &[Stage] = &[
    // Technik (Blau)
    s("T1", Technik, "T", 1, "Dampfmaschine", "Jede Fabrik bietet 10 % mehr Arbeitsplätze, stößt aber auch 10 % mehr CO₂ aus.", &[], None, &[(FabrikJobs, 0.10), (FabrikEmission, 0.10)], None),
    s("T2", Technik, "T", 2, "Webstühle", "Neue Branche „Textil“ im Eisenwerk. Günstigere Kleidung hebt das Glück aller Einwohner um 2.", &[], None, &[(BrancheTextil, 1.0), (GlueckAlle, 2.0)], None),
    s("T3", Technik, "T", 3, "Stahl", "Hochhäuser fassen 24 statt 20 Einwohner.", &[], None, &[(HochhausPlaetze, 4.0)], None),
    s("T4", Technik, "T", 4, "Elektrifizierung", "Ringbahn und Straßenbahn fahren 15 % schneller.", &[], None, &[(BahnTempo, 0.15)], None),
    s("T5", Technik, "T", 5, "Fließband", "Fabriken bieten weitere 15 % Arbeitsplätze. Glück der Fabrikarbeiter −3.", &[], None, &[(FabrikJobs, 0.15), (GlueckFabrik, -3.0)], None),
    s("T6", Technik, "T", 6, "Computer", "Büroberufe in Fabriken arbeiten zu 25 % im Homeoffice. Forschung 15 % schneller.", &["S2"], None, &[(Homeoffice, 0.25), (ForschungTempo, 0.15)], None),
    s("T7", Technik, "T", 7, "Internet", "Homeoffice für Büroberufe steigt auf 50 %. Weniger Pendelverkehr.", &[], None, &[(Homeoffice, 0.25)], None),
    s("T8", Technik, "T", 8, "KI (Künstliche Intelligenz)", "Intelligente Ampeln senken Stau um 20 %. Forschung weitere 25 % schneller.", &[], None, &[(Stau, -0.20), (ForschungTempo, 0.25)], None),
    s("T9", Technik, "T", 9, "Bio-Fertigung", "Fabriken im Chemiepark stoßen 25 % weniger CO₂ aus. Luftqualität steigt.", &["M5"], None, &[(ChemieEmission, -0.25)], None),
    s("T10", Technik, "T", 10, "Quanten-Computing", "Forschung weitere 50 % schneller. Wartezeit am Bahnsteig −20 %.", &[], Some(Summe::Zweig(Medizin, 5)), &[(ForschungTempo, 0.50), (Bahnsteig, -0.20)], None),
    s("T11", Technik, "T", 11, "Autonome Fertigung", "Fabriken brauchen 30 % weniger Arbeiter und produzieren nachts. Mehr Arbeitslose, außer Soziales ist weit erforscht.", &["I2"], None, &[(FabrikJobs, -0.30), (Nachtschicht, 1.0)], None),
    // Soziales (Grün)
    s("S1", Soziales, "S", 1, "Gewerkschaften", "Schichten in Fabriken eine Stunde kürzer. Glück aller Arbeitnehmer +3.", &["T1"], None, &[(Schichtdauer, -1.0), (GlueckArbeitnehmer, 3.0)], None),
    s("S2", Soziales, "S", 2, "Bildung", "Schulen bekommen 25 % mehr Plätze. Absolventen finden schneller eine Stelle.", &[], None, &[(SchulPlaetze, 0.25), (Absolventen, 1.0)], None),
    s("S3", Soziales, "S", 3, "Frauenbewegung", "Alle Berufe stehen beiden Geschlechtern gleich offen. Glück der Bewohnerinnen +3.", &[], None, &[(Berufe, 1.0), (GlueckFrauen, 3.0)], None),
    s("S4", Soziales, "S", 4, "Menschenrechte", "Zuzug +10 %. Gedankenblase „Abweisend“ seltener.", &[], None, &[(Zuzug, 0.10)], None),
    s("S5", Soziales, "S", 5, "Wohlfahrtsstaat", "Arbeitslose und Rentner fallen nicht mehr unter Glück 30.", &["M1"], None, &[(GlueckBoden, 30.0)], None),
    s("S6", Soziales, "S", 6, "Globalisierung", "Logistikpark +20 % Arbeitsplätze, mehr Lieferwagen. Gewerbe günstiger, Glück +1.", &["T5"], None, &[(LogistikJobs, 0.20), (GlueckAlle, 1.0)], None),
    s("S7", Soziales, "S", 7, "Social Media", "Gedankenblasen doppelt so oft. Glück schwankt stärker, Freundschaften leichter. Neue Informationsquelle Soziale Medien (Glaubwürdigkeit 20–40, Gerüchte möglich).", &["T7"], None, &[(Emotes, 1.0), (Freundschaften, 1.0), (SozialeMedien, 1.0)], None),
    s("S8", Soziales, "S", 8, "BGE (Bedingungsloses Grundeinkommen)", "Arbeitslose so zufrieden wie Berufstätige. 10 % gehen in Teilzeit und pendeln seltener.", &["T8"], None, &[(ArbeitslosAerger, -1.0), (Teilzeit, 0.10)], None),
    s("S9", Soziales, "S", 9, "KI-Ethik / Weltgemeinschaft", "Automatisierung durch KI und Autonome Fertigung kostet kein Glück mehr. Zuzug weitere +10 %.", &["T8"], None, &[(AutomationAerger, -1.0), (Zuzug, 0.10)], None),
    s("S10", Soziales, "S", 10, "Hybride Demokratie", "Einwohner stimmen über neue Straßenbahnstrecken ab. Ärger über Abriss und Umzug halbiert.", &["T7"], None, &[(Abstimmung, 1.0), (UmzugAerger, -0.5)], None),
    s("S11", Soziales, "S", 11, "Post-Arbeit-Gesellschaft", "Arbeitslosigkeit senkt das Glück nicht mehr. Freizeit im Park und Gewerbe, Glück +5.", &["T11", "L8"], None, &[(ArbeitslosAerger, -1.0), (GlueckAlle, 5.0)], None),
    // Medizin (Rot)
    s("M1", Medizin, "M", 1, "Hygiene", "Lebensdauer +5 %. Schaltet das Krankenhaus frei (Gegenmaßnahme Pandemie).", &[], None, &[(Lebensdauer, 0.05)], Some("krankenhaus")),
    s("M2", Medizin, "M", 2, "Impfungen", "Lebensdauer +5 %. Weniger Krankheitstage. Schaltet das Impfprogramm frei.", &[], None, &[(Lebensdauer, 0.05), (Krankheit, -0.2), (Impfprogramm, 1.0)], None),
    s("M3", Medizin, "M", 3, "Narkose", "Lebensdauer +2 %. Glück +1.", &[], None, &[(Lebensdauer, 0.02), (GlueckAlle, 1.0)], None),
    s("M4", Medizin, "M", 4, "Bakteriologie", "Lebensdauer +3 %. Krankheitsausfälle in Fabriken −20 %. Schaltet Quarantäne für ein Viertel frei.", &[], None, &[(Lebensdauer, 0.03), (Krankheit, -0.2), (Quarantaene, 1.0)], None),
    s("M5", Medizin, "M", 5, "Genetik", "Medizin-Forschung 10 % schneller. Schaltet die künstliche Befruchtung frei (Annahme).", &["S2"], None, &[(ForschungMedizin, 0.10), (KuenstlicheBefruchtung, 1.0)], None),
    s("M6", Medizin, "M", 6, "Antibiotika", "Lebensdauer +8 %.", &[], None, &[(Lebensdauer, 0.08)], None),
    s("M7", Medizin, "M", 7, "CT/MRT", "Lebensdauer +3 %. Ruhestand 5 Prozentpunkte später.", &["T6"], None, &[(Lebensdauer, 0.03), (Ruhestand, 0.05)], None),
    s("M8", Medizin, "M", 8, "Stammzellen", "Langsam-Faktor Älterer sinkt von 1,3 auf 1,15.", &[], None, &[(Langsam, -0.15)], None),
    s("M9", Medizin, "M", 9, "CRISPR / Gen-Editierung", "Lebensdauer +5 %. Glück +1.", &["T9"], None, &[(Lebensdauer, 0.05), (GlueckAlle, 1.0)], None),
    s("M10", Medizin, "M", 10, "Synthetisches Leben", "Fabriken im Chemiepark weitere 10 % weniger CO₂.", &["T9"], None, &[(ChemieEmission, -0.10)], None),
    s("M11", Medizin, "M", 11, "Personalisierte Medizin", "Mindestlebensdauer +10 %, Höchstdauer bleibt.", &["T8"], None, &[(Mindestlebensdauer, 0.10)], None),
    s("M12", Medizin, "M", 12, "Anti-Aging", "Lebensdauer +15 %. Ruhestand nochmals später.", &[], None, &[(Lebensdauer, 0.15), (Ruhestand, 0.05)], None),
    s("M13", Medizin, "M", 13, "Neuro-Prothetik", "Ältere gehen normal schnell (Langsam-Faktor 1,0).", &["T8"], None, &[(Langsam, -0.15)], None),
    // Kunst (Lila)
    s("K1", Kunst, "K", 1, "Romantik", "Wer am Park wohnt: Glück +2. Schaltet das Theater frei.", &[], None, &[(GlueckPark, 2.0)], Some("theater")),
    s("K2", Kunst, "K", 2, "Impressionismus", "Sonniges Wetter hebt das Glück doppelt so stark.", &[], None, &[(Sonne, 1.0)], None),
    s("K3", Kunst, "K", 3, "Photographie", "Zuzug +5 %. Schaltet das Museum frei.", &[], None, &[(Zuzug, 0.05)], Some("museum")),
    s("K4", Kunst, "K", 4, "Kinematographie", "Neue Gewerbeart „Kino“. Abends Ausgehen, Glück +2.", &["T4"], None, &[(Kino, 1.0), (GlueckAlle, 2.0)], None),
    s("K5", Kunst, "K", 5, "Rundfunk", "Wetterwarnungen: Regen und Hitze ärgern halb so sehr. Schaltet das Stadion frei (Übertragungen).", &["T4"], None, &[(WetterAerger, -0.5)], Some("stadion")),
    s("K6", Kunst, "K", 6, "Abstraktion", "Wohn- und Geschäftshäuser zufällig in roter Backstein-Variante.", &[], None, &[(Backstein, 1.0)], None),
    s("K7", Kunst, "K", 7, "Film/TV", "Abends zu Hause gemütlicher, Glück +2.", &[], None, &[(GlueckAlle, 2.0)], None),
    s("K8", Kunst, "K", 8, "Digitale Kunst", "Neue Kreativberufe, 50 % Homeoffice.", &["T6"], None, &[(Kreativberufe, 1.0)], None),
    s("K9", Kunst, "K", 9, "Generative KI", "Kunst-Forschung 20 % schneller. Glück der Kreativberufe −2.", &["T8"], None, &[(ForschungKunst, 0.20), (Kreativberufe, 1.0)], None),
    s("K10", Kunst, "K", 10, "Metaversum-Erlebnisse", "Freizeitwege 20 % seltener, weniger Abendverkehr.", &["T7"], None, &[(Freizeitwege, -0.20)], None),
    s("K11", Kunst, "K", 11, "KI-Kollaboration", "Forschung in allen Zweigen 10 % schneller.", &[], Some(Summe::Jeder(5)), &[(ForschungTempo, 0.10)], None),
    s("K12", Kunst, "K", 12, "VR/AR Immersion", "Fahrgäste ärgern sich nicht mehr über lange Fahrten.", &[], None, &[(PendelAerger, -1.0)], None),
    s("K13", Kunst, "K", 13, "Bio-Kunst", "Begrünte Dächer, mehr Bäume: Luftqualität +5 %.", &["U5"], None, &[(Luft, 0.05)], None),
    s("K14", Kunst, "K", 14, "Neuro-Ästhetik", "Hochhäuser auf Wohlbefinden gestaltet, Glück ihrer Bewohner +3.", &["M13"], None, &[(GlueckHochhaus, 3.0)], None),
    // Versorgung (Orange): Landwirtschaft
    s("L1", Versorgung, "L", 1, "Fruchtwechsel", "Ein Bauer ernährt 8 Einwohner.", &[], None, &[], None),
    s("L2", Versorgung, "L", 2, "Pflug und Zugtiere", "Ein Bauer ernährt 12 Einwohner.", &[], None, &[], None),
    s("L3", Versorgung, "L", 3, "Dünger", "Ein Bauer ernährt 16 Einwohner.", &[], None, &[], None),
    s("L4", Versorgung, "L", 4, "Bewässerung", "Ein Bauer ernährt 25 Einwohner.", &[], None, &[], None),
    s("L5", Versorgung, "L", 5, "Traktor", "Ein Bauer ernährt 50 Einwohner.", &["T5"], None, &[], None),
    s("L6", Versorgung, "L", 6, "Mähdrescher", "Ein Bauer ernährt 100 Einwohner.", &[], None, &[], None),
    s("L7", Versorgung, "L", 7, "Gewächshaus", "Ein Bauer ernährt 250 Einwohner.", &["T4"], None, &[], None),
    s("L8", Versorgung, "L", 8, "Agrarroboter", "Ein Bauer ernährt ein Sechstel der Höchstzahl an Einwohnern (6 Bauern reichen).", &["T11"], None, &[], None),
    // Versorgung (Orange): Infrastruktur
    s("I1", Versorgung, "I", 1, "Vorratshaltung", "Lager fassen doppelt so viel. Vorwarnung Hungersnot kommt früher.", &[], None, &[(LagerFaktor, 1.0), (Vorwarnung, 1.0)], None),
    s("I2", Versorgung, "I", 2, "Stromnetz-Ausbau", "Kraftwerkskapazität +25 %.", &["T4"], None, &[(KraftwerkLeistung, 0.25)], None),
    s("I3", Versorgung, "I", 3, "Reservekraftwerk", "Neues Gebäude, springt bei Stromausfall ein (Gegenmaßnahme).", &[], None, &[], Some("reservekraftwerk")),
    s("I4", Versorgung, "I", 4, "Kühlkette", "Nahrung verdirbt halb so schnell im Lager.", &["L4"], None, &[(Verderb, -0.5)], None),
    s("I5", Versorgung, "I", 5, "Intelligentes Stromnetz", "Stromverbrauch −10 %. Vorwarnung Stromausfall schon ab 80 % statt 90 % Auslastung.", &["T8"], None, &[(Stromverbrauch, -0.10), (Vorwarnung, 1.0)], None),
    // Umwelt (Türkis)
    s("U1", Umwelt, "U", 1, "Kanalisation", "Schaltet das Klärwerk frei (Gegenmaßnahme Verschmutzung). Wasser wird sauberer.", &["M1"], None, &[], Some("klaerwerk")),
    s("U2", Umwelt, "U", 2, "Mülltrennung", "Schaltet das Recyclingzentrum frei. Müllmenge −20 %.", &[], None, &[(Muell, -0.20)], Some("recyclingzentrum")),
    s("U3", Umwelt, "U", 3, "Filteranlagen", "Fabriken stoßen 20 % weniger CO₂ aus.", &["T5"], None, &[(FabrikEmission, -0.20)], None),
    s("U4", Umwelt, "U", 4, "Erneuerbare Energie", "Kraftwerk stößt 30 % weniger CO₂ aus.", &["I2"], None, &[(KraftwerkEmission, -0.30)], None),
    s("U5", Umwelt, "U", 5, "Stadtbegrünung", "Luftqualität +5 %. Wer am Park wohnt: Glück +1.", &["K1"], None, &[(Luft, 0.05), (GlueckPark, 1.0)], None),
    s("U6", Umwelt, "U", 6, "Luftreinigung (Wettertechnik)", "Schaltet den Luftreinigungsturm frei. Tage mit roter Luftqualität halbiert.", &["T4"], None, &[], Some("luftreinigungsturm")),
    s("U7", Umwelt, "U", 7, "Kreislaufwirtschaft", "Müllmenge weitere −30 %. Recycling liefert Rohstoffe an Fabriken.", &["T9"], None, &[(Muell, -0.30), (Rohstoffe, 0.10)], None),
    s("U8", Umwelt, "U", 8, "Wolkenimpfen (Wettertechnik)", "Ernteausfälle durch Dürre −50 %. Hitzetage seltener.", &["T8", "L4"], None, &[(Duerre, -0.5), (Hitzetage, -0.5)], None),
    // Sicherheit (Grau)
    s("SI1", Sicherheit, "SI", 1, "Streifendienst", "Entdeckung von Delikten +10 %.", &[], None, &[(Entdeckung, 0.10)], None),
    s("SI2", Sicherheit, "SI", 2, "Gerichtswesen", "Schaltet das Gericht frei. Entdeckte Täter werden verurteilt statt nur ermahnt.", &[], None, &[(Urteile, 1.0)], Some("gericht")),
    s("SI3", Sicherheit, "SI", 3, "Feuerwehr und Katastrophenschutz", "Schaltet die Feuerwache frei. Vorwarnzeit aller Katastrophen +1 Tag.", &[], None, &[(Vorwarnung, 1.0)], Some("feuerwache")),
    s("SI4", Sicherheit, "SI", 4, "Resozialisierung", "Rückfall nach Strafe −30 %.", &["S4"], None, &[(Rueckfall, -0.30)], None),
    s("SI5", Sicherheit, "SI", 5, "Kriminaltechnik", "Entdeckung von Delikten weitere +20 %.", &["M5"], None, &[(Entdeckung, 0.20)], None),
    s("SI6", Sicherheit, "SI", 6, "Einsatzleitstelle", "Polizei und Feuerwehr sind 25 % schneller am Einsatzort.", &["T6"], None, &[(Einsatz, 0.25)], None),
    s("SI7", Sicherheit, "SI", 7, "Frühwarnsystem", "Vorwarnzeit aller Katastrophen verdoppelt.", &["T7"], None, &[(Vorwarnung, 1.0)], None),
    s("SI8", Sicherheit, "SI", 8, "Vorhersagende Analyse", "Entdeckung weitere +15 %. Glück −1 durch Überwachung, entfällt mit Soziales 9 KI-Ethik.", &["T8"], None, &[(Entdeckung, 0.15), (Ueberwachung, -1.0)], None),
    // Verkehr (Gelb)
    s("V1", Verkehr, "V", 1, "Straßenausbau", "Straßen fassen 20 % mehr Autos, weniger Stau.", &[], None, &[(Stau, -0.20)], None),
    s("V2", Verkehr, "V", 2, "Bahnausbau", "Neue Bahnstrecken baubar, Bahn fährt häufiger.", &["T4"], None, &[(Bahnausbau, 2.0)], None),
    s("V3", Verkehr, "V", 3, "Verkehrsleitsystem", "Stau −10 %.", &["T6"], None, &[(Stau, -0.10)], None),
    s("V4", Verkehr, "V", 4, "Carsharing", "15 % weniger Autos in der Stadt.", &["T7"], None, &[(Autos, -0.15)], None),
    s("V5", Verkehr, "V", 5, "Autonome Fahrzeuge", "Stau weitere −25 %. Pendler ärgern sich weniger über Fahrzeit.", &["T8"], None, &[(Stau, -0.25), (PendelAerger, -0.5)], None),
];

/// Einwohner je Bauer nach der höchsten erforschten Landwirtschaftsstufe
/// (Start 5; L8 = Höchstzahl ÷ 6).
pub fn einwohner_je_bauer(stufe: u8, max_einwohner: f64) -> f64 {
    match stufe {
        0 => 5.0,
        1 => 8.0,
        2 => 12.0,
        3 => 16.0,
        4 => 25.0,
        5 => 50.0,
        6 => 100.0,
        7 => 250.0,
        _ => (max_einwohner / 6.0).max(250.0),
    }
}

pub fn get(id: &str) -> Option<&'static Stage> {
    STAGES.iter().find(|s| s.id == id)
}

/// Kosten einer Stufe in Forschungspunkten.
pub fn cost(stage: &Stage, grundkosten: f64, aufschlag_prozent: f64) -> f64 {
    let base = grundkosten * f64::from(stage.nr);
    if stage.querverknuepft() {
        (base * (1.0 + aufschlag_prozent / 100.0)).round()
    } else {
        base
    }
}

/// Zahl der erforschten Stufen je Zweig.
pub fn count_by_branch(done: &HashSet<&str>) -> HashMap<Zweig, u8> {
    let mut m: HashMap<Zweig, u8> = ZWEIGE.iter().map(|z| (*z, 0)).collect();
    for st in STAGES.iter().filter(|s| done.contains(s.id)) {
        *m.entry(st.zweig).or_default() += 1;
    }
    m
}

/// Fehlende Voraussetzungen als Text; leer = wählbar (oder schon erforscht).
pub fn missing(stage: &Stage, done: &HashSet<&str>) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(v) = stage.vorgaenger() {
        if !done.contains(v.as_str()) {
            out.push(label(&v));
        }
    }
    for b in stage.braucht {
        if !done.contains(b) {
            out.push(label(b));
        }
    }
    let counts = count_by_branch(done);
    match stage.summe {
        Some(Summe::Zweig(z, n)) if counts[&z] < n => {
            out.push(format!(
                "mindestens {n} Stufen {} ({} erforscht)",
                z.name(),
                counts[&z]
            ));
        }
        Some(Summe::Jeder(n)) => {
            let low: Vec<&str> = ZWEIGE
                .iter()
                .filter(|z| counts[z] < n)
                .map(|z| z.name())
                .collect();
            if !low.is_empty() {
                out.push(format!(
                    "mindestens {n} Stufen in jedem Zweig (fehlt: {})",
                    low.join(", ")
                ));
            }
        }
        _ => {}
    }
    out
}

/// „Technik 4 Elektrifizierung“
pub fn label(id: &str) -> String {
    match get(id) {
        Some(s) if s.zweig == Versorgung => format!("Versorgung {} {}", s.id, s.name),
        Some(s) => format!("{} {} {}", s.zweig.name(), s.nr, s.name),
        None => id.to_string(),
    }
}

/// Zahl der Stufen, die diese Stufe voraussetzen: die Folgestufe der eigenen Linie und
/// alle Querverknüpfungen auf sie (Selbststeuerung B10: „öffnet die meisten Stufen“).
pub fn oeffnet(id: &str) -> usize {
    STAGES
        .iter()
        .filter(|s| s.vorgaenger().as_deref() == Some(id) || s.braucht.contains(&id))
        .count()
}

/// Stufen, die jetzt gewählt werden können.
pub fn available(done: &HashSet<&str>) -> Vec<&'static Stage> {
    STAGES
        .iter()
        .filter(|s| !done.contains(s.id) && missing(s, done).is_empty())
        .collect()
}

/// Summe der Wirkungen je Ziel über alle erforschten Stufen.
pub fn effects(done: &HashSet<&str>) -> HashMap<Ziel, f64> {
    let mut m = HashMap::new();
    for st in STAGES.iter().filter(|s| done.contains(s.id)) {
        for (z, w) in st.wirkung {
            *m.entry(*z).or_insert(0.0) += w;
        }
    }
    m
}

/// Forschungstempo-Bonus für einen Zweig: allgemein höchstens +100 %,
/// Medizin höchstens +110 %, Kunst höchstens +120 % (Rückfrage R3-3).
pub fn tempo_bonus(eff: &HashMap<Ziel, f64>, zweig: Zweig) -> f64 {
    let all = eff
        .get(&Ziel::ForschungTempo)
        .copied()
        .unwrap_or(0.0)
        .min(1.0);
    match zweig {
        Medizin => (all + eff.get(&Ziel::ForschungMedizin).copied().unwrap_or(0.0)).min(1.1),
        Kunst => (all + eff.get(&Ziel::ForschungKunst).copied().unwrap_or(0.0)).min(1.2),
        _ => all,
    }
}

/// Prüft den Baum: eindeutige Ids, Voraussetzungen existieren, keine Zyklen.
pub fn validate() -> Result<(), String> {
    let mut ids = HashSet::new();
    for s in STAGES {
        if !ids.insert(s.id) {
            return Err(format!("Stufe {} doppelt", s.id));
        }
    }
    for s in STAGES {
        for p in s.braucht.iter().copied().chain(s.vorgaenger().as_deref()) {
            if !ids.contains(p) {
                return Err(format!("{} braucht unbekannte Stufe {p}", s.id));
            }
        }
    }
    // Kahn: alle Stufen müssen sich in eine Reihenfolge bringen lassen
    let mut done: HashSet<&str> = HashSet::new();
    loop {
        let next: Vec<&str> = STAGES
            .iter()
            .filter(|s| !done.contains(s.id))
            .filter(|s| {
                s.braucht.iter().all(|b| done.contains(b))
                    && s.vorgaenger().is_none_or(|v| done.contains(v.as_str()))
            })
            .map(|s| s.id)
            .collect();
        if next.is_empty() {
            break;
        }
        done.extend(next);
    }
    if done.len() != STAGES.len() {
        let stuck: Vec<&str> = STAGES
            .iter()
            .filter(|s| !done.contains(s.id))
            .map(|s| s.id)
            .collect();
        return Err(format!("Zyklus im Baum bei {}", stuck.join(", ")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(ids: &[&'static str]) -> HashSet<&'static str> {
        ids.iter().copied().collect()
    }

    /// Alle Stufen bis einschließlich Nummer `n` in einer Linie
    fn line_up_to(linie: &str, n: u8) -> Vec<&'static str> {
        STAGES
            .iter()
            .filter(|s| s.linie == linie && s.nr <= n)
            .map(|s| s.id)
            .collect()
    }

    mod validate {
        use super::*;

        #[test]
        fn tree_has_83_stages_and_no_cycles() {
            assert_eq!(STAGES.len(), 83);
            assert_eq!(validate(), Ok(()));
            let per = |z: Zweig| STAGES.iter().filter(|s| s.zweig == z).count();
            assert_eq!(
                [
                    per(Technik),
                    per(Soziales),
                    per(Medizin),
                    per(Kunst),
                    per(Versorgung),
                    per(Umwelt),
                    per(Sicherheit),
                    per(Verkehr)
                ],
                [11, 11, 13, 14, 13, 8, 8, 5]
            );
        }

        #[test]
        fn there_are_48_cross_links_33_from_technik() {
            let links: Vec<(&str, &str)> = STAGES
                .iter()
                .flat_map(|s| s.braucht.iter().map(move |b| (s.id, *b)))
                .collect();
            assert_eq!(links.len(), 48);
            let from_t = links
                .iter()
                .filter(|(_, b)| get(b).unwrap().zweig == Technik)
                .count();
            assert_eq!(from_t, 33);
        }
    }

    mod missing {
        use super::*;

        #[test]
        fn technik_11_needs_infrastructure_2() {
            let t11 = get("T11").unwrap();
            let mut done = set(&line_up_to("T", 10));
            done.extend(line_up_to("M", 5));
            done.extend(["S1", "S2"]);
            let m = missing(t11, &done);
            assert_eq!(m, vec!["Versorgung I2 Stromnetz-Ausbau".to_string()]);
            done.extend(["I1", "I2"]);
            assert!(missing(t11, &done).is_empty());
        }

        #[test]
        fn technik_10_is_locked_without_five_medizin_stages() {
            let t10 = get("T10").unwrap();
            let mut done = set(&line_up_to("T", 9));
            done.extend(["S1", "S2"]);
            done.extend(line_up_to("M", 4));
            let m = missing(t10, &done);
            assert_eq!(m.len(), 1);
            assert!(m[0].contains("mindestens 5 Stufen Medizin"), "{m:?}");
            done.insert("M5");
            assert!(missing(t10, &done).is_empty());
        }

        #[test]
        fn kunst_11_needs_five_stages_in_every_branch() {
            let k11 = get("K11").unwrap();
            // alles außer Verkehr ab Stufe 5
            let mut done: HashSet<&str> = STAGES
                .iter()
                .filter(|s| s.zweig != Verkehr && s.zweig != Kunst)
                .map(|s| s.id)
                .collect();
            done.extend(line_up_to("K", 10));
            done.extend(line_up_to("V", 4));
            let m = missing(k11, &done);
            assert_eq!(m.len(), 1);
            assert!(m[0].ends_with("(fehlt: Verkehr)"), "{m:?}");
            done.insert("V5");
            assert!(missing(k11, &done).is_empty());
        }

        #[test]
        fn predecessor_is_always_needed() {
            let done = set(&["T1"]);
            assert_eq!(
                missing(get("T3").unwrap(), &done),
                vec!["Technik 2 Webstühle".to_string()]
            );
            assert!(missing(get("T2").unwrap(), &done).is_empty());
        }
    }

    mod cost {
        use super::*;

        #[test]
        fn stage_cost_is_100_times_number() {
            assert_eq!(cost(get("T3").unwrap(), 100.0, 20.0), 300.0);
            assert_eq!(cost(get("L1").unwrap(), 100.0, 20.0), 100.0);
        }

        #[test]
        fn cross_link_costs_20_percent_more() {
            // Medizin 3 hat keine, Soziales 1 eine Querverknüpfung
            assert_eq!(cost(get("S1").unwrap(), 100.0, 20.0), 120.0);
            assert_eq!(cost(get("T11").unwrap(), 100.0, 20.0), 1320.0);
            // Summenbedingung allein ist keine Querverknüpfung
            assert_eq!(cost(get("T10").unwrap(), 100.0, 20.0), 1000.0);
            assert_eq!(cost(get("K14").unwrap(), 100.0, 20.0), 1680.0);
        }
    }

    mod tempo_bonus {
        use super::*;

        #[test]
        fn technik_6_8_10_and_kunst_11_give_plus_100_percent() {
            let mut done: HashSet<&str> = STAGES.iter().map(|s| s.id).collect();
            done.remove("K9");
            done.remove("M5");
            let eff = effects(&done);
            assert!((tempo_bonus(&eff, Technik) - 1.0).abs() < 1e-9);
            assert!((tempo_bonus(&eff, Medizin) - 1.0).abs() < 1e-9);
        }

        #[test]
        fn tempo_is_capped_per_branch() {
            let done: HashSet<&str> = STAGES.iter().map(|s| s.id).collect();
            let mut eff = effects(&done);
            *eff.get_mut(&Ziel::ForschungTempo).unwrap() += 0.5;
            assert_eq!(tempo_bonus(&eff, Technik), 1.0);
            assert!((tempo_bonus(&eff, Medizin) - 1.1).abs() < 1e-9);
            assert!((tempo_bonus(&eff, Kunst) - 1.2).abs() < 1e-9);
        }
    }

    mod available {
        use super::*;

        #[test]
        fn at_start_only_first_stages_without_links_are_free() {
            let ids: Vec<&str> = available(&HashSet::new()).iter().map(|s| s.id).collect();
            assert!(ids.iter().all(|id| get(id).unwrap().nr == 1));
            assert!(ids.contains(&"T1") && ids.contains(&"M1") && ids.contains(&"L1"));
            assert!(!ids.contains(&"S1"), "Soziales 1 braucht Technik 1");
            assert!(!ids.contains(&"U1"), "Umwelt 1 braucht Medizin 1");
            assert!(!ids.contains(&"T2"));
        }

        #[test]
        fn researched_stages_are_not_offered_again() {
            let done = set(&["T1"]);
            let ids: Vec<&str> = available(&done).iter().map(|s| s.id).collect();
            assert!(!ids.contains(&"T1"));
            assert!(ids.contains(&"T2") && ids.contains(&"S1"));
        }
    }

    mod einwohner_je_bauer {
        use super::*;

        #[test]
        fn follows_the_agriculture_table() {
            assert_eq!(einwohner_je_bauer(0, 5000.0), 5.0);
            assert_eq!(einwohner_je_bauer(4, 5000.0), 25.0);
            assert_eq!(einwohner_je_bauer(7, 5000.0), 250.0);
        }

        #[test]
        fn last_stage_feeds_a_sixth_of_the_maximum() {
            assert!((einwohner_je_bauer(8, 5000.0) - 833.33).abs() < 0.01);
            assert_eq!(einwohner_je_bauer(8, 600.0), 250.0);
        }
    }

    mod oeffnet {
        use super::*;

        #[test]
        fn counts_the_next_stage_and_cross_links() {
            // T1 öffnet T2 und alle Stufen, die T1 als Querverknüpfung brauchen
            let quer = STAGES.iter().filter(|s| s.braucht.contains(&"T1")).count();
            assert_eq!(oeffnet("T1"), 1 + quer);
        }

        #[test]
        fn the_last_stage_of_a_line_opens_only_cross_links() {
            let last = STAGES
                .iter()
                .filter(|s| s.linie == "T")
                .max_by_key(|s| s.nr)
                .unwrap();
            let quer = STAGES
                .iter()
                .filter(|s| s.braucht.contains(&last.id))
                .count();
            assert_eq!(oeffnet(last.id), quer);
            assert_eq!(oeffnet("gibt-es-nicht"), 0);
        }
    }

    mod wartet_auf {
        use super::*;

        #[test]
        fn wired_targets_have_no_waiting_note() {
            assert_eq!(Ziel::FabrikJobs.wartet_auf(), None);
            assert_eq!(Ziel::ForschungTempo.wartet_auf(), None);
            assert_eq!(Ziel::Teilzeit.wartet_auf(), None);
            assert_eq!(Ziel::AutomationAerger.wartet_auf(), None);
            assert_eq!(Ziel::Quarantaene.wartet_auf(), None);
            assert_eq!(Ziel::Vorwarnung.wartet_auf(), None);
        }

        #[test]
        fn later_targets_name_their_baustein() {
            assert!(Ziel::Kino.wartet_auf().unwrap().contains("Gewerbe"));
            assert_eq!(Ziel::Entdeckung.wartet_auf(), None);
            assert!(Ziel::SchulPlaetze.wartet_auf().unwrap().contains("B5"));
        }
    }
}
