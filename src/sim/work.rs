//! Arbeit: Fabriken, Arbeitssuche und Jobwechsel.

use super::catalog;
use super::model::*;
use super::names::{berufe, betriebsnamen, branchen_je_viertel};
use super::population::address;
use super::world::{World, DISTRICTS, IND_DISTRICTS};
use super::Simulation;
use crate::util::{clamp, round};

const IND_STREETS: [&str; 6] = [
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
    pub(crate) fn build_factory(&mut self, d: usize) -> Option<u32> {
        let plot_id = self.world.district_plots[d]
            .iter()
            .copied()
            .find(|p| self.world.plots[*p].is_free())?;
        let (letter, sx, sz) = *self.rng.pick(&IND_SIZES);
        let branche = *self.rng.pick(branchen_je_viertel(d));
        let jobs = clamp(round(sx * sz * 6.0), 6.0, 26.0) as u32;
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
            variante: (letter as u8 - b'a'),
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
        };
        self.add_building(b);
        Some(id)
    }

    /// Sucht Arbeit in der Nähe; baut eine Fabrik, wenn keine Stelle frei ist.
    pub(crate) fn find_job(&mut self, rid: u32) -> bool {
        let Some(r) = self.residents.get(&rid) else {
            return false;
        };
        if self.phase(r) == Phase::Rente {
            return false;
        }
        let Some(home) = r.home.and_then(|h| self.buildings.get(&h)) else {
            return false;
        };
        let hp = &self.world.plots[home.plot];
        let mut cands: Vec<(u32, f64)> = Vec::new();
        for b in self.buildings.values() {
            if b.kind != BuildingKind::Industrie {
                continue;
            }
            let free = b.jobs as i64 - b.arbeiter.len() as i64;
            if free <= 0 {
                continue;
            }
            let p = &self.world.plots[b.plot];
            let blocks = World::blocks_between(hp.x, hp.z, p.x, p.z);
            cands.push((b.id, free as f64 / (1.0 + blocks / 10.0)));
        }
        if cands.is_empty() {
            let mut order: Vec<(usize, f64)> = IND_DISTRICTS
                .iter()
                .map(|x| (*x, self.district_jobs(*x) as f64 + self.rng.next()))
                .collect();
            order.sort_by(|a, b| a.1.total_cmp(&b.1));
            let Some(d) = order.iter().map(|x| x.0).find(|x| {
                self.world.district_plots[*x]
                    .iter()
                    .any(|p| self.world.plots[*p].is_free())
            }) else {
                return false;
            };
            let Some(nb) = self.build_factory(d) else {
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
            {
                continue;
            }
            let (job, at_work) = (r.job, r.at_work);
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
    use crate::sim::testutil::sim;

    mod build_factory {
        use super::*;

        #[test]
        fn factory_has_branch_name_and_jobs() {
            let mut s = sim(4);
            let id = s.build_factory(3).expect("Fabrik");
            let b = &s.buildings[&id];
            assert_eq!(b.kind, BuildingKind::Industrie);
            assert!(["Chemie", "Energie"].contains(&b.branche.as_deref().unwrap()));
            assert!(b.name.as_ref().unwrap().ends_with("Chemiepark"));
            assert!((6..=26).contains(&b.jobs));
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
        fn quit_job_without_job_is_harmless() {
            let mut s = sim(5);
            let rid = *s.residents.keys().next().unwrap();
            s.quit_job(rid);
            s.quit_job(rid);
            assert_eq!(s.residents[&rid].job, None);
        }
    }
}
