//! Täglicher Export der Ergebnisse (JSON + SVG-Karte), z. B. für eine GitHub-Seite.

use crate::sim::model::BuildingKind;
use crate::sim::world::DISTRICTS;
use crate::sim::{iso, Simulation};
use chrono::{NaiveDate, NaiveDateTime, Timelike};
use serde::Serialize;
use serde_json::{json, Value};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

pub const FILES: [&str; 5] = [
    "stadt_aktuell.json",
    "stadt_historie.json",
    "stadt_ereignisse.json",
    "stadt_karte.svg",
    "stadt_endauswertung.json",
];

/// Ergebnis eines Exports.
#[derive(Debug, Clone, Serialize)]
pub struct ExportResult {
    pub dir: String,
    pub files: Vec<String>,
}

fn escape_xml(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    for c in t.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
    out
}

/// Karte der Stadt als SVG (1 Einheit = 1 Kachel).
pub fn build_svg(sim: &Simulation) -> String {
    let w = &sim.world;
    let s = w.size;
    let h = s as f64 / 2.0;
    let mut out = String::with_capacity(64 * 1024);
    let _ = writeln!(
        out,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {s} {s}\" width=\"{}\" height=\"{}\">",
        s * 10,
        s * 10
    );
    let _ = writeln!(
        out,
        "<title>{} – Tag {}</title>",
        escape_xml(&sim.cfg.stadt_name),
        sim.day_index() + 1
    );
    let _ = writeln!(out, "<rect width=\"{s}\" height=\"{s}\" fill=\"#a7d08c\"/>");
    // Viertel leicht einfärben
    for p in &w.plots {
        let fill = if DISTRICTS[p.district].typ == "wohnen" {
            "#b9dc9f"
        } else {
            "#c9c4b5"
        };
        let _ = writeln!(
            out,
            "<rect x=\"{}\" y=\"{}\" width=\"2\" height=\"2\" fill=\"{fill}\"/>",
            p.x + h - 1.0,
            p.z + h - 1.0
        );
    }
    for &k in &w.park_tiles {
        let _ = writeln!(
            out,
            "<rect x=\"{}\" y=\"{}\" width=\"1\" height=\"1\" fill=\"#6fb35f\"/>",
            k % s,
            k / s
        );
    }
    // Straßen
    let mut roads = String::new();
    for (k, &a) in w.road_active.iter().enumerate() {
        if a != 0 {
            let _ = write!(roads, "M{} {}h1v1h-1z", k % s, k / s);
        }
    }
    if !roads.is_empty() {
        let _ = writeln!(out, "<path d=\"{roads}\" fill=\"#5d6470\"/>");
    }
    // Gebäude
    for b in sim.buildings.values() {
        // große Gebäude: je Grundstück ein Feld
        for pid in std::iter::once(&b.plot).chain(&b.extra) {
            let p = &w.plots[*pid];
            let (color, size) = match b.kind {
                BuildingKind::Wohnen => {
                    let i = (b.level.clamp(1, 3) - 1) as usize;
                    (["#7cc47a", "#5b9bd5", "#2f5f9e"][i], [1.2, 1.35, 1.5][i])
                }
                BuildingKind::Industrie => ("#9a8f7e", 1.6),
                BuildingKind::Versorgung | BuildingKind::Oeffentlich => (
                    crate::sim::catalog::get(&b.key).map_or("#c9b458", |t| t.farbe),
                    1.5,
                ),
            };
            let _ = writeln!(
            out,
            "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{size}\" height=\"{size}\" rx=\"0.15\" fill=\"{color}\"/>",
            p.x + h - size / 2.0,
            p.z + h - size / 2.0
        );
        }
    }
    // Gleise und Haltestellen
    for line in &sim.transit.lines {
        for tr in &line.tracks {
            let pts: Vec<String> = tr
                .chunks_exact(2)
                .map(|c| format!("{:.2},{:.2}", c[0] + h, c[1] + h))
                .collect();
            let _ = writeln!(
                out,
                "<polyline points=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"0.25\"/>",
                pts.join(" "),
                line.color
            );
        }
    }
    for st in &sim.transit.stations {
        let _ = writeln!(
            out,
            "<circle cx=\"{:.2}\" cy=\"{:.2}\" r=\"0.55\" fill=\"#fff\" stroke=\"#222\" stroke-width=\"0.15\"/>",
            st.x + h,
            st.z + h
        );
    }
    out.push_str("</svg>");
    out
}

