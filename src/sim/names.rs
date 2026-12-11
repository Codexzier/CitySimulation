//! Namen, Berufe und Texte für die Einwohner.

pub const VORNAMEN_W: [&str; 40] = [
    "Anna",
    "Lena",
    "Marie",
    "Sophie",
    "Emma",
    "Mia",
    "Hannah",
    "Lea",
    "Laura",
    "Julia",
    "Sarah",
    "Lisa",
    "Katharina",
    "Johanna",
    "Clara",
    "Paula",
    "Greta",
    "Ida",
    "Frieda",
    "Nele",
    "Mila",
    "Ella",
    "Charlotte",
    "Helene",
    "Martha",
    "Ingrid",
    "Ursula",
    "Monika",
    "Sabine",
    "Petra",
    "Birgit",
    "Anja",
    "Jana",
    "Svenja",
    "Leonie",
    "Amelie",
    "Romy",
    "Luisa",
    "Selin",
    "Aylin",
];

pub const VORNAMEN_M: [&str; 40] = [
    "Lukas", "Jonas", "Leon", "Felix", "Paul", "Max", "Ben", "Elias", "Noah", "Finn", "Tim", "Jan",
    "Moritz", "Niklas", "Tobias", "David", "Simon", "Florian", "Matthias", "Stefan", "Thomas",
    "Michael", "Andreas", "Jürgen", "Klaus", "Peter", "Uwe", "Dieter", "Henrik", "Ole", "Emil",
    "Anton", "Karl", "Theo", "Mats", "Malte", "Johannes", "Can", "Milan", "Luca",
];

pub const NACHNAMEN: [&str; 51] = [
    "Müller",
    "Schmidt",
    "Schneider",
    "Fischer",
    "Weber",
    "Meyer",
    "Wagner",
    "Becker",
    "Schulz",
    "Hoffmann",
    "Schäfer",
    "Koch",
    "Bauer",
    "Richter",
    "Klein",
    "Wolf",
    "Schröder",
    "Neumann",
    "Schwarz",
    "Zimmermann",
    "Braun",
    "Krüger",
    "Hofmann",
    "Hartmann",
    "Lange",
    "Schmitt",
    "Werner",
    "Schmitz",
    "Krause",
    "Meier",
    "Lehmann",
    "Köhler",
    "Herrmann",
    "König",
    "Walter",
    "Mayer",
    "Huber",
    "Kaiser",
    "Fuchs",
    "Peters",
    "Lang",
    "Scholz",
    "Möller",
    "Weiß",
    "Jung",
    "Hahn",
    "Vogel",
    "Friedrich",
    "Keller",
    "Günther",
    "Yilmaz",
];

/// Branchen je Industrieviertel (Viertel-ID → Branchen)
pub fn branchen_je_viertel(d: usize) -> &'static [&'static str] {
    match d {
        1 => &["Metall", "Maschinenbau"],
        3 => &["Chemie", "Energie"],
        5 => &["Logistik", "Lebensmittel"],
        _ => &["Metall"],
    }
}

