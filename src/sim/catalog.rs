//! Gebäudekatalog: jeder Gebäudetyp hat einen festen Schlüssel.
//!
//! Der Spielstand speichert nur Schlüssel und Variante. Ohne Kenney-Modell (oder
//! mit `GEBAEUDE_MODELLE=quader`) zeichnet der Browser einen Quader in Größe und
//! Farbe aus diesem Katalog. Anwendungen über die API bringen später eigene Modelle
//! mit. Schlüssel und Funktionen folgen den Spezifikationen „Einwohner“ (Katalog
//! für die API), „Versorgung“ (neue Gebäude) und „Technologiebaum“ (A2).

use super::model::{Building, BuildingKind};
use serde::Serialize;

/// Art eines Gebäudes (bestimmt Verhalten in der Simulation).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Art {
    Wohnen,
    Industrie,
    Versorgung,
    Oeffentlich,
    Kultur,
    Sicherheit,
}

impl Art {
    pub fn name(self) -> &'static str {
        match self {
            Art::Wohnen => "Wohnen",
            Art::Industrie => "Industrie",
            Art::Versorgung => "Versorgung",
            Art::Oeffentlich => "Öffentlich",
            Art::Kultur => "Kultur",
            Art::Sicherheit => "Sicherheit",
        }
    }
}

/// Ein Gebäudetyp.
#[derive(Debug, Clone, Serialize)]
pub struct BuildingType {
    pub key: &'static str,
    pub name: &'static str,
    pub art: Art,
    /// belegte Grundstücke (1 Grundstück = 2 × 2 Kacheln)
    pub grundstuecke: u8,
    /// Quader: Breite, Tiefe, Höhe in Kacheln
    pub quader: [f64; 3],
    /// Quaderfarbe
    pub farbe: &'static str,
    /// Baukosten in Talern (Startannahmen der Wirtschaft, B6)
    pub baukosten: Option<u32>,
    /// Arbeitsplätze (0 = keine; Fabriken richten sich nach dem Modell)
    pub jobs: u32,
    /// Bewohner höchstens (nur Wohnen)
    pub plaetze: u32,
    pub funktion: &'static str,
}

#[allow(clippy::too_many_arguments)]
const fn t(
    key: &'static str,
    name: &'static str,
    art: Art,
    grundstuecke: u8,
    quader: [f64; 3],
    farbe: &'static str,
    baukosten: Option<u32>,
    jobs: u32,
    plaetze: u32,
    funktion: &'static str,
) -> BuildingType {
    BuildingType {
        key,
        name,
        art,
        grundstuecke,
        quader,
        farbe,
        baukosten,
        jobs,
        plaetze,
        funktion,
    }
}

use Art::*;

