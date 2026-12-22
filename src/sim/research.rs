//! Forschung (Baustein B4): Forschungszentrum, Forschungspunkte, Auswahl,
//! Abschluss und freigeschaltete Gebäude. Der Baum selbst steht in `tech`.
//!
//! Abrechnung einmal am Tag: Punkte = Angestellte × Punkte je Angestelltem ×
//! (1 + Tempo-Bonus). Wer wählt, legt die Selbststeuerung fest (`steering`, B10):
//! Einwohner und Bürgermeister wählen sofort, sobald nichts läuft. Bei der Wahl von
//! Hand fließen die Punkte ohne Wahl in den Vorrat; nach `FORSCHUNG_AUTO_WAHL_TAGE`
//! Tagen nimmt die Stadt die günstigste freie Stufe. Wer wechselt, verliert keine
//! Punkte (Annahme): bisherige Punkte und Vorrat gehen in die neue Forschung.

use super::catalog::{self, Art};
use super::model::*;
use super::population::{address, RES_STREETS};
use super::steering::Forschungswahl;
use super::tech::{self, Stage, Ziel};
use super::work::IND_STREETS;
use super::world::{DISTRICTS, IND_DISTRICTS, RES_DISTRICTS};
use super::Simulation;
use crate::util::{r1, ser_num};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

pub const ZENTRUM: &str = "forschungszentrum";
/// Höchstens so viele Angestellte arbeiten vor Ort, der Rest im Homeoffice.
pub const VOR_ORT_MAX: usize = 20;
/// Stellen im Forschungszentrum: 2 % der Einwohner, mindestens 10 (Annahme;
/// Spezifikation: „Angestellte unbegrenzt“).
pub const STELLEN_ANTEIL: f64 = 0.02;
pub const STELLEN_MIN: u32 = 10;

/// Gespeicherter Forschungsstand (Feld `forschung` im Spielstand).
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Research {
    pub erforscht: Vec<String>,
    pub aktiv: Option<String>,
    pub punkte: f64,
    pub vorrat: f64,
    pub ohne_wahl_tage: u32,
    /// Punkte der letzten Tagesabrechnung
    pub zuletzt: f64,
    /// Wer wählt (beim Gründen festgelegt, B10); ältere Stände nehmen die Einstellung
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wahl: Option<Forschungswahl>,
    /// Begründung der letzten Wahl durch die Stadt
    #[serde(skip_serializing_if = "Option::is_none")]
    pub begruendung: Option<String>,
    /// Summe der Wirkungen aller erforschten Stufen (wird beim Laden neu berechnet)
    #[serde(skip)]
    pub wirkung: HashMap<Ziel, f64>,
}

impl Research {
    pub fn done(&self) -> HashSet<&str> {
        self.erforscht.iter().map(String::as_str).collect()
    }

    pub fn has(&self, id: &str) -> bool {
        self.erforscht.iter().any(|e| e == id)
    }

    pub fn refresh(&mut self) {
        self.wirkung = tech::effects(&self.done());
    }

    /// Unbekannte oder doppelte Stufen fallen weg, die Wirkungen werden neu berechnet.
    pub fn sanitize(&mut self) {
        let mut seen = HashSet::new();
        self.erforscht
            .retain(|id| tech::get(id).is_some() && seen.insert(id.clone()));
        if self
            .aktiv
            .as_deref()
            .is_some_and(|id| tech::get(id).is_none() || self.has(id))
        {
            self.vorrat += std::mem::take(&mut self.punkte);
            self.aktiv = None;
        }
        self.punkte = self.punkte.max(0.0);
        self.vorrat = self.vorrat.max(0.0);
        self.refresh();
    }
}

/// Kurzstand für Infoleiste und Live-Ereignis.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ResearchSummary {
    pub aktiv: Option<String>,
    pub id: Option<String>,
    pub farbe: Option<&'static str>,
    #[serde(serialize_with = "ser_num")]
    pub prozent: f64,
    #[serde(serialize_with = "ser_num")]
    pub punkte: f64,
    #[serde(serialize_with = "ser_num")]
    pub kosten: f64,
    #[serde(serialize_with = "ser_num")]
    pub vorrat: f64,
    /// erwartete Punkte am nächsten Tag
    #[serde(serialize_with = "ser_num")]
    pub punkte_tag: f64,
    pub erforscht: usize,
    pub gesamt: usize,
    pub angestellte: usize,
    pub vor_ort: usize,
    pub ohne_wahl_tage: u32,
}

