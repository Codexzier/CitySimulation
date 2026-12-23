//! Stundentakt: Zufriedenheit, Ruhestand, Arbeitssuche, Verlauf und Tagesabschluss.

use super::model::*;
use super::stats::Stats;
use super::tech::Ziel;
use super::world::DISTRICTS;
use super::Simulation;
use crate::config::DAY;
use crate::util::{clamp, r1, round};

/// Anteil, um den sich die Zufriedenheit je Stunde des Tag-Nacht-Zyklus dem Zielwert nähert
pub const GLUECK_ANGLEICHEN: f64 = 0.35;

/// Abzug an Zufriedenheit bei vollem Mangel (Annahme; Spezifikation: „Mangel senkt Glück“)
pub const MANGEL_NAHRUNG: f64 = 20.0;
pub const MANGEL_WASSER: f64 = 15.0;
pub const MANGEL_STROM: f64 = 10.0;

impl Simulation {
    /// Jede Stunde des Tag-Nacht-Zyklus.
    pub(crate) fn on_cycle_hour(&mut self, t: f64) {
        let h = (round(self.cal.hod(t)) as i64) % 24;
        let ids: Vec<u32> = self.residents.keys().copied().collect();
        for rid in &ids {
            self.update_happiness(*rid);
        }
        self.meetings();
        self.retire_and_seek_jobs(&ids);
        if h == 12 {
            self.job_switching();
        }
        if h == 0 {
            self.new_traffic_cycle();
        }
        if h == 3 {
            self.plan_tram_lines();
        }
    }

    /// Neuer Tag-Nacht-Zyklus: Pendlerzahlen merken, Verkehrsanteile abklingen lassen.
    pub(crate) fn new_traffic_cycle(&mut self) {
        self.od_prev = std::mem::replace(
            &mut self.od_car,
            vec![vec![0.0; DISTRICTS.len()]; DISTRICTS.len()],
        );
        self.mode_ema.fuss *= 0.5;
        self.mode_ema.auto *= 0.5;
        self.mode_ema.bahn *= 0.5;
    }

    /// Ruhestand und Arbeitssuche.
    pub(crate) fn retire_and_seek_jobs(&mut self, ids: &[u32]) {
        for rid in ids {
            let Some(r) = self.residents.get(rid) else {
                continue;
            };
            let phase = self.phase(r);
            if !phase.works() && r.job.is_some() {
                if phase != Phase::Rente {
                    self.quit_job(*rid);
                    continue;
                }
                self.quit_job(*rid);
                self.set_resident(*rid, |r| {
                    r.beruf = Some(if r.w { "Rentnerin" } else { "Rentner" }.into())
                });
                if self.visible.contains_key(rid) {
                    self.show_emote(*rid, "sorglos", 5000.0);
                }
            } else if phase.works() && r.job.is_none() && r.home.is_some() {
                self.find_job(*rid);
            }
        }
    }

    pub(crate) fn update_happiness(&mut self, rid: u32) {
        self.update_happiness_by(rid, GLUECK_ANGLEICHEN);
    }

