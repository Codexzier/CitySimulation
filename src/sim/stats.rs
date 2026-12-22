//! Kennzahlen der Stadt für Infoleiste, Verlauf und Export.

use super::calendar::ClockInfo;
use super::environment::AirQuality;
use super::model::*;
use super::research::ResearchSummary;
use super::supply::SupplyStats;
use super::weather::Weather;
use super::Simulation;
use crate::util::{r1, round, ser_num};
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Emission {
    #[serde(serialize_with = "ser_num")]
    pub kg_h: f64,
    #[serde(serialize_with = "ser_num")]
    pub heute_t: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Bebauung {
    #[serde(serialize_with = "ser_num")]
    pub prozent: f64,
    pub wohngebaeude: [usize; 3],
    pub industrie: usize,
    pub versorgung: usize,
    pub oeffentlich: usize,
    #[serde(serialize_with = "ser_num")]
    pub dichte: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Verkehr {
    #[serde(serialize_with = "ser_num")]
    pub fuss: f64,
    #[serde(serialize_with = "ser_num")]
    pub auto: f64,
    #[serde(serialize_with = "ser_num")]
    pub bahn: f64,
    pub autos_aktiv: usize,
    pub linien: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct Kapazitaet {
    pub wohnen: usize,
    pub jobs: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Leistung {
    #[serde(serialize_with = "ser_num")]
    pub cpu: f64,
    #[serde(serialize_with = "ser_num")]
    pub limit: f64,
    #[serde(serialize_with = "ser_num")]
    pub max_einwohner: f64,
    pub gedrosselt: bool,
    /// erreichte Rate; liegt unter der gewählten, wenn das CPU-Budget nicht reicht
    #[serde(serialize_with = "ser_num")]
    pub rate: f64,
}

/// Einwohnerleben für Infoleiste und Verlauf.
#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct LifeStats {
    pub geburten_heute: u32,
    pub tode_heute: u32,
    pub auswanderer_heute: u32,
    pub paare: usize,
    pub ehen: usize,
    pub singles: usize,
    pub einsam: usize,
    #[serde(serialize_with = "ser_num")]
    pub freunde_avg: f64,
    pub reisende: usize,
    pub generationen: u16,
    pub hoechstzahl: usize,
    /// seit 3 Tagen mehr Tode als Geburten
    pub warnung: bool,
    pub ausgestorben: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Stats {
    pub einwohner: usize,
    pub arbeit: usize,
    pub zuhause: usize,
    pub unterwegs: usize,
    pub arbeitslose: usize,
    pub rentner: usize,
    pub azubis: usize,
    #[serde(serialize_with = "ser_num")]
    pub zufriedenheit: f64,
    /// Lebensphasen: Kinder, Schüler, Azubis und Studierende, Berufstätige, Rentner
    pub alter: [usize; 5],
    pub leben: LifeStats,
    pub luft: AirQuality,
    pub emission: Emission,
    pub bebauung: Bebauung,
    pub verkehr: Verkehr,
    pub kapazitaet: Kapazitaet,
    pub zuzug: Zuzug,
    pub leistung: Leistung,
    pub zeit: ClockInfo,
    pub wetter: Weather,
    pub versorgung: SupplyStats,
    pub forschung: ResearchSummary,
    pub wirtschaft: WirtschaftStats,
    pub katastrophen: crate::sim::disaster::DisasterStats,
    pub kriminalitaet: crate::sim::crime::CrimeStats,
    /// Kurzfassung der Politik (Rat, Steuern, Gesetze)
    pub politik: serde_json::Value,
}

/// Wirtschaftsansicht: System und die Kennzahlen des letzten Tages.
#[derive(Debug, Clone, Serialize)]
pub struct WirtschaftStats {
    pub system: crate::sim::economy::System,
    pub name: &'static str,
    /// Phase der Anarchie (nur in der Anarchie)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lage: Option<&'static str>,
    #[serde(flatten)]
    pub k: crate::sim::economy::Kennzahlen,
}

impl Simulation {
    pub fn compute_stats(&self) -> Stats {
        let (mut arbeit, mut zuhause, mut unterwegs, mut arbeitslose, mut rentner, mut azubis) =
            (0, 0, 0, 0, 0, 0);
        let mut glueck = 0.0;
        let mut alter = [0usize; 5];
        let mut leben = LifeStats {
            geburten_heute: self.day_acc.geburten,
            tode_heute: self.day_acc.tode,
            auswanderer_heute: self.day_acc.auswanderer,
            reisende: self.life.reisende.len(),
            generationen: self.life.generationen,
            hoechstzahl: self.life.hoechstzahl.max(self.residents.len()),
            warnung: self.life.minus_tage >= super::life::WARNUNG_TAGE,
            ausgestorben: self.life.ausgestorben.is_some(),
            ..LifeStats::default()
        };
        let mut freunde = 0usize;
        for r in self.residents.values() {
            match r.ort {
                Ort::Work => arbeit += 1,
                Ort::Home => zuhause += 1,
                _ => unterwegs += 1,
            }
            let phase = self.phase(r);
            match phase {
                Phase::Rente => rentner += 1,
                p if !p.works() => {}
                _ if r.job.is_none() => arbeitslose += 1,
                Phase::Ausbildung => azubis += 1,
                _ => {}
            }
            alter[match phase {
                Phase::Kind => 0,
                Phase::Schule => 1,
                Phase::Ausbildung | Phase::Studium => 2,
                Phase::Beruf => 3,
                Phase::Rente => 4,
            }] += 1;
            glueck += r.glueck;
            match r.partner {
                Some(p) if p > r.id || !self.residents.contains_key(&p) => {
                    leben.paare += 1;
                    if r.stand == Familienstand::Verheiratet {
                        leben.ehen += 1;
                    }
                }
                Some(_) => {}
                None if phase >= Phase::Ausbildung => leben.singles += 1,
                None => {}
            }
            let f = self.social.friends(r.id);
            freunde += f;
            if self.lonely(r) {
                leben.einsam += 1;
            }
        }
        if !self.residents.is_empty() {
            leben.freunde_avg = r1(freunde as f64 / self.residents.len() as f64);
        }
        let mut lv = [0usize; 3];
        let (mut industrie, mut versorgung, mut oeffentlich, mut kapazitaet, mut jobs) =
            (0, 0, 0, 0, 0);
        for b in self.buildings.values() {
            match b.kind {
                BuildingKind::Wohnen => {
                    lv[(b.level as usize).clamp(1, 3) - 1] += 1;
                    kapazitaet += self.capacity(b.level);
                }
                BuildingKind::Industrie => {
                    industrie += 1;
                    jobs += b.jobs;
                }
                BuildingKind::Versorgung => {
                    versorgung += 1;
                    jobs += b.jobs;
                }
                BuildingKind::Oeffentlich => {
                    oeffentlich += 1;
                    jobs += b.jobs;
                }
            }
        }
        let plots_total = self.world.plots.len().max(1);
        let used = self
            .world
            .plots
            .iter()
            .filter(|p| p.building_id.is_some())
            .count();
        let pop = self.residents.len();
        let m = &self.mode_ema;
        let msum = (m.fuss + m.auto + m.bahn).max(1e-6);
        let autos = self.visible.values().filter(|v| v.k == "c").count();
        let wohn_bloecke = lv[0] + lv[1] + lv[2];
        Stats {
            einwohner: pop,
            arbeit,
            zuhause,
            unterwegs,
            arbeitslose,
            rentner,
            azubis,
            zufriedenheit: if pop > 0 {
                round(glueck / pop as f64)
            } else {
                0.0
            },
            alter,
            leben,
            luft: self.air_quality(),
            emission: Emission {
                kg_h: round(self.emission_rate),
                heute_t: round(self.day_acc.emission_kg / 100.0) / 10.0,
            },
            bebauung: Bebauung {
                prozent: round(used as f64 / plots_total as f64 * 100.0),
                wohngebaeude: lv,
                industrie,
                versorgung,
                oeffentlich,
                dichte: if wohn_bloecke > 0 {
                    r1(pop as f64 / wohn_bloecke as f64)
                } else {
                    0.0
                },
            },
            verkehr: Verkehr {
                fuss: round(m.fuss / msum * 100.0),
                auto: round(m.auto / msum * 100.0),
                bahn: round(m.bahn / msum * 100.0),
                autos_aktiv: autos,
                linien: self.transit.tram_count(),
            },
            kapazitaet: Kapazitaet {
                wohnen: kapazitaet,
                jobs,
            },
            zuzug: self.zuzug.clone(),
            leistung: Leistung {
                cpu: r1(self.perf.cpu),
                limit: self.cfg.cpu_limit_prozent,
                max_einwohner: round(self.perf.limit_einwohner),
                gedrosselt: self.perf.gedrosselt,
                rate: self.perf.rate_ist.min(self.rate()).round(),
            },
            zeit: self.cal.clock_info(self.sim_ms),
            wetter: self.weather.aktuell.clone(),
            versorgung: self.supply_stats(),
            forschung: self.research_summary(),
            wirtschaft: WirtschaftStats {
                system: self.economy.system,
                name: self.economy.system.name(),
                lage: self.economy.anarchie.as_ref().map(|a| a.lage.name()),
                k: self.economy.kennzahlen.clone(),
            },
            katastrophen: self.disaster_stats(),
            kriminalitaet: self.crime_stats(),
            politik: self.politics_summary(),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::sim::testutil::sim;

    mod compute_stats {
        use super::*;

        #[test]
        fn new_city_counts_start_residents_and_factories() {
            let s = sim(12);
            let st = s.compute_stats();
            assert_eq!(st.einwohner, 8);
            assert_eq!(st.arbeit + st.zuhause + st.unterwegs, 8);
            assert!(st.bebauung.industrie >= 3);
            assert_eq!(st.zeit.tag, 1);
            assert_eq!(st.zeit.jahreszeit, "Frühling");
            assert_eq!(st.wetter.quelle, "zufall");
        }

        #[test]
        fn stats_json_uses_previous_field_names() {
            let s = sim(12);
            let v = serde_json::to_value(s.compute_stats()).unwrap();
            for key in [
                "einwohner",
                "luft",
                "emission",
                "bebauung",
                "verkehr",
                "kapazitaet",
                "zuzug",
                "leistung",
                "zeit",
                "wetter",
                "versorgung",
            ] {
                assert!(v.get(key).is_some(), "{key}");
            }
            assert!(v["versorgung"]["nahrung"].get("bauernSoll").is_some());
            assert!(v["versorgung"]["strom"].get("auslastung").is_some());
            assert!(v["emission"].get("kgH").is_some());
            assert!(v["verkehr"].get("autosAktiv").is_some());
            assert!(v["leistung"].get("maxEinwohner").is_some());
            assert!(v["zeit"].get("jahresAnteil").is_some());
            assert!(v["wetter"].get("windRichtung").is_some());
        }
    }
}