/// Branche (für Berufe) der Sondergebäude.
fn branche_of(key: &str) -> &'static str {
    match key {
        ZENTRUM => "Forschung",
        "krankenhaus" => "Gesundheit",
        "gericht" => "Justiz",
        "feuerwache" => "Feuerwehr",
        "theater" | "museum" => "Kultur",
        "stadion" => "Sport",
        "reservekraftwerk" => "Energie",
        "klaerwerk" => "Wasser",
        "schule" | "universitaet" => "Bildung",
        "rathaus" => "Verwaltung",
        _ => "Umwelt",
    }
}

impl Simulation {
    /// Summe einer Wirkung über alle erforschten Stufen.
    pub fn effect(&self, z: Ziel) -> f64 {
        self.research.wirkung.get(&z).copied().unwrap_or(0.0)
    }

    pub fn research_center(&self) -> Option<&Building> {
        self.buildings.values().find(|b| b.key == ZENTRUM)
    }

    pub fn research_cost(&self, st: &Stage) -> f64 {
        tech::cost(
            st,
            self.cfg.forschung_grundkosten,
            self.cfg.forschung_aufschlag_prozent,
        )
    }

    fn research_staff_target(&self) -> u32 {
        ((self.residents.len() as f64 * STELLEN_ANTEIL).ceil() as u32).max(STELLEN_MIN)
    }

    /// Angestellte des Forschungszentrums ab Platz 21 arbeiten im Homeoffice.
    /// Fabrik-Büroberufe arbeiten mit Computer und Internet zum Teil im Homeoffice.
    pub fn homeoffice(&self, r: &Resident) -> bool {
        let Some(b) = r.job.and_then(|j| self.buildings.get(&j)) else {
            return false;
        };
        if self.factory_homeoffice(r, b) {
            return true;
        }
        b.key == ZENTRUM
            && b.arbeiter
                .iter()
                .position(|x| *x == r.id)
                .is_some_and(|i| i >= VOR_ORT_MAX)
    }

    /// Meldung in den Nachrichten und live an die Browser.
    /// Forschungszentrum und freigeschaltete Gebäude bauen (je eines), Stellen anpassen.
    pub(crate) fn plan_research(&mut self) {
        if self.research_center().is_none() && self.build_public(ZENTRUM).is_some() {
            self.announce(Kat::Forschung, "Das Forschungszentrum hat eröffnet".into());
        }
        let target = self.research_staff_target();
        let center = self.research_center().map(|b| b.id);
        if let Some(b) = center.and_then(|id| self.buildings.get_mut(&id)) {
            b.jobs = target;
        }
        let unlocked: Vec<&'static str> = tech::STAGES
            .iter()
            .filter(|s| self.research.has(s.id))
            .filter_map(|s| s.gebaeude)
            .collect();
        for key in unlocked {
            if self.count_key(key) == 0 {
                if let Some(bid) = self.build_public(key) {
                    let name = catalog::get(key).map_or(key, |t| t.name);
                    let text = format!("Neues Gebäude eröffnet: {name}");
                    self.push_entry(Kat::Forschung, text.clone(), None, Some(bid));
                    self.emit(Event::News {
                        text,
                        kat: Kat::Forschung,
                    });
                }
            }
        }
    }