/// Alle Gebäudetypen. Gebaut werden bisher Wohnen, Fabriken, Bauernhof, Lager,
/// Stadtwerke und Kraftwerk; die übrigen schaltet später der Technologiebaum frei.
#[rustfmt::skip]
pub const CATALOG: &[BuildingType] = &[
    t("wohnen_1", "Einfamilienhaus", Wohnen, 1, [1.2, 1.2, 0.9], "#e8d6b0", Some(1000), 0, 4, "1 Wohnung, bis 4 Personen"),
    t("wohnen_2", "Mehrfamilienhaus", Wohnen, 1, [1.4, 1.4, 1.6], "#d9b98c", Some(3000), 0, 10, "3 Wohnungen, bis 10 Personen"),
    t("wohnen_3", "Hochhaus", Wohnen, 1, [1.5, 1.5, 3.2], "#b8c4d6", Some(7000), 0, 20, "6 Wohnungen, bis 20 Personen"),
    t("fabrik_metall", "Fabrik Metall", Industrie, 1, [1.7, 1.4, 1.2], "#8d8f94", Some(5000), 0, 0, "Arbeitsplätze, Emission"),
    t("fabrik_maschinenbau", "Fabrik Maschinenbau", Industrie, 1, [1.7, 1.4, 1.1], "#7f8a99", Some(5500), 0, 0, "Arbeitsplätze, Emission"),
    t("fabrik_chemie", "Chemiewerk", Industrie, 1, [1.7, 1.4, 1.3], "#a39e7c", Some(6000), 0, 0, "Arbeitsplätze, Emission"),
    t("fabrik_energie", "Kraftwerk", Industrie, 1, [1.7, 1.5, 1.5], "#9b7d6a", Some(8000), 0, 0, "Strom für etwa 1000 Einwohner samt Arbeitsplätzen"),
    t("fabrik_logistik", "Lagerhalle", Industrie, 1, [1.8, 1.4, 1.0], "#a8927a", Some(4000), 0, 0, "Arbeitsplätze"),
    t("fabrik_textil", "Textilfabrik", Industrie, 1, [1.7, 1.4, 1.1], "#9c8fb0", Some(4500), 0, 0, "Arbeitsplätze, Emission (ab Technik 2 Webstühle)"),
    t("fabrik_lebensmittel", "Lebensmittelfabrik", Industrie, 1, [1.7, 1.4, 1.1], "#b59a6e", Some(4500), 0, 0, "verarbeitet die Ernte, zählt als Lager"),
    t("bauernhof", "Bauernhof", Versorgung, 1, [1.6, 1.6, 0.6], "#c9b458", Some(1500), 20, 0, "Arbeitsplatz der Bauern, Ernte"),
    t("lager", "Lager", Versorgung, 1, [1.6, 1.4, 1.0], "#c08a4a", Some(1200), 4, 0, "Nahrungsvorrat für 3 Tage"),
    t("stadtwerke", "Stadtwerke", Versorgung, 1, [1.5, 1.5, 1.2], "#5c9bd1", Some(3000), 6, 0, "Wasserversorgung"),
    t("reservekraftwerk", "Reservekraftwerk", Versorgung, 1, [1.4, 1.4, 1.2], "#8a6d5a", Some(2500), 5, 0, "Strom bei Überlast"),
    t("klaerwerk", "Klärwerk", Versorgung, 2, [3.4, 1.6, 0.7], "#4fa3a5", Some(2500), 10, 0, "Abwasser klären, Wasserverlust durch Verschmutzung aufheben"),
    t("recyclingzentrum", "Recyclingzentrum", Versorgung, 1, [1.6, 1.5, 1.0], "#6b9e5e", Some(1500), 15, 0, "nimmt den Müll auf"),
    t("luftreinigungsturm", "Luftreinigungsturm", Versorgung, 1, [0.8, 0.8, 2.6], "#9fd3c7", Some(2000), 2, 0, "senkt die Verschmutzung"),
    t("schule", "Schule", Oeffentlich, 1, [1.6, 1.0, 0.9], "#e3a857", Some(4000), 0, 0, "je 250 Schüler eine"),
    t("universitaet", "Universität", Oeffentlich, 1, [1.7, 1.0, 1.5], "#9ccf8f", Some(8000), 0, 0, "Studium"),
    t("universitaet_anbau", "Uni-Erweiterung", Oeffentlich, 1, [1.4, 1.0, 1.3], "#9ccf8f", Some(4000), 0, 0, "neben der Universität"),
    t("forschungszentrum", "Forschungszentrum", Oeffentlich, 1, [1.8, 1.5, 2.0], "#e0a96d", Some(10000), 0, 0, "Forschung, genau eines je Stadt"),
    t("rathaus", "Rathaus", Oeffentlich, 1, [1.2, 1.2, 3.0], "#d4c9a8", Some(5000), 0, 0, "Verwaltung, Politik, Adoptionsanträge"),
    t("gewerbe", "Laden oder Geschäft", Oeffentlich, 1, [1.0, 1.0, 1.3], "#8fc1e3", Some(1500), 0, 0, "Arbeitsplatz für Verkäufer"),
    t("buero", "Bürogebäude", Oeffentlich, 1, [1.3, 1.3, 2.0], "#a7b5c9", Some(4000), 0, 0, "Büroarbeitsplätze"),
    t("krankenhaus", "Krankenhaus", Oeffentlich, 2, [3.4, 1.6, 1.6], "#f2f2f2", Some(3000), 40, 0, "Gesundheit, gegen Pandemie"),
    t("polizei", "Polizei", Sicherheit, 1, [1.4, 1.2, 1.1], "#4a6fa5", Some(2500), 12, 0, "Entdeckung von Verstößen"),
    t("gericht", "Gericht", Sicherheit, 1, [1.5, 1.3, 1.4], "#b0a48a", Some(2000), 12, 0, "Urteile"),
    t("gefaengnis", "Gefängnis", Sicherheit, 1, [1.6, 1.6, 1.0], "#7a7a7a", Some(4000), 8, 0, "Haftstrafen"),
    t("feuerwache", "Feuerwache", Sicherheit, 1, [1.5, 1.3, 1.1], "#c84b3c", Some(1500), 12, 0, "Brandschutz"),
    t("sportplatz", "Sportplatz", Kultur, 1, [1.8, 1.8, 0.2], "#7cbf6a", Some(1000), 0, 0, "Vereine, Freizeit"),
    t("bibliothek", "Bibliothek", Kultur, 1, [1.3, 1.2, 1.2], "#b38fb8", Some(2000), 0, 0, "Bildung, Wissen"),
    t("theater", "Theater und Konzerthaus", Kultur, 1, [1.6, 1.4, 1.5], "#a05c8c", Some(1500), 15, 0, "Kultur"),
    t("museum", "Museum", Kultur, 1, [1.6, 1.3, 1.3], "#c7a6c9", Some(1500), 8, 0, "Kultur, Ansehen"),
    t("schwimmbad", "Schwimmbad", Kultur, 1, [1.7, 1.5, 0.6], "#6fc3e0", Some(2500), 0, 0, "Freizeit im Sommer"),
    t("stadion", "Stadion", Kultur, 4, [3.4, 3.4, 1.4], "#8c8c9e", Some(6000), 20, 0, "Großereignisse"),
    t("hobby_treffpunkt", "Vereinsheim", Kultur, 1, [1.2, 1.2, 0.8], "#d6b07a", Some(1000), 0, 0, "Treffpunkt für Hobbys"),
];

