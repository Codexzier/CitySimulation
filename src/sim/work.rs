//! Arbeit: Fabriken, Arbeitssuche und Jobwechsel.

use super::catalog;
use super::model::*;
use super::names::{berufe, betriebsnamen, branchen_je_viertel};
use super::population::address;
use super::supply::FARM;
use super::tech::Ziel;
use super::world::{World, DISTRICTS, IND_DISTRICTS};
use super::Simulation;
use crate::util::{clamp, round};

pub(crate) const IND_STREETS: [&str; 6] = [
    "Werkstraße",
    "Industriering",
    "Hafenstraße",
    "Gewerbeweg",
    "Kanalstraße",
    "Schmiedestraße",
];

/// Grundfläche der Industriegebäude (aus den Modellen) → Arbeitsplätze
const IND_SIZES: [(char, f64, f64); 20] = [
    ('a', 2.08, 1.24),
    ('b', 2.08, 1.26),
    ('c', 1.88, 2.11),
    ('d', 0.88, 1.42),
    ('e', 1.68, 1.29),
    ('f', 1.79, 1.28),
    ('g', 1.68, 1.28),
    ('h', 1.32, 1.31),
    ('i', 1.03, 1.3),
    ('j', 1.03, 1.3),
    ('k', 1.3, 0.91),
    ('l', 2.08, 1.87),
    ('m', 1.32, 1.7),
    ('n', 0.98, 1.42),
    ('o', 0.88, 1.24),
    ('p', 1.68, 0.99),
    ('q', 2.14, 1.77),
    ('r', 2.48, 1.27),
    ('s', 2.12, 0.92),
    ('t', 1.72, 1.39),
];

impl Simulation {
    /// Baut eine Fabrik im Industrieviertel `d`; `None`, wenn kein Grundstück frei ist.
    /// Kraftwerke (Branche Energie) baut nur die Versorgung, wenn Strom knapp wird.
    pub(crate) fn build_factory(&mut self, d: usize) -> Option<u32> {
        self.build_factory_of(d, None)
    }

    pub(crate) fn build_factory_of(&mut self, d: usize, branche: Option<&str>) -> Option<u32> {
        let plot_id = self.world.district_plots[d]
            .iter()
            .copied()
            .find(|p| self.world.plots[*p].is_free())?;
        let (letter, _, _) = *self.rng.pick(&IND_SIZES);
        let branche: &str = match branche {
            Some(b) => b,
            None => {
                let mut pool: Vec<&str> = branchen_je_viertel(d)
                    .iter()
                    .copied()
                    .filter(|b| *b != "Energie")
                    .collect();
                // Technik 2 Webstühle: neue Branche im Metallviertel
                if d == 1 && self.effect(Ziel::BrancheTextil) > 0.0 {
                    pool.push("Textil");
                }
                self.rng.pick(&pool)
            }
        };
        let variante = letter as u8 - b'a';
        let jobs = self.factory_jobs(variante, branche);
        let name = format!(
            "{} {}",
            self.rng.pick(betriebsnamen(branche)),
            DISTRICTS[d].name
        );
        let id = self.next_bid;
        self.next_bid += 1;
        let b = Building {
            id,
            kind: BuildingKind::Industrie,
            plot: plot_id,
            d,
            level: 1,
            key: catalog::factory_key(branche).to_string(),
            variante,
            model: None,
            bewohner: Vec::new(),
            arbeiter: Vec::new(),
            jobs,
            anwesend: 0,
            gebaut: self.sim_ms,
            adresse: address(&self.world.plots[plot_id], &IND_STREETS),
            umgebaut: None,
            branche: Some(branche.to_string()),
            name: Some(name),
            extra: Vec::new(),
        };
        self.add_building(b);
        Some(id)
    }

    /// Arbeitsplätze einer Fabrik: Grundfläche des Modells × 6 (6–26), mit
    /// Forschung mehr (Dampfmaschine, Fließband) oder weniger (Autonome Fertigung).
    pub(crate) fn factory_jobs(&self, variante: u8, branche: &str) -> u32 {
        let (_, sx, sz) = IND_SIZES[usize::from(variante) % IND_SIZES.len()];
        let base = clamp(round(sx * sz * 6.0), 6.0, 26.0);
        let mut f = 1.0 + self.effect(Ziel::FabrikJobs);
        if branche == "Logistik" {
            f += self.effect(Ziel::LogistikJobs);
        }
        // Kapitalismus: Konjunktur ±10 %
        round(base * f.max(0.1) * self.job_factor()).max(2.0) as u32
    }

