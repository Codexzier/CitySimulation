//! Folgestadt: Reisende aus den Herkunftsstädten werden die Startbevölkerung einer
//! neuen Stadt (Spezifikation Einwohner, „Mehrere Städte und Auswanderung“, R3–R5).
//!
//! - Wer zusammen ausgewandert ist (Haushalt), zieht zusammen ein; Paare bleiben Paare,
//!   Kinder behalten ihre Eltern, wenn diese mitgereist sind.
//! - Alter und Restleben bleiben erhalten (Reisende altern weiter).
//! - Eigenschaften und Überzeugungen reisen mit; daraus folgen Soziales und Politik
//!   (der Stadtrat wird bei der Gründung sofort gewählt).
//! - Forschung: Stufen aller Herkunftsstädte voll, Stufen nur einiger Städte zur Hälfte
//!   (die halben Kosten liegen als Vorrat bereit).

use super::life::Reisender;
use super::model::Familienstand;
use super::{tech, Simulation};
use crate::config::DAY;
use std::collections::{BTreeMap, BTreeSet};

/// So viele Reisende braucht eine Folgestadt (R3).
pub const FOLGESTADT_AB: usize = 50;

/// Ein Reisender mit Alter und Restleben zum Zeitpunkt der Gründung.
#[derive(Debug, Clone)]
pub struct Ankunft {
    pub r: Reisender,
    /// Herkunftsstadt (für eindeutige Gruppen über mehrere Städte)
    pub herkunft: u32,
    pub alter_ms: f64,
    pub rest_ms: f64,
}

/// Forschung zusammenführen: in allen Städten erforscht = voll, sonst halb.
pub fn merge_research(staedte: &[Vec<String>]) -> (Vec<String>, Vec<String>) {
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    for list in staedte {
        let unique: BTreeSet<&str> = list.iter().map(String::as_str).collect();
        for id in unique {
            *count.entry(id).or_insert(0) += 1;
        }
    }
    let n = staedte.len();
    let mut voll = Vec::new();
    let mut halb = Vec::new();
    for (id, c) in count {
        if n > 0 && c == n {
            voll.push(id.to_string());
        } else {
            halb.push(id.to_string());
        }
    }
    (voll, halb)
}

impl Simulation {
    /// Nimmt alle Reisenden aus der Stadt; Zeiten relativ zu jetzt.
    pub fn take_travellers(&mut self, herkunft: u32) -> Vec<Ankunft> {
        let now = self.sim_ms;
        std::mem::take(&mut self.life.reisende)
            .into_iter()
            .filter(|r| r.tod > now)
            .map(|r| Ankunft {
                alter_ms: (now - r.geb).max(0.0),
                rest_ms: r.tod - now,
                herkunft,
                r,
            })
            .collect()
    }

    /// Gründet die Stadt mit den Reisenden als Startbevölkerung.
    pub fn found_with_travellers(
        &mut self,
        ankunft: Vec<Ankunft>,
        voll: &[String],
        halb: &[String],
    ) {
        self.create_with(|s| s.populate_travellers(ankunft));
        for id in voll {
            if !self.research.has(id) {
                self.research.erforscht.push(id.clone());
            }
        }
        self.research.sanitize();
        self.refresh_effects();
        let vorrat: f64 = halb
            .iter()
            .filter(|id| !self.research.has(id))
            .filter_map(|id| tech::get(id))
            .map(|st| {
                tech::cost(
                    st,
                    self.cfg.forschung_grundkosten,
                    self.cfg.forschung_aufschlag_prozent,
                ) * 0.5
            })
            .sum();
        self.research.vorrat += vorrat;
        (self.log)(&format!(
            "[sim] Folgestadt „{}“ mit {} Reisenden gegründet ({} Stufen voll, {} zur Hälfte)",
            self.cfg.stadt_name,
            self.residents.len(),
            voll.len(),
            halb.len()
        ));
    }