/// Berufe je Branche als (männlich, weiblich)
pub fn berufe(branche: &str) -> &'static [(&'static str, &'static str)] {
    match branche {
        "Metall" => &[
            ("Schweißer", "Schweißerin"),
            ("Schlosser", "Schlosserin"),
            ("Gießer", "Gießerin"),
            ("Industriemechaniker", "Industriemechanikerin"),
        ],
        "Maschinenbau" => &[
            ("Ingenieur", "Ingenieurin"),
            ("Mechatroniker", "Mechatronikerin"),
            ("Zerspanungsmechaniker", "Zerspanungsmechanikerin"),
            ("Konstrukteur", "Konstrukteurin"),
        ],
        "Chemie" => &[
            ("Chemikant", "Chemikantin"),
            ("Laborant", "Laborantin"),
            ("Pharmakant", "Pharmakantin"),
            ("Chemiker", "Chemikerin"),
        ],
        "Energie" => &[
            ("Anlagenführer", "Anlagenführerin"),
            ("Elektroniker", "Elektronikerin"),
            ("Energietechniker", "Energietechnikerin"),
        ],
        "Landwirtschaft" => &[
            ("Landwirt", "Landwirtin"),
            ("Gärtner", "Gärtnerin"),
            ("Tierwirt", "Tierwirtin"),
        ],
        "Lager" => &[
            ("Lagerist", "Lageristin"),
            ("Fachkraft für Lagerlogistik", "Fachkraft für Lagerlogistik"),
        ],
        "Wasser" => &[
            ("Anlagenmechaniker", "Anlagenmechanikerin"),
            (
                "Fachkraft für Wasserversorgung",
                "Fachkraft für Wasserversorgung",
            ),
            ("Müllwerker", "Müllwerkerin"),
        ],
        "Forschung" => &[
            ("Forscher", "Forscherin"),
            ("Laborant", "Laborantin"),
            ("Verwaltungsangestellter", "Verwaltungsangestellte"),
            ("Hausmeister", "Hausmeisterin"),
            ("Projektmanager", "Projektmanagerin"),
        ],
        "Gesundheit" => &[
            ("Arzt", "Ärztin"),
            ("Pfleger", "Pflegerin"),
            (
                "Medizinischer Fachangestellter",
                "Medizinische Fachangestellte",
            ),
        ],
        "Justiz" => &[
            ("Richter", "Richterin"),
            ("Justizfachangestellter", "Justizfachangestellte"),
        ],
        "Feuerwehr" => &[
            ("Feuerwehrmann", "Feuerwehrfrau"),
            ("Notfallsanitäter", "Notfallsanitäterin"),
        ],
        "Kultur" => &[
            ("Schauspieler", "Schauspielerin"),
            ("Kurator", "Kuratorin"),
            ("Bühnentechniker", "Bühnentechnikerin"),
        ],
        "Sport" => &[("Platzwart", "Platzwartin"), ("Trainer", "Trainerin")],
        "Umwelt" => &[
            ("Umwelttechniker", "Umwelttechnikerin"),
            ("Recyclingfachkraft", "Recyclingfachkraft"),
        ],
        "Bildung" => &[
            ("Lehrer", "Lehrerin"),
            ("Erzieher", "Erzieherin"),
            ("Hausmeister", "Hausmeisterin"),
            ("Dozent", "Dozentin"),
        ],
        "Verwaltung" => &[
            ("Verwaltungsfachangestellter", "Verwaltungsfachangestellte"),
            ("Standesbeamter", "Standesbeamtin"),
            ("Sachbearbeiter", "Sachbearbeiterin"),
        ],
        "Textil" => &[
            ("Weber", "Weberin"),
            ("Textiltechniker", "Textiltechnikerin"),
            ("Schneider", "Schneiderin"),
        ],
        "Logistik" => &[
            ("Lagerist", "Lageristin"),
            ("Staplerfahrer", "Staplerfahrerin"),
            ("Disponent", "Disponentin"),
            ("Berufskraftfahrer", "Berufskraftfahrerin"),
        ],
        _ => &[
            ("Bäcker", "Bäckerin"),
            ("Lebensmitteltechniker", "Lebensmitteltechnikerin"),
            ("Brauer", "Brauerin"),
            ("Koch", "Köchin"),
        ],
    }
}

pub fn betriebsnamen(branche: &str) -> &'static [&'static str] {
    match branche {
        "Metall" => &["Stahlwerk", "Gießerei", "Metallbau", "Walzwerk"],
        "Maschinenbau" => &["Maschinenfabrik", "Werkzeugbau", "Getriebewerk"],
        "Chemie" => &["Chemiewerk", "Pharmalabor", "Farbenfabrik"],
        "Energie" => &["Kraftwerk", "Heizkraftwerk", "Gaskraftwerk"],
        "Logistik" => &["Logistikzentrum", "Speditionslager", "Paketzentrum"],
        "Textil" => &["Weberei", "Spinnerei", "Textilwerk"],
        _ => &["Großbäckerei", "Brauerei", "Konservenfabrik"],
    }
}

/// Gedanken/Emotionen → Emote-Symbol aus dem Kenney-Paket (Reihenfolge wie bisher)
pub const EMOTES: [(&str, &str, &str); 13] = [
    ("verliebt", "hearts", "Verliebt"),
    ("liebeskummer", "heartBroken", "Liebeskummer"),
    ("enttaeuscht", "faceSad", "Enttäuscht"),
    ("singen", "music", "Singt"),
    ("freuen", "faceHappy", "Freut sich"),
    ("boese", "anger", "Böse"),
    ("schlafend", "sleeps", "Schläft"),
    ("schwitzend", "drops", "Schwitzt"),
    ("sorglos", "cash", "Sorglos"),
    ("entsetzt", "exclamations", "Entsetzt"),
    ("fragend", "question", "Fragend"),
    ("abweisend", "cross", "Abweisend"),
    ("benommen", "swirl", "Benommen"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_industry_district_has_professions_and_company_names() {
        for d in [1, 3, 5] {
            for b in branchen_je_viertel(d) {
                assert!(!berufe(b).is_empty());
                assert!(!betriebsnamen(b).is_empty());
            }
        }
    }

    #[test]
    fn emote_keys_are_unique() {
        let mut keys: Vec<&str> = EMOTES.iter().map(|e| e.0).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), EMOTES.len());
    }
}