    /// Stellen aller Fabriken nach der Forschung neu setzen; wer keinen Platz mehr
    /// hat (zuletzt Eingestellte zuerst), sucht neue Arbeit.
    pub(crate) fn refresh_factory_jobs(&mut self) {
        let ids: Vec<u32> = self
            .buildings
            .values()
            .filter(|b| b.kind == BuildingKind::Industrie)
            .map(|b| b.id)
            .collect();
        for id in ids {
            let (variante, branche) = {
                let b = &self.buildings[&id];
                (b.variante, b.branche.clone().unwrap_or_default())
            };
            let jobs = self.factory_jobs(variante, &branche);
            let Some(b) = self.buildings.get_mut(&id) else {
                continue;
            };
            b.jobs = jobs;
            let extra: Vec<u32> = b.arbeiter.iter().skip(jobs as usize).copied().collect();
            for rid in extra {
                self.quit_job(rid);
            }
        }
    }

    /// Neue Fabrik im Industriegebiet mit den wenigsten Stellen (mit freiem Grundstück).
    pub(crate) fn build_factory_for_jobs(&mut self) -> Option<u32> {
        let d = self.factory_district()?;
        self.build_factory(d)
    }

    /// Industriegebiet mit den wenigsten Stellen, das noch ein freies Grundstück hat.
    pub(crate) fn factory_district(&mut self) -> Option<usize> {
        let mut order: Vec<(usize, f64)> = IND_DISTRICTS
            .iter()
            .map(|x| (*x, self.district_jobs(*x) as f64 + self.rng.next()))
            .collect();
        order.sort_by(|a, b| a.1.total_cmp(&b.1));
        order.iter().map(|x| x.0).find(|x| {
            self.world.district_plots[*x]
                .iter()
                .any(|p| self.world.plots[*p].is_free())
        })
    }

    /// Sucht Arbeit in der Nähe; baut eine Fabrik, wenn keine Stelle frei ist.
    /// Solange Bauern fehlen, werden zuerst Stellen auf den Bauernhöfen besetzt;
    /// sonst nimmt niemand eine weitere Stelle auf einem Hof an.
    pub(crate) fn find_job(&mut self, rid: u32) -> bool {
        let need_farmers = self.farmers() < self.farmers_needed();
        let Some(r) = self.residents.get(&rid) else {
            return false;
        };
        if !self.phase(r).works() || !self.wants_job(r) {
            return false;
        }
        // Vorstrafe: Bewerbungen scheitern öfter
        if self.has_record(rid) && self.rng.chance(super::crime::VORSTRAFE_ABLEHNUNG) {
            return false;
        }
        let Some(home) = r.home.and_then(|h| self.buildings.get(&h)) else {
            return false;
        };
        let hp = &self.world.plots[home.plot];
        let mut cands: Vec<(u32, f64)> = Vec::new();
        let mut farms: Vec<(u32, f64)> = Vec::new();
        for b in self.buildings.values() {
            if b.kind == BuildingKind::Wohnen || !self.may_take(r, b) {
                continue;
            }
            let free = b.jobs as i64 - b.arbeiter.len() as i64;
            if free <= 0 {
                continue;
            }
            let p = &self.world.plots[b.plot];
            let blocks = World::blocks_between(hp.x, hp.z, p.x, p.z);
            let weight = free as f64 / (1.0 + blocks / 10.0);
            if b.key == FARM {
                farms.push((b.id, weight));
            } else {
                cands.push((b.id, weight));
            }
        }
        if need_farmers && !farms.is_empty() {
            cands = farms;
        }
        if cands.is_empty() {
            // ob für Arbeitsuchende gebaut wird, entscheidet das Wirtschaftssystem
            if !self.factory_for_jobs() {
                return false;
            }
            let Some(nb) = self.build_factory_for_jobs() else {
                return false;
            };
            cands.push((nb, 1.0));
        }
        let Some(job) = self.rng.weighted(&cands) else {
            return false;
        };
        self.take_job(rid, job);
        true
    }

    pub(crate) fn take_job(&mut self, rid: u32, job: u32) {
        self.quit_job(rid);
        let Some(b) = self.buildings.get_mut(&job) else {
            return;
        };
        b.arbeiter.push(rid);
        let branche = b.branche.clone().unwrap_or_default();
        let pair = *self.rng.pick(berufe(&branche));
        if let Some(r) = self.residents.get_mut(&rid) {
            r.job = Some(job);
            r.beruf = Some(if r.w { pair.1 } else { pair.0 }.to_string());
        }
    }