    /// Zufriedenheit neu bewerten; `rate` = Anteil, um den sie sich dem Zielwert nähert.
    pub(crate) fn update_happiness_by(&mut self, rid: u32, rate: f64) {
        let now = self.sim_ms;
        let Some(r) = self.residents.get(&rid) else {
            return;
        };
        let w = &self.weather.aktuell;
        let fx = |z: Ziel| self.effect(z);
        // Forschung: allgemeines Glück (Webstühle, Narkose, Film/TV …)
        let mut h: f64 = 55.0 + fx(Ziel::GlueckAlle);
        let phase = self.phase(r);
        let job = r.job.and_then(|j| self.buildings.get(&j));
        if phase == Phase::Rente {
            h += 8.0;
        } else if !phase.works() {
            // Kinder, Schüler und Studierende: kein Ärger über fehlende Arbeit
            h += 8.0;
        } else if let Some(job) = job {
            h += if phase == Phase::Ausbildung {
                8.0
            } else {
                12.0
            };
            h += fx(Ziel::GlueckArbeitnehmer);
            if job.kind == BuildingKind::Industrie {
                h += fx(Ziel::GlueckFabrik);
            }
        } else if self.economy.system != super::economy::System::Grundeinkommen
            && (self.economy.system != super::economy::System::Anarchie || self.wants_job(r))
        {
            // BGE und Post-Arbeit-Gesellschaft nehmen den Ärger über Arbeitslosigkeit;
            // im Grundeinkommen-System ist Arbeitslosigkeit freiwillig und kein Drama
            h -= 18.0 * (1.0 + fx(Ziel::ArbeitslosAerger)).max(0.0);
        }
        // KI und Autonome Fertigung: Fabrikarbeiter fürchten um ihre Stelle (bis KI-Ethik)
        if job.is_some_and(|j| j.kind == BuildingKind::Industrie)
            && (self.research.has("T8") || self.research.has("T11"))
        {
            h -= 4.0 * (1.0 + fx(Ziel::AutomationAerger)).max(0.0);
        }
        // Wirtschaft: Haushaltslage, Warenmangel, Lohnanreiz
        h += self.economy_happiness(r);
        // Katastrophen und eigene Krankheit
        h += self.disaster_happiness(r);
        // Opfer, Haft, Sozialdienst
        h += self.crime_happiness(r);
        h += self.politics_happiness(r);
        if r.w {
            h += fx(Ziel::GlueckFrauen);
        }
        // Überwachung (Vorhersagende Analyse) entfällt mit KI-Ethik
        if !self.research.has("S9") {
            h += fx(Ziel::Ueberwachung);
        }
        let pendel = (1.0 + fx(Ziel::PendelAerger)).max(0.0);
        if r.pendel > 0.0 {
            h -= clamp((r.pendel - 60.0) / 8.0, 0.0, 18.0) * pendel;
        }
        if r.stau != 0.0 && now - r.stau < self.cycle_ms {
            h -= 8.0;
        }
        if let Some(home) = r.home.and_then(|id| self.buildings.get(&id)) {
            let plot = &self.world.plots[home.plot];
            h -= (100.0 - self.aqi_at(Some(plot.front))) * 0.25;
            h += [0.0, 6.0, 2.0, -1.0][home.level as usize];
            if home.level >= 3 {
                h += fx(Ziel::GlueckHochhaus);
            }
            if plot.dist < 12.0 {
                h += 4.0 + fx(Ziel::GlueckPark); // Park in der Nähe
            }
            if self
                .transit
                .stations
                .iter()
                .any(|st| (st.x - plot.x).abs() + (st.z - plot.z).abs() < 10.0)
            {
                h += 3.0;
            }
        }
        use super::weather::WeatherType::*;
        // Impressionismus: Sonne wirkt doppelt; Rundfunk: Wetterärger halbiert
        let aerger = (1.0 + fx(Ziel::WetterAerger)).max(0.0);
        if matches!(w.typ, Klar | Heiter) && (12.0..=26.0).contains(&w.temp) {
            h += 6.0 * (1.0 + fx(Ziel::Sonne));
        }
        if matches!(w.typ, Regen | Gewitter) {
            h -= 4.0 * aerger;
        }
        if w.temp > 28.0 {
            h -= 6.0 * aerger;
        }
        if w.temp < -5.0 {
            h -= 4.0 * aerger;
        }
        if r.partner.is_some() {
            h += 10.0;
        }
        // Kinder machen glücklich (+5 je Kind, höchstens +10); Einsamkeit −10
        let kids = r
            .kinder
            .iter()
            .filter(|k| self.residents.contains_key(k))
            .count();
        h += (5.0 * kids as f64).min(10.0);
        if self.lonely(r) {
            h -= 10.0;
        }
        if r.umzug != 0.0 {
            let umzug = (1.0 + fx(Ziel::UmzugAerger)).max(0.0);
            h -= 20.0 * umzug * (-(now - r.umzug) / (2.0 * DAY)).exp();
        }
        if r.trauer != 0.0 {
            h -= 15.0 * (-(now - r.trauer) / (3.0 * DAY)).exp();
        }
        // Versorgungsmangel (Anteil des ungedeckten Bedarfs)
        let m = &self.supply.mangel;
        h -= MANGEL_NAHRUNG * m.nahrung.min(1.0)
            + MANGEL_WASSER * m.wasser.min(1.0)
            + MANGEL_STROM * m.strom.min(1.0);
        // Wohlfahrtsstaat: Arbeitslose und Rentner fallen nicht unter 30
        let boden = fx(Ziel::GlueckBoden);
        if boden > 0.0 && (!phase.works() || job.is_none()) {
            h = h.max(boden);
        }
        let h = clamp(h, 0.0, 100.0);
        self.set_resident(rid, |r| {
            r.glueck = clamp(r.glueck + (h - r.glueck) * rate, 0.0, 100.0)
        });
    }

    /// Jede volle Stunde: Wetter, Verlauf, Tagesabschluss.
    pub(crate) fn on_hour(&mut self, t: f64) {
        self.hour_systems(t, true);
        self.hour_sample(t);
    }

