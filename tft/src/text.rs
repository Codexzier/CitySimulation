//! Texte der linken Spalte: Bezeichnung, Wert und Ton (Farbe) je Zeile.

use crate::api::Anzeige;

/// Farbton eines Werts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ton {
    Normal,
    Gut,
    Warnung,
    Kritisch,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Zeile {
    pub bezeichnung: &'static str,
    pub wert: String,
    pub ton: Ton,
}

fn zeile(bezeichnung: &'static str, wert: String, ton: Ton) -> Zeile {
    Zeile {
        bezeichnung,
        wert,
        ton,
    }
}

/// Die acht Zeilen unter dem Stadtnamen; Werte mit höchstens `max` Zeichen.
pub fn zeilen(a: &Anzeige, max: usize) -> Vec<Zeile> {
    let forschung = match &a.forschung.aktiv {
        Some(name) => {
            // Name kürzen, der Fortschritt bleibt immer sichtbar
            let rest = format!(" {} %", a.forschung.prozent.round() as i64);
            let platz = max.saturating_sub(rest.chars().count());
            format!("{}{rest}", kuerzen(&latin1(name), platz))
        }
        None if a.forschung.gesamt > 0 && a.forschung.erforscht >= a.forschung.gesamt => {
            "alles erforscht".to_string()
        }
        None => format!(
            "keine Wahl ({}/{})",
            a.forschung.erforscht, a.forschung.gesamt
        ),
    };
    let lage_ton = match a.lage.stufe.as_str() {
        "ausbruch" => Ton::Kritisch,
        "vorwarnung" => Ton::Warnung,
        _ => Ton::Gut,
    };
    let einwohner = if a.ausgestorben {
        "ausgestorben".to_string()
    } else {
        tausender(a.einwohner as i64)
    };
    let mut z = vec![
        zeile(
            "Wetter",
            format!("{}, {}", a.wetter.text, grad(a.wetter.temp)),
            Ton::Normal,
        ),
        zeile(
            "Einwohner",
            einwohner,
            if a.ausgestorben {
                Ton::Kritisch
            } else {
                Ton::Normal
            },
        ),
        zeile(
            "Bei der Arbeit / unterwegs",
            format!(
                "{} / {}",
                tausender(a.arbeit as i64),
                tausender(a.unterwegs as i64)
            ),
            Ton::Normal,
        ),
        zeile(
            "Luftqualität",
            format!("{} ({})", a.luft.text, a.luft.index.round() as i64),
            stufe_ton(a.luft.index, 60.0, 40.0),
        ),
        zeile("Forschung", forschung, Ton::Normal),
        zeile("Stadtlage", a.lage.text.clone(), lage_ton),
        zeile(
            "Stadtkasse",
            format!("{} Taler", tausender(a.kasse.round() as i64)),
            if a.kasse < 0.0 {
                Ton::Kritisch
            } else {
                Ton::Normal
            },
        ),
        zeile(
            "Zufriedenheit",
            format!("{} %", a.zufriedenheit.round() as i64),
            stufe_ton(a.zufriedenheit, 60.0, 40.0),
        ),
    ];
    for zeile in &mut z {
        zeile.wert = kuerzen(&latin1(&zeile.wert), max);
    }
    z
}

/// Ab `gut` grün, unter `schlecht` rot, dazwischen gelb.
fn stufe_ton(wert: f64, gut: f64, schlecht: f64) -> Ton {
    if wert >= gut {
        Ton::Gut
    } else if wert >= schlecht {
        Ton::Warnung
    } else {
        Ton::Kritisch
    }
}

/// Kopfzeile unter dem Namen: Tag, Uhrzeit, Jahreszeit und Position in der Runde.
pub fn unterzeile(a: &Anzeige, pos: (usize, usize)) -> String {
    let mut s = format!("Tag {} · {}", a.uhr.tag, a.uhr.uhr);
    if !a.uhr.jahreszeit.is_empty() {
        s.push_str(&format!(" · {}", a.uhr.jahreszeit));
    }
    if pos.1 > 1 {
        s.push_str(&format!(" · {}/{}", pos.0, pos.1));
    }
    s
}

/// Ganze Zahl mit Tausenderpunkten: 12345 → "12.345", -1520 → "-1.520".
pub fn tausender(n: i64) -> String {
    let ziffern = n.unsigned_abs().to_string();
    let mut out = String::with_capacity(ziffern.len() + ziffern.len() / 3 + 1);
    if n < 0 {
        out.push('-');
    }
    for (i, c) in ziffern.chars().enumerate() {
        if i > 0 && (ziffern.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(c);
    }
    out
}

/// Temperatur gerundet mit Einheit: 17.4 → "17 °C", -0.4 → "0 °C".
pub fn grad(t: f64) -> String {
    let r = t.round() as i64;
    format!("{r} °C")
}

/// Die Schrift kennt nur ISO 8859-1 (mit Umlauten und ß). Typografische Zeichen werden
/// ersetzt, alles andere wird zu "?".
pub fn latin1(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '–' | '—' | '‑' => out.push('-'),
            '„' | '“' | '”' => out.push('"'),
            '‚' | '‘' | '’' => out.push('\''),
            '…' => out.push_str("..."),
            '→' => out.push('>'),
            '€' => out.push_str("EUR"),
            c if (c as u32) < 0x100 => out.push(c),
            _ => out.push('?'),
        }
    }
    out
}