/// JSON wie `JSON.stringify(x, null, 1)`.
fn pretty(v: &Value) -> String {
    let mut buf = Vec::new();
    let fmt = serde_json::ser::PrettyFormatter::with_indent(b" ");
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, fmt);
    let _ = v.serialize(&mut ser);
    String::from_utf8(buf).unwrap_or_default()
}

/// Inhalte aller Exportdateien (Name, Text). Braucht die gesperrte Simulation nur kurz.
pub fn export_files(sim: &Simulation) -> Vec<(&'static str, String)> {
    let st = serde_json::to_value(sim.compute_stats()).unwrap_or(Value::Null);
    let aktualisiert = iso(sim.clock.now());
    let geb = &st["bebauung"];
    let alter = &st["alter"];
    let trams: Vec<&str> = sim
        .transit
        .lines
        .iter()
        .filter(|l| l.kind == crate::sim::transit::LineKind::Tram)
        .map(|l| l.name.as_str())
        .collect();
    let aktuell = json!({
        "stadt": sim.cfg.stadt_name,
        "aktualisiert": aktualisiert,
        "gegruendet": sim.founded,
        "tag": st["zeit"]["tag"],
        "jahr": st["zeit"]["jahr"],
        "jahreszeit": st["zeit"]["jahreszeit"],
        "einwohner": st["einwohner"],
        "bei_der_arbeit": st["arbeit"],
        "zuhause": st["zuhause"],
        "unterwegs": st["unterwegs"],
        "arbeitslose": st["arbeitslose"],
        "rentner": st["rentner"],
        "zufriedenheit": st["zufriedenheit"],
        "luftqualitaet": st["luft"]["index"],
        "luftqualitaet_text": st["luft"]["text"],
        "emission_kg_h": st["emission"]["kgH"],
        "lebensphasen": {
            "kinder": alter[0], "schueler": alter[1], "azubis_studierende": alter[2],
            "berufstaetige": alter[3], "rentner": alter[4]
        },
        "leben": st["leben"],
        "gebaeude": {
            "einfamilienhaeuser": geb["wohngebaeude"][0],
            "mehrfamilienhaeuser": geb["wohngebaeude"][1],
            "hochhaeuser": geb["wohngebaeude"][2],
            "fabriken": geb["industrie"],
            "bebauung_prozent": geb["prozent"],
            "einwohner_je_gebaeude": geb["dichte"],
        },
        "verkehr_prozent": {
            "zu_fuss": st["verkehr"]["fuss"], "auto": st["verkehr"]["auto"], "bahn": st["verkehr"]["bahn"]
        },
        "strassenbahnlinien": trams,
        "wetter": {
            "temperatur": st["wetter"]["temp"],
            "beschreibung": st["wetter"]["text"],
            "quelle": st["wetter"]["quelle"],
            "jahreszeit": st["wetter"]["jahreszeit"],
        },
        "leistung": st["leistung"],
        "wirtschaft": st["wirtschaft"],
        "katastrophen": st["katastrophen"],
        "kriminalitaet": st["kriminalitaet"],
        "politik": st["politik"],
    });
    let historie = json!({
        "stadt": sim.cfg.stadt_name,
        "aktualisiert": aktualisiert,
        "tage": sim.history.tage,
    });
    let start = sim.news.len().saturating_sub(50);
    let news: Vec<_> = sim.news[start..].iter().rev().collect();
    let ereignisse = json!({ "aktualisiert": aktualisiert, "ereignisse": news });
    vec![
        (FILES[0], pretty(&aktuell)),
        (FILES[1], pretty(&historie)),
        (FILES[2], pretty(&ereignisse)),
        (FILES[3], build_svg(sim)),
        (FILES[4], pretty(&sim.final_report())),
    ]
}