    /// Baut ein Sondergebäude aus dem Katalog auf einem freien Grundstück (große
    /// Gebäude auf 2 oder 4 Grundstücken eines Blocks). Versorgungsbauten stehen im
    /// Industrieviertel, alles andere möglichst nah an der Stadtmitte im Wohnviertel.
    pub(crate) fn build_public(&mut self, key: &str) -> Option<u32> {
        let typ = catalog::get(key)?;
        let kind = typ.kind()?;
        let n = usize::from(typ.grundstuecke.max(1));
        let districts: Vec<usize> = if typ.art == Art::Versorgung {
            std::iter::once(3)
                .chain(IND_DISTRICTS)
                .chain(RES_DISTRICTS)
                .collect()
        } else {
            RES_DISTRICTS
                .iter()
                .chain(IND_DISTRICTS.iter())
                .copied()
                .collect()
        };
        let plots = self.free_group(n, &districts)?;
        let first = plots[0];
        let plot = &self.world.plots[first];
        let d = plot.district;
        let streets: &[&str] = if IND_DISTRICTS.contains(&d) {
            &IND_STREETS
        } else {
            &RES_STREETS
        };
        let id = self.next_bid;
        self.next_bid += 1;
        let b = Building {
            id,
            kind,
            plot: first,
            d,
            level: 1,
            key: key.to_string(),
            variante: 0,
            model: None,
            bewohner: Vec::new(),
            arbeiter: Vec::new(),
            jobs: typ.jobs,
            anwesend: 0,
            gebaut: self.sim_ms,
            adresse: address(plot, streets),
            umgebaut: None,
            branche: Some(branche_of(key).to_string()),
            name: Some(format!("{} {}", typ.name, DISTRICTS[d].name)),
            extra: plots[1..].to_vec(),
        };
        self.add_building(b);
        Some(id)
    }

    /// Freie Grundstücke für ein Gebäude der Größe `n` (1, 2 = Nachbarn einer
    /// Blockseite, 4 = ganzer Block), im ersten Viertel der Liste, das passt, die
    /// Gruppe mit dem kleinsten Abstand zur Mitte.
    fn free_group(&self, n: usize, districts: &[usize]) -> Option<Vec<usize>> {
        let w = &self.world;
        for &d in districts {
            let list = &w.district_plots[d];
            let find = |bi: usize, bj: usize, px: usize, py: usize| {
                list.iter().copied().find(|q| {
                    let p = &w.plots[*q];
                    p.bi == bi && p.bj == bj && p.px == px && p.py == py
                })
            };
            let mut best: Option<(f64, Vec<usize>)> = None;
            for &pid in list {
                let p = &w.plots[pid];
                if !p.is_free() {
                    continue;
                }
                let group: Vec<Option<usize>> = match n {
                    1 => vec![Some(pid)],
                    2 if p.px == 0 => vec![Some(pid), find(p.bi, p.bj, 1, p.py)],
                    _ if n > 2 && p.px == 0 && p.py == 0 => vec![
                        Some(pid),
                        find(p.bi, p.bj, 1, 0),
                        find(p.bi, p.bj, 0, 1),
                        find(p.bi, p.bj, 1, 1),
                    ],
                    _ => continue,
                };
                let Some(group) = group.into_iter().collect::<Option<Vec<usize>>>() else {
                    continue;
                };
                if !group.iter().all(|g| w.plots[*g].is_free()) {
                    continue;
                }
                if best.as_ref().is_none_or(|(bd, _)| p.dist < *bd) {
                    best = Some((p.dist, group));
                }
            }
            if let Some((_, g)) = best {
                return Some(g);
            }
        }
        None
    }

    /// Tagesabrechnung der Forschung.
    pub(crate) fn research_day(&mut self) {
        if self.research.aktiv.is_none() {
            self.choose_research_itself();
        }
        let staff = self.research_center().map_or(0, |b| b.arbeiter.len());
        let base = staff as f64 * self.cfg.forschung_punkte;
        match self.research.aktiv.as_deref().and_then(tech::get) {
            Some(st) => {
                let pts = base
                    * (1.0 + tech::tempo_bonus(&self.research.wirkung, st.zweig))
                    * self.research_factor();
                self.research.zuletzt = r1(pts);
                self.research.punkte += pts;
                self.check_research();
            }
            None => {
                let pts = base
                    * (1.0 + self.effect(Ziel::ForschungTempo).min(1.0))
                    * self.research_factor();
                self.research.zuletzt = r1(pts);
                self.research.vorrat += pts;
                self.research.ohne_wahl_tage += 1;
                let auto = self.cfg.forschung_auto_wahl_tage;
                if auto > 0 && self.research.ohne_wahl_tage >= auto {
                    if let Some(id) = self.cheapest_research() {
                        let _ = self.select_research(&id, true);
                    }
                }
            }
        }
    }