/// Gebäudetyp zu einem Schlüssel; unbekannte Schlüssel ergeben `None`.
pub fn get(key: &str) -> Option<&'static BuildingType> {
    CATALOG.iter().find(|b| b.key == key)
}

/// Fabrikschlüssel zur Branche.
pub fn factory_key(branche: &str) -> &'static str {
    match branche {
        "Maschinenbau" => "fabrik_maschinenbau",
        "Chemie" => "fabrik_chemie",
        "Energie" => "fabrik_energie",
        "Logistik" => "fabrik_logistik",
        "Lebensmittel" => "fabrik_lebensmittel",
        "Textil" => "fabrik_textil",
        _ => "fabrik_metall",
    }
}

/// Wohnschlüssel zur Stufe 1–3.
pub fn housing_key(level: u8) -> &'static str {
    match level {
        0 | 1 => "wohnen_1",
        2 => "wohnen_2",
        _ => "wohnen_3",
    }
}

fn letters(from: u8, to: u8) -> impl Iterator<Item = char> {
    (from..=to).map(char::from)
}

/// Schlüssel mit eigenem Modell (AiModellCreator, `Assets/modelle/<schlüssel>.glb`).
/// Ein eigenes Modell gilt für alle Varianten des Schlüssels; die Fabriken nutzen
/// damit nicht mehr die gemeinsamen Kenney-Industriemodelle.
#[rustfmt::skip]
pub const EIGENE_MODELLE: &[&str] = &[
    "bauernhof", "lager", "stadtwerke", "reservekraftwerk",
    "fabrik_metall", "fabrik_maschinenbau", "fabrik_chemie", "fabrik_energie",
    "fabrik_logistik", "fabrik_textil", "fabrik_lebensmittel",
    "klaerwerk", "recyclingzentrum", "luftreinigungsturm",
    "schule", "universitaet", "universitaet_anbau", "forschungszentrum", "rathaus",
    "gewerbe", "buero", "krankenhaus",
    "polizei", "gericht", "gefaengnis", "feuerwache",
    "sportplatz", "bibliothek", "theater", "museum", "schwimmbad", "stadion",
    "hobby_treffpunkt",
];