pub fn export_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("export")
}

/// Exportordner einer Stadt: die erste Stadt wie bisher `<daten>/export`, weitere
/// Städte `<daten>/export/stadt-<nr>`.
pub fn city_export_dir(data_dir: &Path, id: u32, first: bool) -> PathBuf {
    if first {
        export_dir(data_dir)
    } else {
        export_dir(data_dir).join(format!("stadt-{id}"))
    }
}

/// Schreibt die Dateien atomar nach `<daten>/export`.
pub fn write_files(data_dir: &Path, files: &[(&str, String)]) -> std::io::Result<ExportResult> {
    write_files_to(&export_dir(data_dir), files)
}

/// Schreibt die Dateien atomar in den Ordner `dir`.
pub fn write_files_to(dir: &Path, files: &[(&str, String)]) -> std::io::Result<ExportResult> {
    let dir = dir.to_path_buf();
    std::fs::create_dir_all(&dir)?;
    for (name, content) in files {
        let target = dir.join(name);
        let tmp = dir.join(format!("{name}.tmp"));
        std::fs::write(&tmp, content)?;
        std::fs::rename(&tmp, &target)?;
    }
    Ok(ExportResult {
        dir: dir.to_string_lossy().into_owned(),
        files: files.iter().map(|(n, _)| n.to_string()).collect(),
    })
}

/// Tägliche Exportzeit (lokale Uhrzeit, „HH:MM“), einmal pro Tag.
#[derive(Debug, Clone)]
pub struct ExportSchedule {
    hh: u32,
    mm: u32,
    last_date: Option<NaiveDate>,
}

impl ExportSchedule {
    /// Ungültige Angaben ergeben den Standard 00:05 Uhr.
    pub fn new(time: &str) -> Self {
        let mut it = time.split(':').map(|x| x.trim().parse::<u32>().ok());
        let hh = it.next().flatten().filter(|h| *h < 24);
        let mm = it.next().flatten().filter(|m| *m < 60);
        let (hh, mm) = match (hh, mm) {
            (Some(h), Some(m)) => (h, m),
            _ => (0, 5),
        };
        Self {
            hh,
            mm,
            last_date: None,
        }
    }