    /// Günstigste wählbare Stufe (bei gleichem Preis die erste im Baum).
    pub fn cheapest_research(&self) -> Option<String> {
        let done = self.research.done();
        tech::available(&done)
            .into_iter()
            .min_by(|a, b| self.research_cost(a).total_cmp(&self.research_cost(b)))
            .map(|s| s.id.to_string())
    }

    /// Wahl über Ansicht oder API: nur, wenn die Stadt von Hand gesteuert wird.
    pub fn select_by_hand(&mut self, id: &str) -> Result<(), String> {
        match self.wer_waehlt() {
            Forschungswahl::Hand => self.select_research(id, false),
            w => Err(format!(
                "In dieser Stadt wählt die Forschung: {} (beim Gründen festgelegt: {})",
                w.name(),
                self.forschungswahl().name()
            )),
        }
    }

    /// Wahl der Stadt selbst mit Begründung im Ereignislog.
    pub(crate) fn select_with_reason(&mut self, id: &str, text: String) -> Result<(), String> {
        self.select_inner(id, text)
    }

    /// Wählt die nächste Forschung. Fehler als Text für Browser und API.
    pub fn select_research(&mut self, id: &str, auto: bool) -> Result<(), String> {
        let how = if auto {
            "Forschung automatisch gewählt"
        } else {
            "Forschung gewählt"
        };
        self.select_inner(id, format!("{how}: {}", tech::label(id)))
    }

    fn select_inner(&mut self, id: &str, meldung: String) -> Result<(), String> {
        let st = tech::get(id).ok_or_else(|| format!("Unbekannte Forschung „{id}“"))?;
        if self.research.has(id) {
            return Err(format!("{} ist schon erforscht", tech::label(id)));
        }
        if self.research.aktiv.as_deref() == Some(id) {
            return Ok(());
        }
        let fehlt = tech::missing(st, &self.research.done());
        if !fehlt.is_empty() {
            return Err(format!(
                "{} ist noch gesperrt, es fehlt: {}",
                tech::label(id),
                fehlt.join(", ")
            ));
        }
        let r = &mut self.research;
        r.punkte += std::mem::take(&mut r.vorrat);
        r.aktiv = Some(id.to_string());
        r.ohne_wahl_tage = 0;
        self.announce(Kat::Forschung, meldung);
        if !self.check_research() {
            self.emit_research();
        }
        Ok(())
    }

    /// Schließt die laufende Forschung ab, wenn die Punkte reichen. Überschuss geht
    /// in den Vorrat. Liefert `true`, wenn etwas abgeschlossen wurde.
    fn check_research(&mut self) -> bool {
        let Some(st) = self.research.aktiv.as_deref().and_then(tech::get) else {
            return false;
        };
        let cost = self.research_cost(st);
        if self.research.punkte + 1e-9 < cost {
            return false;
        }
        let r = &mut self.research;
        r.vorrat += r.punkte - cost;
        r.punkte = 0.0;
        r.aktiv = None;
        r.ohne_wahl_tage = 0;
        r.erforscht.push(st.id.to_string());
        let before = std::mem::take(&mut r.wirkung);
        r.refresh();
        self.announce(
            Kat::Forschung,
            format!("Forschung abgeschlossen: {}", tech::label(st.id)),
        );
        self.apply_research(&before);
        self.plan_research();
        // Einwohner und Bürgermeister wählen sofort weiter (B10)
        if !self.choose_research_itself() {
            self.emit_research();
        }
        true
    }

    fn emit_research(&mut self) {
        let stand = self.research_summary();
        self.emit(Event::Forschung { stand });
    }

    /// Wirkungen, die beim Abschluss sofort greifen: Lebensdauer der Lebenden und
    /// Arbeitsplätze in Fabriken. Alles andere fragt die Wirkung laufend ab.
    fn apply_research(&mut self, before: &HashMap<Ziel, f64>) {
        let old = 1.0 + before.get(&Ziel::Lebensdauer).copied().unwrap_or(0.0);
        let new = 1.0 + self.effect(Ziel::Lebensdauer);
        if (new - old).abs() > 1e-9 {
            for r in self.residents.values_mut() {
                r.tod = r.geb + (r.tod - r.geb) * new / old;
            }
        }
        self.refresh_effects();
    }