/// Kürzt auf höchstens `max` Zeichen; gekürzte Texte enden mit ".".
pub fn kuerzen(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    if max == 0 {
        return String::new();
    }
    let mut out: String = s.chars().take(max - 1).collect();
    out = out.trim_end().to_string();
    out.push('.');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::beispiel;

    mod zeilen {
        use super::*;

        #[test]
        fn shows_all_values_of_the_city() {
            let z = zeilen(&beispiel(), 40);
            let werte: Vec<(&str, &str)> =
                z.iter().map(|z| (z.bezeichnung, z.wert.as_str())).collect();
            assert_eq!(
                werte,
                [
                    ("Wetter", "Regen, 17 °C"),
                    ("Einwohner", "1.234"),
                    ("Bei der Arbeit / unterwegs", "400 / 37"),
                    ("Luftqualität", "gut (72)"),
                    ("Forschung", "Solarzellen 45 %"),
                    ("Stadtlage", "Ruhig"),
                    ("Stadtkasse", "-1.520 Taler"),
                    ("Zufriedenheit", "69 %"),
                ]
            );
        }

        #[test]
        fn colours_follow_the_state() {
            let mut a = beispiel();
            let z = zeilen(&a, 40);
            assert_eq!(z[5].ton, Ton::Gut, "ruhige Lage");
            assert_eq!(z[6].ton, Ton::Kritisch, "Kasse im Minus");
            a.lage.stufe = "ausbruch".into();
            a.luft.index = 30.0;
            a.zufriedenheit = 50.0;
            a.kasse = 10.0;
            let z = zeilen(&a, 40);
            assert_eq!(z[3].ton, Ton::Kritisch);
            assert_eq!(z[5].ton, Ton::Kritisch);
            assert_eq!(z[6].ton, Ton::Normal);
            assert_eq!(z[7].ton, Ton::Warnung);
        }

        #[test]
        fn research_without_choice_or_finished() {
            let mut a = beispiel();
            a.forschung.aktiv = None;
            assert_eq!(zeilen(&a, 40)[4].wert, "keine Wahl (3/83)");
            a.forschung.erforscht = 83;
            assert_eq!(zeilen(&a, 40)[4].wert, "alles erforscht");
        }

        #[test]
        fn long_research_name_keeps_the_progress() {
            let mut a = beispiel();
            a.forschung.aktiv = Some("Elektrische Straßenbahn".into());
            assert_eq!(zeilen(&a, 16)[4].wert, "Elektrisch. 45 %");
            a.lage.text = "Pandemie, Stromausfall, Hungersnot".into();
            assert_eq!(zeilen(&a, 16)[5].wert, "Pandemie, Strom.");
        }

        #[test]
        fn extinct_city_says_so() {
            let mut a = beispiel();
            a.ausgestorben = true;
            assert_eq!(zeilen(&a, 40)[1].wert, "ausgestorben");
            assert_eq!(zeilen(&a, 40)[1].ton, Ton::Kritisch);
        }
    }

    mod unterzeile {
        use super::*;

        #[test]
        fn shows_day_time_season_and_position() {
            assert_eq!(
                unterzeile(&beispiel(), (2, 3)),
                "Tag 12 · 14:30 · Sommer · 2/3"
            );
        }

        #[test]
        fn single_city_has_no_position() {
            assert_eq!(unterzeile(&beispiel(), (1, 1)), "Tag 12 · 14:30 · Sommer");
        }
    }

    mod tausender {
        use super::*;

        #[test]
        fn groups_digits_by_three() {
            assert_eq!(tausender(0), "0");
            assert_eq!(tausender(999), "999");
            assert_eq!(tausender(1000), "1.000");
            assert_eq!(tausender(1234567), "1.234.567");
        }

        #[test]
        fn keeps_the_sign() {
            assert_eq!(tausender(-1520), "-1.520");
            assert_eq!(tausender(-5), "-5");
            assert_eq!(tausender(i64::MIN), "-9.223.372.036.854.775.808");
        }
    }

    mod grad {
        use super::*;

        #[test]
        fn rounds_to_whole_degrees() {
            assert_eq!(grad(17.4), "17 °C");
            assert_eq!(grad(17.5), "18 °C");
        }

        #[test]
        fn negative_temperatures() {
            assert_eq!(grad(-3.6), "-4 °C");
        }
    }

    mod latin1 {
        use super::*;

        #[test]
        fn keeps_umlauts_and_degree() {
            assert_eq!(latin1("Größe ä ö ü ß °C"), "Größe ä ö ü ß °C");
        }

        #[test]
        fn replaces_typographic_and_unknown_characters() {
            assert_eq!(latin1("A – „B“ …"), "A - \"B\" ...");
            assert_eq!(latin1("Smog 😷"), "Smog ?");
        }
    }

    mod kuerzen {
        use super::*;

        #[test]
        fn short_text_stays() {
            assert_eq!(kuerzen("Ruhig", 10), "Ruhig");
            assert_eq!(kuerzen("Größe", 5), "Größe");
        }

        #[test]
        fn long_text_ends_with_a_dot() {
            assert_eq!(kuerzen("Elektrische Straßenbahn", 12), "Elektrische.");
            assert_eq!(kuerzen("abc", 0), "");
        }
    }
}