    /// Wird alle 30 s gefragt: true genau einmal in der Exportminute jedes Tages.
    pub fn due(&mut self, now: NaiveDateTime) -> bool {
        let date = now.date();
        if now.hour() == self.hh && now.minute() == self.mm && self.last_date != Some(date) {
            self.last_date = Some(date);
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::testutil::sim;

    mod build_svg {
        use super::*;

        #[test]
        fn contains_map_roads_buildings_and_stations() {
            let s = sim(4);
            let svg = build_svg(&s);
            assert!(svg.starts_with("<svg xmlns=\"http://www.w3.org/2000/svg\""));
            assert!(svg.ends_with("</svg>"));
            assert!(svg.contains("<title>Teststadt – Tag 1</title>"));
            assert!(svg.contains("fill=\"#5d6470\""), "Straßen");
            assert!(svg.contains("fill=\"#9a8f7e\""), "Fabriken");
            assert_eq!(svg.matches("<circle").count(), s.transit.stations.len());
        }

        #[test]
        fn escapes_city_name() {
            let mut s = sim(4);
            s.cfg.stadt_name = "A<&>\"B".into();
            assert!(build_svg(&s).contains("<title>A&lt;&amp;&gt;&quot;B – Tag 1</title>"));
        }
    }

    mod export_files {
        use super::*;

        #[test]
        fn produces_five_files_with_expected_fields() {
            let s = sim(4);
            let files = export_files(&s);
            assert_eq!(
                files.iter().map(|f| f.0).collect::<Vec<_>>(),
                FILES.to_vec()
            );
            let aktuell: Value = serde_json::from_str(&files[0].1).unwrap();
            assert_eq!(aktuell["stadt"], "Teststadt");
            assert_eq!(aktuell["einwohner"], s.residents.len());
            assert_eq!(aktuell["wetter"]["quelle"], "zufall");
            assert!(aktuell["gebaeude"]["fabriken"].as_u64().unwrap() >= 3);
            assert_eq!(aktuell["wirtschaft"]["system"], "kommunismus");
            assert!(aktuell["wirtschaft"]["bip"].is_number());
            assert!(aktuell["wirtschaft"]["kasse"].is_number());
            assert_eq!(
                aktuell["katastrophen"]["lagen"].as_array().unwrap().len(),
                4
            );
            assert!(
                files[0].1.contains("\n \"stadt\""),
                "Einrückung mit einem Leerzeichen"
            );
            let hist: Value = serde_json::from_str(&files[1].1).unwrap();
            assert!(hist["tage"].is_array());
        }

        #[test]
        fn lists_newest_events_first_and_at_most_fifty() {
            let mut s = sim(4);
            for i in 0..60 {
                s.push_news(crate::sim::model::Kat::Stadt, format!("Meldung {i}"));
            }
            let files = export_files(&s);
            let ev: Value = serde_json::from_str(&files[2].1).unwrap();
            let list = ev["ereignisse"].as_array().unwrap();
            assert_eq!(list.len(), 50);
            assert_eq!(list[0]["text"], "Meldung 59");
        }
    }

    mod city_export_dir {
        use super::*;

        #[test]
        fn first_city_keeps_the_old_folder() {
            let d = Path::new("/daten");
            assert_eq!(city_export_dir(d, 1, true), PathBuf::from("/daten/export"));
            assert_eq!(city_export_dir(d, 4, true), PathBuf::from("/daten/export"));
        }

        #[test]
        fn further_cities_get_a_subfolder() {
            let d = Path::new("/daten");
            assert_eq!(
                city_export_dir(d, 2, false),
                PathBuf::from("/daten/export/stadt-2")
            );
        }
    }

    mod write_files {
        use super::*;

        #[test]
        fn writes_all_files_into_export_dir() {
            let dir = std::env::temp_dir().join(format!("citysim-export-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let res =
                write_files(&dir, &[("a.json", "{}".into()), ("b.svg", "<svg/>".into())]).unwrap();
            assert_eq!(res.files, vec!["a.json", "b.svg"]);
            assert_eq!(
                std::fs::read_to_string(dir.join("export/b.svg")).unwrap(),
                "<svg/>"
            );
            assert!(!dir.join("export/a.json.tmp").exists());
        }

        #[test]
        fn fails_when_target_is_a_file() {
            let dir =
                std::env::temp_dir().join(format!("citysim-export-err-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("export"), "kein Ordner").unwrap();
            assert!(write_files(&dir, &[("a.json", "{}".into())]).is_err());
        }
    }

    mod schedule {
        use super::*;

        fn at(d: u32, h: u32, m: u32) -> NaiveDateTime {
            NaiveDate::from_ymd_opt(2026, 12, d)
                .unwrap()
                .and_hms_opt(h, m, 15)
                .unwrap()
        }

        #[test]
        fn fires_once_per_day_in_export_minute() {
            let mut s = ExportSchedule::new("03:00");
            assert!(!s.due(at(10, 2, 59)));
            assert!(s.due(at(10, 3, 0)));
            assert!(!s.due(at(10, 3, 0)), "nur einmal am Tag");
            assert!(s.due(at(11, 3, 0)));
        }

        #[test]
        fn invalid_time_falls_back_to_default() {
            let mut s = ExportSchedule::new("25:99");
            assert!(s.due(at(10, 0, 5)));
            let mut t = ExportSchedule::new("abc");
            assert!(!t.due(at(10, 3, 0)));
            assert!(t.due(at(10, 0, 5)));
        }
    }
}