/// Modelle als Übergang (Variante = Index): eigenes Modell, sonst Kenney-Kits. Leer = immer Quader.
pub fn legacy_pool(key: &str) -> Vec<String> {
    if EIGENE_MODELLE.contains(&key) {
        return vec![format!("eigen/{key}")];
    }
    kenney_pool(key)
}

/// Kenney-Modelle je Schlüssel (Variante = Index). Bei Fabriken nur noch für alte
/// Spielstände, damit deren Variante beim Laden erhalten bleibt.
fn kenney_pool(key: &str) -> Vec<String> {
    match key {
        "wohnen_1" => letters(b'a', b'u')
            .map(|c| format!("suburban/building-type-{c}"))
            .collect(),
        "wohnen_2" => letters(b'a', b'k')
            .map(|c| format!("commercial/building-{c}"))
            .collect(),
        "wohnen_3" => letters(b'a', b'e')
            .map(|c| format!("commercial/building-skyscraper-{c}"))
            .chain([
                "commercial/building-l".into(),
                "commercial/building-m".into(),
            ])
            .collect(),
        k if k.starts_with("fabrik_") => letters(b'a', b't')
            .map(|c| format!("industrial/building-{c}"))
            .collect(),
        _ => Vec::new(),
    }
}

/// Varianten, die für neue Gebäude gewählt werden. Schule (e), Universität (k, j)
/// und Rathaus (Hochhaus m) sind laut Gebäude-Doc für Sondergebäude reserviert.
pub fn new_variants(key: &str) -> Vec<u8> {
    let pool = legacy_pool(key).len() as u8;
    let reserved: &[u8] = match key {
        "wohnen_2" => &[4, 9, 10], // e, j, k
        "wohnen_3" => &[6],        // building-m
        _ => &[],
    };
    (0..pool).filter(|v| !reserved.contains(v)).collect()
}

/// Modellpfad für Schlüssel und Variante, falls es ein Modell gibt. Eigene Modelle
/// gelten für jede Variante, auch für Fabriken aus Spielständen mit Kenney-Variante.
pub fn legacy_model(key: &str, variante: u8) -> Option<String> {
    if EIGENE_MODELLE.contains(&key) {
        return Some(format!("eigen/{key}"));
    }
    legacy_pool(key).into_iter().nth(variante as usize)
}

/// Variante eines alten Modellpfads (Spielstände vor dem Katalog), auch eines
/// Kenney-Modells bei Schlüsseln, die inzwischen ein eigenes Modell haben.
pub fn variant_of_model(key: &str, model: &str) -> Option<u8> {
    let find = |pool: Vec<String>| pool.iter().position(|m| m == model).map(|i| i as u8);
    find(legacy_pool(key)).or_else(|| find(kenney_pool(key)))
}

impl BuildingType {
    /// Verhalten in der Simulation; `None` = Gebäudeart wird noch nicht simuliert.
    pub fn kind(&self) -> Option<BuildingKind> {
        match self.art {
            Art::Wohnen => Some(BuildingKind::Wohnen),
            Art::Industrie => Some(BuildingKind::Industrie),
            Art::Versorgung => Some(BuildingKind::Versorgung),
            Art::Oeffentlich | Art::Kultur | Art::Sicherheit => Some(BuildingKind::Oeffentlich),
        }
    }
}