    /// Zieht abgeleitete Größen nach: Fabrikstellen und Bahntempo (auch nach dem Laden).
    pub(crate) fn refresh_effects(&mut self) {
        self.refresh_factory_jobs();
        if self.transit.set_tempo(self.effect(Ziel::BahnTempo)) {
            self.emit_lines();
        }
    }

    pub fn research_summary(&self) -> ResearchSummary {
        let r = &self.research;
        let stage = r.aktiv.as_deref().and_then(tech::get);
        let kosten = stage.map_or(0.0, |s| self.research_cost(s));
        let staff = self.research_center().map_or(0, |b| b.arbeiter.len());
        let bonus = match stage {
            Some(s) => tech::tempo_bonus(&r.wirkung, s.zweig),
            None => self.effect(Ziel::ForschungTempo).min(1.0),
        };
        ResearchSummary {
            aktiv: stage.map(|s| tech::label(s.id)),
            id: stage.map(|s| s.id.to_string()),
            farbe: stage.map(|s| s.zweig.farbe()),
            prozent: if kosten > 0.0 {
                (r.punkte / kosten * 100.0).clamp(0.0, 100.0).floor()
            } else {
                0.0
            },
            punkte: r1(r.punkte),
            kosten,
            vorrat: r1(r.vorrat),
            punkte_tag: r1(staff as f64 * self.cfg.forschung_punkte * (1.0 + bonus)),
            erforscht: r.erforscht.len(),
            gesamt: tech::STAGES.len(),
            angestellte: staff,
            vor_ort: staff.min(VOR_ORT_MAX),
            ohne_wahl_tage: r.ohne_wahl_tage,
        }
    }