    /// Haushalte der Reisenden einziehen lassen; Partner und Eltern neu verknüpfen.
    fn populate_travellers(&mut self, ankunft: Vec<Ankunft>) {
        let mut gruppen: BTreeMap<(u32, u32), Vec<Ankunft>> = BTreeMap::new();
        for a in ankunft {
            let g = if a.r.gruppe == 0 { a.r.id } else { a.r.gruppe };
            gruppen.entry((a.herkunft, g)).or_default().push(a);
        }
        for ((herkunft, _), gruppe) in gruppen {
            let mut neu: BTreeMap<u32, u32> = BTreeMap::new();
            let mut members = Vec::new();
            for a in &gruppe {
                let eig = a.r.eig.unwrap_or_else(|| self.random_traits());
                let mut r = self.make_resident(a.r.w, eig, Some(a.r.nn.clone()));
                r.vn = a.r.vn.clone();
                r.geb = self.sim_ms - a.alter_ms;
                r.tod = self.sim_ms + a.rest_ms;
                r.gen = a.r.gen.max(1);
                self.decide_education(&mut r, true);
                neu.insert(a.r.id, r.id);
                members.push(r);
            }
            for (r, a) in members.iter_mut().zip(&gruppe) {
                r.partner = a.r.partner.and_then(|p| neu.get(&p).copied());
                if r.partner.is_some() {
                    r.stand = a.r.stand;
                    r.paar_seit = self.sim_ms - DAY;
                } else if matches!(
                    a.r.stand,
                    Familienstand::Beziehung | Familienstand::Verheiratet
                ) {
                    r.stand = Familienstand::Getrennt;
                }
                r.eltern =
                    a.r.eltern
                        .iter()
                        .filter_map(|e| neu.get(e).copied())
                        .collect();
            }
            let kinder: Vec<(u32, Vec<u32>)> =
                members.iter().map(|r| (r.id, r.eltern.clone())).collect();
            for r in members.iter_mut() {
                r.kinder = kinder
                    .iter()
                    .filter(|(_, el)| el.contains(&r.id))
                    .map(|(k, _)| *k)
                    .collect();
            }
            let Some(home) = self.find_home(members.len(), None, true) else {
                // kein Platz mehr: einzeln versuchen
                for r in members {
                    if let Some(h) = self.find_home(1, None, true) {
                        self.add_resident(r, h);
                    }
                }
                continue;
            };
            for r in members {
                self.add_resident(r, home);
            }
            let _ = herkunft;
        }
        self.seed_friendships();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::testutil::{cfg, quiet_sim};

    fn city(seed: u32, n: usize) -> Simulation {
        let mut c = cfg(seed);
        c.start_einwohner = n;
        let mut s = quiet_sim(c);
        s.init(None);
        s
    }

    /// Lässt die ersten Haushalte auswandern.
    fn send_off(s: &mut Simulation, households: usize) {
        let firsts: Vec<u32> = s.residents.keys().copied().collect();
        let mut done = BTreeSet::new();
        let mut sent = 0;
        for id in firsts {
            if sent >= households || done.contains(&id) || !s.residents.contains_key(&id) {
                continue;
            }
            let hh = s.household(id);
            done.extend(hh.iter().copied());
            s.emigrate(&hh);
            sent += 1;
        }
    }

    mod merge_research {
        use super::*;

        #[test]
        fn shared_stages_are_full_others_half() {
            let a = vec!["T1".to_string(), "S1".to_string()];
            let b = vec!["T1".to_string(), "M1".to_string()];
            let (voll, halb) = merge_research(&[a, b]);
            assert_eq!(voll, ["T1"]);
            assert_eq!(halb, ["M1", "S1"]);
        }

        #[test]
        fn a_single_city_passes_everything_on_fully() {
            let a = vec!["T1".to_string(), "T1".to_string(), "S1".to_string()];
            let (voll, halb) = merge_research(&[a]);
            assert_eq!(voll, ["S1", "T1"]);
            assert!(halb.is_empty());
        }
    }

    mod take_travellers {
        use super::*;

        #[test]
        fn empties_the_list_and_keeps_age_and_rest_of_life() {
            let mut s = city(31, 60);
            send_off(&mut s, 3);
            let n = s.life.reisende.len();
            assert!(n >= 3);
            let first = s.life.reisende[0].clone();
            s.sim_ms += 2.0 * DAY;
            let out = s.take_travellers(4);
            assert!(s.life.reisende.is_empty());
            assert_eq!(out.len(), n);
            assert_eq!(out[0].herkunft, 4);
            assert!((out[0].alter_ms - (s.sim_ms - first.geb)).abs() < 1e-6);
            assert!((out[0].rest_ms - (first.tod - s.sim_ms)).abs() < 1e-6);
        }

        #[test]
        fn travellers_who_died_on_the_way_stay_behind() {
            let mut s = city(32, 40);
            send_off(&mut s, 2);
            let n = s.life.reisende.len();
            s.life.reisende[0].tod = s.sim_ms - 1.0;
            assert_eq!(s.take_travellers(1).len(), n - 1);
        }
    }

    mod found_with_travellers {
        use super::*;

        fn new_city(origin: &mut Simulation) -> (Simulation, Vec<Ankunft>) {
            let ankunft = origin.take_travellers(1);
            let mut c = cfg(77);
            c.stadt_name = "Neuhafen".into();
            let s = quiet_sim(c);
            (s, ankunft)
        }

        #[test]
        fn travellers_move_in_as_households_with_partners() {
            let mut origin = city(33, 120);
            send_off(&mut origin, 30);
            let reisende = origin.life.reisende.clone();

            let paare = reisende.iter().filter(|r| r.partner.is_some()).count();
            let (mut s, ankunft) = new_city(&mut origin);
            let n = ankunft.len();
            s.found_with_travellers(ankunft, &[], &[]);
            assert_eq!(s.residents.len(), n, "alle finden eine Wohnung");
            let neu_paare = s.residents.values().filter(|r| r.partner.is_some()).count();
            assert_eq!(neu_paare, paare);
            for r in s.residents.values() {
                if let Some(p) = r.partner {
                    let pr = &s.residents[&p];
                    assert_eq!(pr.partner, Some(r.id));
                    assert_eq!(pr.home, r.home, "Paare wohnen zusammen");
                }
                for e in &r.eltern {
                    assert!(s.residents[e].kinder.contains(&r.id));
                }
            }
            let names: BTreeSet<String> = reisende
                .iter()
                .map(|r| format!("{} {}", r.vn, r.nn))
                .collect();
            assert!(s
                .residents
                .values()
                .all(|r| names.contains(&format!("{} {}", r.vn, r.nn))));
        }

        #[test]
        fn age_research_and_council_carry_over() {
            let mut origin = city(34, 160);
            send_off(&mut origin, 40);
            let (mut s, ankunft) = new_city(&mut origin);
            let alter: Vec<f64> = ankunft.iter().map(|a| a.alter_ms).collect();
            s.found_with_travellers(ankunft, &["T1".to_string()], &["S1".to_string()]);
            assert!(s.research.has("T1"));
            assert!(!s.research.has("S1"));
            assert!(s.research.vorrat > 0.0, "halbe Stufe als Vorrat");
            let mut neu: Vec<f64> = s.residents.values().map(|r| s.age_days(r) * DAY).collect();
            let mut alt = alter;
            neu.sort_by(f64::total_cmp);
            alt.sort_by(f64::total_cmp);
            for (a, b) in alt.iter().zip(&neu) {
                assert!((a - b).abs() < 1.0, "Alter bleibt");
            }
            if s.residents.len() >= 20 {
                assert!(!s.politics.rat.is_empty(), "Stadtrat sofort gewählt");
            }
        }
    }

    mod emigrate {
        use super::*;

        #[test]
        fn nobody_leaves_when_the_city_cap_is_reached() {
            let mut s = city(35, 40);
            s.cfg.auswandern = false;
            let n = s.residents.len();
            send_off(&mut s, 3);
            assert_eq!(s.residents.len(), n);
            assert!(s.life.reisende.is_empty());
        }

        #[test]
        fn households_travel_as_one_group() {
            let mut s = city(36, 60);
            send_off(&mut s, 5);
            let gruppen: BTreeSet<u32> = s.life.reisende.iter().map(|r| r.gruppe).collect();
            assert_eq!(gruppen.len(), 5);
            assert!(s.life.reisende.iter().all(|r| r.id != 0));
        }
    }
}