    /// Stündliche Rechnung ohne Verlauf; `leben` = auch Bildungswege und Schulen planen.
    pub(crate) fn hour_systems(&mut self, t: f64, leben: bool) {
        self.update_weather();
        self.supply_hour(t);
        self.disaster_hour();
        self.plan_research();
        if leben {
            self.life_hour();
            self.plan_education();
        }
    }

    /// Stundenwert für den Verlauf; um Mitternacht der Tagesabschluss.
    pub(crate) fn hour_sample(&mut self, t: f64) {
        let st = self.compute_stats();
        let v = &st.versorgung;
        let sample = HourSample {
            t,
            einwohner: st.einwohner,
            zufriedenheit: st.zufriedenheit,
            luft: st.luft.index,
            emission: round(st.emission.kg_h),
            arbeitslose: st.arbeitslose,
            unterwegs: st.unterwegs,
            nahrung: v.nahrung.tage,
            strom: v.strom.auslastung,
            wasser: v.wasser.auslastung,
        };
        self.history.stunden.push(sample.clone());
        if self.history.stunden.len() > 24 * 7 {
            self.history.stunden.remove(0);
        }
        self.day_acc.glueck += st.zufriedenheit;
        self.day_acc.luft += st.luft.index;
        self.day_acc.arbeitslose += st.arbeitslose as f64;
        self.day_acc.samples += 1;
        self.emit(Event::Hist {
            stunde: Some(sample),
            tag: None,
        });
        if t % DAY == 0.0 {
            self.close_day(t, &st);
        }
    }

    fn close_day(&mut self, t: f64, st: &Stats) {
        self.life_day();
        let acc = std::mem::take(&mut self.day_acc);
        let n = f64::from(acc.samples.max(1));
        let trips = (acc.fuss + acc.auto + acc.bahn).max(1.0);
        let lv = st.bebauung.wohngebaeude;
        let supply = self.close_supply_day();
        self.research_day();
        self.economy_day();
        self.disaster_day();
        self.crime_day();
        self.politics_day();
        self.anarchy_day();
        let krimi = self.crime.tage.last().cloned().unwrap_or_default();
        let kranke = self.residents.values().filter(|r| self.is_sick(r)).count();
        let katastrophen: Vec<_> = super::disaster::ARTEN
            .into_iter()
            .filter(|a| self.disaster(*a) > 0.0)
            .collect();
        let day = DaySample {
            tag: round(t / DAY) as i64,
            wirtschaft: Some(self.economy.kennzahlen.fuer_verlauf()),
            datum: self.clock.now().format("%Y-%m-%d").to_string(),
            jahr: ((t - 1.0) / self.cfg.jahr_ms).floor() as i64 + 1,
            einwohner: st.einwohner,
            zufriedenheit: round(acc.glueck / n),
            luft: round(acc.luft / n),
            emission_t: round(acc.emission_kg / 100.0) / 10.0,
            arbeitslose: round(acc.arbeitslose / n),
            zuzuege: acc.zuzuege,
            tode: acc.tode,
            haeuser: lv[0],
            mehrfamilienhaeuser: lv[1],
            hochhaeuser: lv[2],
            fabriken: st.bebauung.industrie,
            bebauung: st.bebauung.prozent,
            tramlinien: self.transit.tram_count(),
            fuss: round((acc.fuss / trips) * 100.0),
            auto: round((acc.auto / trips) * 100.0),
            bahn: round((acc.bahn / trips) * 100.0),
            nahrung: st.versorgung.nahrung.tage,
            nahrung_bilanz: r1(supply.nahrung.bilanz()),
            nahrung_fehlend: r1(supply.nahrung.fehlend),
            strom: st.versorgung.strom.auslastung,
            bauern: st.versorgung.nahrung.bauern,
            geburten: acc.geburten,
            auswanderer: acc.auswanderer,
            paare: st.leben.paare,
            ehen: st.leben.ehen,
            phasen: st.alter,
            freunde: st.leben.freunde_avg,
            kranke,
            katastrophen,
            taten: krimi.bekannt,
            aufgeklaert: krimi.aufgeklaert,
            verurteilt: krimi.verurteilt,
            proteste: krimi.proteste,
            streiks: krimi.streiks,
        };
        self.history.tage.push(day.clone());
        while self.history.tage.len() > self.cfg.historie_tage {
            self.history.tage.remove(0);
        }
        // Stadterweiterung erst am Ende des Takts (Laden setzt die Stundenuhren neu)
        if self.map_should_grow() {
            self.karte_wachsen = true;
        }
        self.emit(Event::Hist {
            stunde: None,
            tag: Some(Box::new(day)),
        });
    }
}