    /// Ganzer Baum mit Zustand je Stufe für das Fenster „Forschungsweg wählen“.
    pub fn research_view(&self) -> Value {
        let done = self.research.done();
        let aktiv = self.research.aktiv.as_deref();
        let zweige: Vec<Value> =
            tech::ZWEIGE
                .iter()
                .map(|z| {
                    let stufen: Vec<Value> = tech::STAGES
                    .iter()
                    .filter(|s| s.zweig == *z)
                    .map(|s| {
                        let fehlt = tech::missing(s, &done);
                        let status = if done.contains(s.id) {
                            "erforscht"
                        } else if aktiv == Some(s.id) {
                            "aktiv"
                        } else if fehlt.is_empty() {
                            "waehlbar"
                        } else {
                            "gesperrt"
                        };
                        let mut wartet: Vec<&str> =
                            s.wirkung.iter().filter_map(|(z, _)| z.wartet_auf()).collect();
                        wartet.dedup();
                        json!({
                            "id": s.id,
                            "linie": s.linie,
                            "nr": s.nr,
                            "name": s.name,
                            "text": s.text,
                            "kosten": self.research_cost(s),
                            "status": status,
                            "fehlt": fehlt,
                            "braucht": s.braucht.iter().map(|b| tech::label(b)).collect::<Vec<_>>(),
                            "wartet": wartet,
                            "gebaeude": s.gebaeude.and_then(catalog::get).map(|t| t.name),
                        })
                    })
                    .collect();
                    json!({
                        "id": z.name().to_lowercase(),
                        "name": z.name(),
                        "farbe": z.farbe(),
                        "stufen": stufen,
                    })
                })
                .collect();
        json!({
            "stand": self.research_summary(),
            "zweige": zweige,
            "schluessel": self.cfg.forschung_schluessel.is_some(),
            "autoWahlTage": self.cfg.forschung_auto_wahl_tage,
            "wahl": {
                "art": self.forschungswahl().key(),
                "name": self.forschungswahl().name(),
                "jetzt": self.wer_waehlt().key(),
                "jetztName": self.wer_waehlt().name(),
                "begruendung": self.research.begruendung,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::config::DAY;
    use crate::sim::model::BuildingKind;
    use crate::sim::research::*;
    use crate::sim::testutil::{quiet_sim, sim};

    fn hire(s: &mut Simulation, n: usize) -> u32 {
        let center = s.research_center().unwrap().id;
        s.buildings.get_mut(&center).unwrap().jobs = 10_000;
        let ids: Vec<u32> = s.residents.keys().copied().take(n).collect();
        for rid in ids {
            s.take_job(rid, center);
        }
        center
    }

    fn staff_only(s: &mut Simulation, n: u32) {
        // genau n Angestellte zählen, unabhängig von der Einwohnerzahl
        let center = s.research_center().unwrap().id;
        let b = s.buildings.get_mut(&center).unwrap();
        b.arbeiter = (1_000_000..1_000_000 + n).collect();
    }

    mod plan_research {
        use super::*;

        #[test]
        fn new_city_has_exactly_one_research_center() {
            let mut s = sim(3);
            assert_eq!(s.count_key(ZENTRUM), 1);
            s.plan_research();
            assert_eq!(s.count_key(ZENTRUM), 1);
            assert_eq!(s.research_center().unwrap().kind, BuildingKind::Oeffentlich);
        }

        #[test]
        fn staff_grows_with_population() {
            let mut s = sim(3);
            s.plan_research();
            assert_eq!(s.research_center().unwrap().jobs, STELLEN_MIN);
            for _ in 0..600 {
                s.spawn_resident(0.0);
            }
            s.plan_research();
            let pop = s.residents.len() as f64;
            assert_eq!(
                s.research_center().unwrap().jobs,
                (pop * STELLEN_ANTEIL).ceil() as u32
            );
        }

        #[test]
        fn unlocked_building_is_built_once_on_two_plots() {
            let mut s = sim(3);
            s.research.erforscht.push("M1".into());
            s.research.refresh();
            s.plan_research();
            s.plan_research();
            assert_eq!(s.count_key("krankenhaus"), 1);
            let b = s
                .buildings
                .values()
                .find(|b| b.key == "krankenhaus")
                .unwrap();
            assert_eq!(b.extra.len(), 1);
            let (a, c) = (&s.world.plots[b.plot], &s.world.plots[b.extra[0]]);
            assert_eq!((a.bi, a.bj, a.py), (c.bi, c.bj, c.py));
            assert_eq!(c.building_id, Some(b.id));
        }
    }

    mod research_day {
        use super::*;

        #[test]
        fn points_are_staff_times_one_per_day() {
            let mut s = sim(4);
            staff_only(&mut s, 12);
            s.select_research("T1", false).unwrap();
            s.research_day();
            assert_eq!(s.research.punkte, 12.0);
            assert_eq!(s.research.zuletzt, 12.0);
        }

        #[test]
        fn without_choice_points_go_to_the_stock_and_city_chooses_after_three_days() {
            let mut s = sim(4);
            staff_only(&mut s, 10);
            s.research_day();
            s.research_day();
            assert_eq!(s.research.aktiv, None);
            assert_eq!(s.research.vorrat, 20.0);
            s.research_day();
            // günstigste freie Stufe: Nr. 1 ohne Querverknüpfung, die erste ist Technik 1
            assert_eq!(s.research.aktiv.as_deref(), Some("T1"));
            assert_eq!(s.research.punkte, 30.0);
            assert_eq!(s.research.vorrat, 0.0);
        }

        #[test]
        fn auto_choice_can_be_switched_off() {
            let mut s = quiet_sim({
                let mut c = crate::sim::testutil::cfg(4);
                c.forschung_auto_wahl_tage = 0;
                c
            });
            s.init(None);
            staff_only(&mut s, 10);
            for _ in 0..10 {
                s.research_day();
            }
            assert_eq!(s.research.aktiv, None);
            assert_eq!(s.research.vorrat, 100.0);
        }

        #[test]
        fn finished_research_counts_and_keeps_the_surplus() {
            let mut s = sim(4);
            staff_only(&mut s, 30);
            s.select_research("T1", false).unwrap();
            for _ in 0..4 {
                s.research_day();
            }
            assert!(s.research.has("T1"));
            assert_eq!(s.research.aktiv, None);
            assert_eq!(s.research.vorrat, 20.0);
            assert!(s
                .news
                .iter()
                .any(|n| n.text == "Forschung abgeschlossen: Technik 1 Dampfmaschine"));
            assert!(s
                .outbox
                .iter()
                .any(|e| matches!(e, Event::Forschung { .. })));
        }

        #[test]
        fn tempo_bonus_speeds_up_research() {
            let mut s = sim(4);
            staff_only(&mut s, 10);
            for id in ["S2", "T1", "T2", "T3", "T4", "T5", "T6"] {
                s.research.erforscht.push(id.into());
            }
            s.research.refresh();
            s.select_research("T7", false).unwrap();
            s.research_day();
            // Computer: +15 %
            assert!((s.research.punkte - 11.5).abs() < 1e-9);
        }
    }

    mod select_research {
        use super::*;

        #[test]
        fn locked_stage_is_refused_with_missing_items() {
            let mut s = sim(5);
            let err = s.select_research("T11", false).unwrap_err();
            assert!(err.contains("Technik 10"), "{err}");
            assert!(err.contains("Versorgung I2 Stromnetz-Ausbau"), "{err}");
            assert_eq!(s.research.aktiv, None);
        }

        #[test]
        fn switching_keeps_points_and_stock() {
            let mut s = sim(5);
            s.research.vorrat = 40.0;
            s.select_research("T1", false).unwrap();
            assert_eq!(s.research.punkte, 40.0);
            s.research.punkte = 70.0;
            s.select_research("M1", false).unwrap();
            assert_eq!(s.research.aktiv.as_deref(), Some("M1"));
            assert_eq!(s.research.punkte, 70.0);
        }

        #[test]
        fn stock_that_covers_the_cost_finishes_at_once() {
            let mut s = sim(5);
            s.research.vorrat = 250.0;
            s.select_research("M1", false).unwrap();
            assert!(s.research.has("M1"));
            assert_eq!(s.research.vorrat, 150.0);
            assert_eq!(s.count_key("krankenhaus"), 1);
        }

        #[test]
        fn unknown_and_researched_stages_are_refused() {
            let mut s = sim(5);
            assert!(s.select_research("X9", false).is_err());
            s.research.erforscht.push("T1".into());
            assert!(s.select_research("T1", false).is_err());
        }
    }

    mod homeoffice {
        use super::*;

        #[test]
        fn only_the_first_twenty_go_to_the_research_center() {
            let mut s = sim(6);
            for _ in 0..40 {
                s.spawn_resident(0.0);
            }
            let center = hire(&mut s, 25);
            let staff = s.buildings[&center].arbeiter.clone();
            assert!(staff.len() >= 25);
            assert!(!s.homeoffice(&s.residents[&staff[0]]));
            assert!(!s.homeoffice(&s.residents[&staff[19]]));
            assert!(s.homeoffice(&s.residents[&staff[20]]));
        }

        #[test]
        fn homeoffice_staff_never_shows_up_at_the_center() {
            let mut s = sim(6);
            for _ in 0..40 {
                s.spawn_resident(0.0);
            }
            let center = hire(&mut s, 30);
            for _ in 0..(2 * 24 * 60) {
                s.step(60_000.0);
                assert!(s.buildings[&center].anwesend as usize <= VOR_ORT_MAX);
            }
            assert!(s.sim_ms >= 2.0 * DAY);
        }
    }

    mod apply_research {
        use super::*;

        #[test]
        fn longer_lifespan_extends_living_residents() {
            let mut s = sim(7);
            let rid = *s.residents.keys().next().unwrap();
            let (geb, tod) = (s.residents[&rid].geb, s.residents[&rid].tod);
            s.research.vorrat = 100.0;
            s.select_research("M1", false).unwrap();
            let neu = s.residents[&rid].tod;
            assert!(((neu - geb) - (tod - geb) * 1.05).abs() < 1.0);
        }

        #[test]
        fn research_survives_save_and_load() {
            let mut s = sim(7);
            s.research.vorrat = 130.0;
            s.select_research("T1", false).unwrap();
            s.select_research("M1", false).unwrap();
            let saved = s.serialize();
            let mut t = sim(8);
            t.restore(saved).unwrap();
            assert!(t.research.has("T1"));
            assert_eq!(t.research.aktiv.as_deref(), Some("M1"));
            assert_eq!(t.effect(crate::sim::tech::Ziel::FabrikJobs), 0.10);
        }
    }
}