/// Prüft ein geladenes Gebäude gegen den Katalog. Ältere Spielstände ohne
/// Schlüssel bekommen ihn aus Art, Stufe und Branche, die Variante aus dem
/// Modellpfad. Unbekannte Schlüssel und unpassende Arten werden abgelehnt.
pub fn migrate(b: &mut Building) -> Result<(), String> {
    if b.key.is_empty() {
        let key = match b.kind {
            BuildingKind::Wohnen => housing_key(b.level),
            BuildingKind::Industrie => factory_key(b.branche.as_deref().unwrap_or("")),
            BuildingKind::Versorgung | BuildingKind::Oeffentlich => {
                return Err(format!("Gebäude {} ohne Gebäudeschlüssel", b.id))
            }
        };
        b.key = key.to_string();
        b.variante = b
            .model
            .as_deref()
            .and_then(|m| variant_of_model(key, m))
            .unwrap_or(0);
    }
    b.model = None;
    let typ = get(&b.key).ok_or(format!(
        "unbekannter Gebäudeschlüssel \"{}\" (Gebäude {})",
        b.key, b.id
    ))?;
    if typ.kind() != Some(b.kind) {
        return Err(format!(
            "Gebäude {}: Schlüssel {} passt nicht zur Art {:?}",
            b.id, b.key, b.kind
        ));
    }
    if b.extra.len() + 1 != usize::from(typ.grundstuecke.max(1)) {
        return Err(format!(
            "Gebäude {}: {} braucht {} Grundstücke",
            b.id, b.key, typ.grundstuecke
        ));
    }
    Ok(())
}

/// Kurzform für den Browser: Schlüssel, Name, Art und Quader.
#[derive(Debug, Clone, Serialize)]
pub struct ClientType {
    pub key: &'static str,
    pub name: &'static str,
    pub art: Art,
    pub q: [f64; 3],
    pub farbe: &'static str,
}