#[cfg(test)]
mod tests {
    use crate::config::{DAY, HOUR};
    use crate::sim::testutil::sim;

    mod on_hour {
        use super::*;

        #[test]
        fn each_hour_adds_sample_and_day_closes_at_midnight() {
            let mut s = sim(10);
            for _ in 0..(24 * 60) {
                s.step(60_000.0);
            }
            assert_eq!(s.history.stunden.len(), 24);
            assert_eq!(s.history.tage.len(), 1);
            let day = &s.history.tage[0];
            assert_eq!(day.tag, 1);
            assert_eq!(day.jahr, 1);
            assert_eq!(day.datum, "2026-12-10");
            assert_eq!(s.day_acc.samples, 0);
            assert!((s.sim_ms - DAY).abs() < 1.0);
        }

        #[test]
        fn hourly_sample_is_capped_at_one_week() {
            let mut s = sim(10);
            for h in 1..=(24 * 8) {
                s.on_hour(h as f64 * HOUR + 1.0);
            }
            assert_eq!(s.history.stunden.len(), 24 * 7);
        }
    }

    mod update_happiness {
        use super::*;

        #[test]
        fn unemployed_resident_gets_unhappier() {
            let mut s = sim(11);
            let rid = *s.residents.keys().next().unwrap();
            s.quit_job(rid);
            s.set_resident(rid, |r| r.glueck = 80.0);
            for _ in 0..10 {
                s.update_happiness(rid);
            }
            assert!(s.residents[&rid].glueck < 60.0);
        }

        #[test]
        fn shortage_lowers_happiness() {
            let mut a = sim(11);
            let mut b = sim(11);
            let rid = *a.residents.keys().next().unwrap();
            b.supply.mangel.nahrung = 1.0;
            b.supply.mangel.strom = 0.5;
            for _ in 0..10 {
                a.update_happiness(rid);
                b.update_happiness(rid);
            }
            let (ga, gb) = (a.residents[&rid].glueck, b.residents[&rid].glueck);
            // voller Nahrungsmangel −20, halber Strommangel −5
            assert!((ga - gb - 25.0).abs() < 1.0, "{ga} vs {gb}");
        }

        #[test]
        fn shortage_counts_at_most_fully() {
            let mut a = sim(11);
            let mut b = sim(11);
            let rid = *a.residents.keys().next().unwrap();
            a.supply.mangel.wasser = 1.0;
            b.supply.mangel.wasser = 9.0;
            for _ in 0..10 {
                a.update_happiness(rid);
                b.update_happiness(rid);
            }
            assert_eq!(a.residents[&rid].glueck, b.residents[&rid].glueck);
        }

        #[test]
        fn happiness_stays_within_0_and_100() {
            let mut s = sim(11);
            let rid = *s.residents.keys().next().unwrap();
            s.set_resident(rid, |r| {
                r.umzug = 1.0;
                r.trauer = 1.0;
                r.glueck = 0.0;
            });
            for _ in 0..20 {
                s.update_happiness(rid);
                let g = s.residents[&rid].glueck;
                assert!((0.0..=100.0).contains(&g));
            }
        }
    }

    mod research_happiness {
        use super::*;
        use crate::sim::testutil::learn;

        fn settle(s: &mut crate::sim::Simulation, rid: u32) -> f64 {
            for _ in 0..30 {
                s.update_happiness(rid);
            }
            s.residents[&rid].glueck
        }

        #[test]
        fn looms_make_everybody_two_points_happier() {
            let mut a = sim(71);
            let mut b = sim(71);
            learn(&mut b, &["T1", "T2"]);
            let rid = *a.residents.keys().next().unwrap();
            let (ga, gb) = (settle(&mut a, rid), settle(&mut b, rid));
            assert!((gb - ga - 2.0).abs() < 0.5 || gb == 100.0, "{ga} {gb}");
        }

        #[test]
        fn welfare_state_keeps_the_unemployed_at_30() {
            let mut s = sim(71);
            let rid = *s.residents.keys().next().unwrap();
            s.quit_job(rid);
            s.supply.mangel.nahrung = 1.0;
            s.supply.mangel.wasser = 1.0;
            s.set_resident(rid, |r| r.umzug = 1.0);
            let low = settle(&mut s, rid);
            learn(&mut s, &["M1", "S1", "T1", "S2", "S3", "S4", "S5"]);
            let floor = settle(&mut s, rid);
            assert!(floor >= 29.9 && floor > low, "{low} {floor}");
        }
    }
}