    pub(crate) fn quit_job(&mut self, rid: u32) {
        let Some(r) = self.residents.get_mut(&rid) else {
            return;
        };
        let Some(job) = r.job.take() else { return };
        let at_work = r.at_work;
        r.at_work = false;
        if let Some(b) = self.buildings.get_mut(&job) {
            b.arbeiter.retain(|x| *x != rid);
            if at_work {
                b.anwesend = b.anwesend.saturating_sub(1);
            }
        }
    }

    pub fn district_jobs(&self, d: usize) -> u32 {
        self.buildings
            .values()
            .filter(|b| b.kind == BuildingKind::Industrie && b.d == d)
            .map(|b| b.jobs)
            .sum()
    }

    /// Wer lange mit dem Auto pendelt, sucht sich manchmal Arbeit in der Nähe.
    pub(crate) fn job_switching(&mut self) {
        let ids: Vec<u32> = self.residents.keys().copied().collect();
        for rid in ids {
            let Some(r) = self.residents.get(&rid) else {
                continue;
            };
            if r.job.is_none()
                || r.modus != Some(TravelMode::Auto)
                || r.pendel < 40.0
                || !self.rng.chance(0.12)
                || self.politics.is_member(rid)
            {
                continue;
            }
            let (job, at_work) = (r.job, r.at_work);
            if job
                .and_then(|j| self.buildings.get(&j))
                .is_some_and(|b| b.key == FARM)
            {
                continue; // Bauern bleiben auf dem Hof
            }
            let Some(home) = r.home.and_then(|h| self.buildings.get(&h)) else {
                continue;
            };
            let hp = &self.world.plots[home.plot];
            let mut best: Option<(u32, f64)> = None;
            for b in self.buildings.values() {
                if b.kind != BuildingKind::Industrie
                    || Some(b.id) == job
                    || b.arbeiter.len() >= b.jobs as usize
                {
                    continue;
                }
                let p = &self.world.plots[b.plot];
                let d = World::blocks_between(hp.x, hp.z, p.x, p.z);
                if d <= self.cfg.zu_fuss_bloecke && best.map(|bb| d < bb.1).unwrap_or(true) {
                    best = Some((b.id, d));
                }
            }
            if let Some((bid, _)) = best {
                if at_work {
                    // Wechsel erst wirksam, wenn die Schicht vorbei ist
                    continue;
                }
                self.take_job(rid, bid);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::sim::model::BuildingKind;
    use crate::sim::supply::FARM;
    use crate::sim::testutil::sim;

    mod build_factory {
        use super::*;

        #[test]
        fn factory_has_branch_name_and_jobs() {
            let mut s = sim(4);
            let id = s.build_factory(3).expect("Fabrik");
            let b = &s.buildings[&id];
            assert_eq!(b.kind, BuildingKind::Industrie);
            // Kraftwerke baut nur die Versorgung
            assert_eq!(b.branche.as_deref(), Some("Chemie"));
            assert_eq!(b.key, "fabrik_chemie");
            assert!(b.name.as_ref().unwrap().ends_with("Chemiepark"));
            assert!((6..=26).contains(&b.jobs));
        }

        #[test]
        fn power_plant_only_on_request() {
            let mut s = sim(4);
            let id = s.build_factory_of(3, Some("Energie")).expect("Kraftwerk");
            assert_eq!(s.buildings[&id].key, "fabrik_energie");
        }

        #[test]
        fn no_free_plot_gives_none() {
            let mut s = sim(4);
            for p in s.world.plots.iter_mut() {
                p.blocked = true;
            }
            assert!(s.build_factory(1).is_none());
        }
    }

    mod take_job {
        use super::*;

        #[test]
        fn switching_job_moves_worker_and_sets_profession() {
            let mut s = sim(5);
            let rid = *s.residents.keys().next().unwrap();
            let old = s.residents[&rid].job.unwrap();
            let new = s.build_factory(5).unwrap();
            s.take_job(rid, new);
            assert!(!s.buildings[&old].arbeiter.contains(&rid));
            assert!(s.buildings[&new].arbeiter.contains(&rid));
            assert_eq!(s.residents[&rid].job, Some(new));
            assert!(s.residents[&rid].beruf.is_some());
        }

        #[test]
        fn farm_jobs_come_first_while_farmers_are_missing() {
            let mut s = sim(6);
            for _ in 0..30 {
                s.spawn_resident(0.0);
            }
            s.plan_supply();
            let rid = s.spawn_resident(0.0).unwrap();
            s.quit_job(rid);
            // alle Bauern entlassen, damit sicher welche fehlen
            let farmers: Vec<u32> = s
                .residents
                .values()
                .filter(|r| r.job.is_some_and(|j| s.buildings[&j].key == FARM))
                .map(|r| r.id)
                .collect();
            for f in farmers {
                s.quit_job(f);
            }
            assert!(s.find_job(rid));
            let job = s.residents[&rid].job.unwrap();
            assert_eq!(s.buildings[&job].key, FARM);
            assert_eq!(s.buildings[&job].kind, BuildingKind::Versorgung);
        }

        #[test]
        fn no_extra_farmers_when_enough() {
            let mut s = sim(6);
            s.recruit_farmers();
            assert!(s.farmers() >= s.farmers_needed());
            let rid = s.spawn_resident(0.0).unwrap();
            s.quit_job(rid);
            // 9 Einwohner → 2 Bauern nötig; ist das erfüllt, geht niemand mehr auf den Hof
            assert!(s.farmers() >= s.farmers_needed());
            assert!(s.find_job(rid));
            let job = s.residents[&rid].job.unwrap();
            assert_ne!(s.buildings[&job].key, FARM);
        }

        #[test]
        fn quit_job_without_job_is_harmless() {
            let mut s = sim(5);
            let rid = *s.residents.keys().next().unwrap();
            s.quit_job(rid);
            s.quit_job(rid);
            assert_eq!(s.residents[&rid].job, None);
        }
    }

    mod factory_jobs {
        use crate::sim::testutil::{learn, sim};

        #[test]
        fn steam_engine_adds_ten_percent() {
            let mut s = sim(21);
            let before = s.factory_jobs(0, "Metall");
            learn(&mut s, &["T1"]);
            assert_eq!(
                s.factory_jobs(0, "Metall"),
                (before as f64 * 1.1).round() as u32
            );
        }

        #[test]
        fn globalisation_only_helps_logistics() {
            let mut s = sim(21);
            learn(&mut s, &["S6"]);
            let base = crate::util::clamp(crate::util::round(2.08 * 1.24 * 6.0), 6.0, 26.0);
            assert_eq!(s.factory_jobs(0, "Metall"), base as u32);
            assert_eq!(s.factory_jobs(0, "Logistik"), (base * 1.2).round() as u32);
        }
    }

    mod refresh_factory_jobs {
        use crate::sim::model::BuildingKind;
        use crate::sim::testutil::{learn, sim};

        #[test]
        fn autonomous_production_cuts_jobs_and_lets_workers_go() {
            let mut s = sim(22);
            for _ in 0..200 {
                s.spawn_resident(0.0);
            }
            let id = s
                .buildings
                .values()
                .filter(|b| b.kind == BuildingKind::Industrie)
                .max_by_key(|b| b.arbeiter.len())
                .unwrap()
                .id;
            let before = s.buildings[&id].jobs;
            learn(&mut s, &["T11"]);
            let b = &s.buildings[&id];
            assert!(b.jobs < before);
            assert!(b.arbeiter.len() <= b.jobs as usize);
        }

        #[test]
        fn new_factories_get_research_jobs_too() {
            let mut s = sim(22);
            learn(&mut s, &["T1", "T5"]);
            let id = s.build_factory(1).unwrap();
            let b = &s.buildings[&id];
            assert_eq!(
                b.jobs,
                s.factory_jobs(b.variante, b.branche.as_deref().unwrap())
            );
        }
    }

    mod textile_branch {
        use crate::sim::testutil::{learn, sim};

        #[test]
        fn looms_bring_textile_factories_to_the_metal_district() {
            let mut s = sim(23);
            learn(&mut s, &["T1", "T2"]);
            let mut seen = false;
            for _ in 0..40 {
                if let Some(id) = s.build_factory(1) {
                    let b = &s.buildings[&id];
                    if b.branche.as_deref() == Some("Textil") {
                        assert_eq!(b.key, "fabrik_textil");
                        seen = true;
                    }
                }
            }
            assert!(seen);
        }

        #[test]
        fn without_looms_there_is_no_textile() {
            let mut s = sim(23);
            for _ in 0..40 {
                s.build_factory(1);
            }
            assert!(s
                .buildings
                .values()
                .all(|b| b.branche.as_deref() != Some("Textil")));
        }
    }
}