pub fn client_catalog() -> Vec<ClientType> {
    CATALOG
        .iter()
        .map(|b| ClientType {
            key: b.key,
            name: b.name,
            art: b.art,
            q: b.quader,
            farbe: b.farbe,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    mod catalog {
        use super::*;

        #[test]
        fn keys_are_unique_and_lowercase() {
            let mut seen = HashSet::new();
            for b in CATALOG {
                assert!(seen.insert(b.key), "Schlüssel doppelt: {}", b.key);
                assert!(
                    b.key
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || c == '_' || c.is_ascii_digit()),
                    "Schlüssel {} nur Kleinbuchstaben, Ziffern, _",
                    b.key
                );
            }
        }

        #[test]
        fn box_fits_the_plots_and_has_height() {
            for b in CATALOG {
                let [w, d, h] = b.quader;
                assert!(h > 0.0, "{}", b.key);
                // 1 Grundstück = 2 × 2 Kacheln; mehrere liegen nebeneinander
                assert!(w * d <= 4.0 * f64::from(b.grundstuecke) + 1e-9, "{}", b.key);
                assert!(b.farbe.starts_with('#') && b.farbe.len() == 7, "{}", b.key);
            }
        }
    }

    mod get {
        use super::*;

        #[test]
        fn finds_known_key() {
            let b = get("bauernhof").unwrap();
            assert_eq!(b.art, Art::Versorgung);
            assert_eq!(b.jobs, 20);
        }

        #[test]
        fn rejects_unknown_key() {
            assert!(get("raumhafen").is_none());
            assert!(get("").is_none());
        }
    }

    mod legacy_model {
        use super::*;

        #[test]
        fn maps_variant_to_kenney_model_and_back() {
            let m = legacy_model("wohnen_2", 3).unwrap();
            assert_eq!(m, "commercial/building-d");
            assert_eq!(variant_of_model("wohnen_2", &m), Some(3));
            assert_eq!(
                legacy_model("fabrik_chemie", 19).as_deref(),
                Some("eigen/fabrik_chemie")
            );
        }

        #[test]
        fn own_models_map_to_eigen_kit() {
            assert_eq!(
                legacy_model("bauernhof", 0).as_deref(),
                Some("eigen/bauernhof")
            );
            assert_eq!(
                legacy_model("reservekraftwerk", 0).as_deref(),
                Some("eigen/reservekraftwerk")
            );
            assert_eq!(
                legacy_model("klaerwerk", 0).as_deref(),
                Some("eigen/klaerwerk")
            );
            assert_eq!(legacy_model("lager", 1).as_deref(), Some("eigen/lager"));
            assert_eq!(variant_of_model("stadtwerke", "eigen/stadtwerke"), Some(0));
        }

        #[test]
        fn factories_from_old_saves_keep_a_model() {
            // Spielstände mit Kenney-Variante 0 bis 19 zeigen das eigene Fabrikmodell
            assert_eq!(
                legacy_model("fabrik_chemie", 7).as_deref(),
                Some("eigen/fabrik_chemie")
            );
            assert_eq!(
                variant_of_model("fabrik_metall", "industrial/building-c"),
                Some(2)
            );
        }

        #[test]
        fn every_catalog_type_has_a_model() {
            for b in CATALOG {
                assert!(legacy_model(b.key, 0).is_some(), "{} ohne Modell", b.key);
            }
        }

        #[test]
        fn unknown_variants_and_keys_have_no_model() {
            assert_eq!(legacy_model("unbekannt", 0), None);
            assert_eq!(legacy_model("wohnen_1", 200), None);
            assert_eq!(variant_of_model("wohnen_1", "commercial/building-a"), None);
        }
    }

    mod new_variants {
        use super::*;

        #[test]
        fn reserved_models_are_not_chosen() {
            let v = new_variants("wohnen_2");
            assert_eq!(v.len(), 8);
            assert!(!v.contains(&4) && !v.contains(&9) && !v.contains(&10));
            assert!(!new_variants("wohnen_3").contains(&6));
        }

        #[test]
        fn own_models_have_one_variant() {
            assert!(new_variants("unbekannt").is_empty());
            assert_eq!(new_variants("lager"), vec![0]);
            assert_eq!(new_variants("fabrik_metall"), vec![0]);
            assert_eq!(new_variants("wohnen_1").len(), 21);
        }
    }

    mod migrate {
        use super::*;

        fn building(kind: BuildingKind, level: u8) -> Building {
            Building {
                id: 1,
                kind,
                plot: 0,
                d: 0,
                level,
                key: String::new(),
                variante: 0,
                model: None,
                bewohner: Vec::new(),
                arbeiter: Vec::new(),
                jobs: 0,
                anwesend: 0,
                gebaut: 0.0,
                adresse: String::new(),
                umgebaut: None,
                branche: None,
                name: None,
                extra: Vec::new(),
            }
        }

        #[test]
        fn old_model_path_becomes_key_and_variant() {
            let mut b = building(BuildingKind::Wohnen, 3);
            b.model = Some("commercial/building-l".into());
            migrate(&mut b).unwrap();
            assert_eq!((b.key.as_str(), b.variante), ("wohnen_3", 5));
            assert_eq!(b.model, None);
            let mut f = building(BuildingKind::Industrie, 1);
            f.branche = Some("Energie".into());
            f.model = Some("industrial/building-c".into());
            migrate(&mut f).unwrap();
            assert_eq!((f.key.as_str(), f.variante), ("fabrik_energie", 2));
        }

        #[test]
        fn unknown_key_is_rejected() {
            let mut b = building(BuildingKind::Wohnen, 1);
            b.key = "raumhafen".into();
            let err = migrate(&mut b).unwrap_err();
            assert!(err.contains("unbekannter Gebäudeschlüssel"), "{err}");
        }

        #[test]
        fn key_of_other_kind_is_rejected() {
            let mut b = building(BuildingKind::Wohnen, 1);
            b.key = "bauernhof".into();
            assert!(migrate(&mut b).is_err());
            let mut v = building(BuildingKind::Versorgung, 1);
            assert!(
                migrate(&mut v).is_err(),
                "Versorgung braucht einen Schlüssel"
            );
            v.key = "bauernhof".into();
            assert!(migrate(&mut v).is_ok());
        }
    }

    mod keys {
        use super::*;

        #[test]
        fn factory_and_housing_keys_exist_in_catalog() {
            for br in [
                "Metall",
                "Maschinenbau",
                "Chemie",
                "Energie",
                "Logistik",
                "Lebensmittel",
            ] {
                assert!(get(factory_key(br)).is_some(), "{br}");
            }
            for l in 1..=3 {
                assert_eq!(get(housing_key(l)).unwrap().art, Art::Wohnen);
            }
        }

        #[test]
        fn unknown_branch_falls_back_to_metal() {
            assert_eq!(factory_key("Unbekannt"), "fabrik_metall");
            assert_eq!(housing_key(9), "wohnen_3");
        }
    }
}
