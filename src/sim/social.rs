//! Beziehungen (Baustein B5): Nähe 0–100 zwischen zwei Einwohnern, Treffen am
//! Arbeitsplatz, in Schule und Universität, zu Hause, bei Besuchen und im Park,
//! Freundschaften und Partnerwahl.
//!
//! Quelle: Spezifikation „Einwohner mit sozialem Leben“ (Passung aus Interessen,
//! Alter, Geselligkeit und Familienwunsch; Bekannte höchstens 12, Freunde 8).
//! Gespeichert wird jede Beziehung einmal je Paar; im Speicher hat jeder Einwohner
//! eine kurze Liste (höchstens 20 Einträge, 8 Byte je Eintrag).

use super::model::*;
use super::Simulation;
use crate::config::DAY;
use std::collections::BTreeMap;

/// ab dieser Nähe gilt eine Beziehung als Freundschaft
pub const FREUND_AB: f32 = 40.0;
/// ab dieser Nähe als enge Freundschaft (langsamerer Abbau)
pub const ENG_AB: f32 = 70.0;
pub const BEKANNTE_MAX: usize = 12;
pub const FREUNDE_MAX: usize = 8;
/// Partnerwahl: Nähe, Passung und Altersabstand
pub const PARTNER_NAEHE: f32 = 55.0;
pub const PARTNER_PASSUNG: f64 = 45.0;
pub const PARTNER_ALTERSABSTAND: f64 = 15.0;
/// nach Trennung oder Tod erst nach so vielen Tagen eine neue Partnerschaft
pub const TRAUER_TAGE: f64 = 2.0;

/// Nähe zwischen Einwohnern (Feld `beziehungen` im Spielstand).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Social {
    nb: BTreeMap<u32, Vec<(u32, f32)>>,
}

impl Social {
    pub fn get(&self, a: u32, b: u32) -> f32 {
        self.nb
            .get(&a)
            .and_then(|l| l.iter().find(|x| x.0 == b))
            .map(|x| x.1)
            .unwrap_or(0.0)
    }

    /// Setzt die Nähe beider Seiten (0 oder weniger entfernt die Beziehung).
    pub fn set(&mut self, a: u32, b: u32, v: f32) {
        if a == b {
            return;
        }
        if v <= 0.0 {
            self.remove(a, b);
            return;
        }
        let v = v.min(100.0);
        for (x, y) in [(a, b), (b, a)] {
            let list = self.nb.entry(x).or_default();
            match list.iter_mut().find(|e| e.0 == y) {
                Some(e) => e.1 = v,
                None => list.push((y, v)),
            }
        }
    }

    pub fn remove(&mut self, a: u32, b: u32) {
        for (x, y) in [(a, b), (b, a)] {
            if let Some(list) = self.nb.get_mut(&x) {
                list.retain(|e| e.0 != y);
                if list.is_empty() {
                    self.nb.remove(&x);
                }
            }
        }
    }

    pub fn remove_person(&mut self, a: u32) {
        let Some(list) = self.nb.remove(&a) else {
            return;
        };
        for (b, _) in list {
            if let Some(l) = self.nb.get_mut(&b) {
                l.retain(|e| e.0 != a);
                if l.is_empty() {
                    self.nb.remove(&b);
                }
            }
        }
    }

    pub fn contacts(&self, a: u32) -> &[(u32, f32)] {
        self.nb.get(&a).map(|l| l.as_slice()).unwrap_or(&[])
    }

    pub fn friends(&self, a: u32) -> usize {
        self.contacts(a).iter().filter(|e| e.1 >= FREUND_AB).count()
    }

    pub fn acquaintances(&self, a: u32) -> usize {
        self.contacts(a).iter().filter(|e| e.1 < FREUND_AB).count()
    }

    /// Anzahl der Beziehungen (je Paar einmal)
    pub fn pairs(&self) -> usize {
        self.nb.values().map(|l| l.len()).sum::<usize>() / 2
    }

    /// Spielstand: je Paar einmal (a < b), Nähe auf eine Nachkommastelle.
    pub fn to_saved(&self) -> Vec<(u32, u32, f32)> {
        let mut out = Vec::with_capacity(self.pairs());
        for (a, list) in &self.nb {
            for (b, v) in list {
                if a < b {
                    out.push((*a, *b, (v * 10.0).round() / 10.0));
                }
            }
        }
        out
    }

    pub fn from_saved(list: &[(u32, u32, f32)]) -> Self {
        let mut s = Self::default();
        for (a, b, v) in list {
            s.set(*a, *b, *v);
        }
        s
    }

    /// Täglicher Abbau: −2 unter 40, −1 unter 70, sonst −0,5 (Partner immer −0,5).
    pub fn decay(&mut self, partner_of: impl Fn(u32) -> Option<u32>) {
        let mut out: BTreeMap<u32, Vec<(u32, f32)>> = BTreeMap::new();
        for (a, list) in std::mem::take(&mut self.nb) {
            let p = partner_of(a);
            let kept: Vec<(u32, f32)> = list
                .into_iter()
                .filter_map(|(b, v)| {
                    let d = if p == Some(b) || v >= ENG_AB {
                        0.5
                    } else if v >= FREUND_AB {
                        1.0
                    } else {
                        2.0
                    };
                    let n = v - d;
                    (n > 0.0).then_some((b, n))
                })
                .collect();
            if !kept.is_empty() {
                out.insert(a, kept);
            }
        }
        self.nb = out;
    }
}

/// Interessen gleich = 1, verwandt (Technik–Handwerk, Musik–Bildung) = 0,5.
pub fn interest_match(a: [u8; 2], b: [u8; 2]) -> f64 {
    let related = |x: u8, y: u8| matches!((x.min(y), x.max(y)), (0, 1) | (2, 3));
    let mut best: f64 = 0.0;
    for x in a.iter().filter(|x| **x != KEIN_INTERESSE) {
        for y in b.iter().filter(|y| **y != KEIN_INTERESSE) {
            if x == y {
                best = 1.0;
            } else if related(*x, *y) {
                best = best.max(0.5);
            }
        }
    }
    best
}

impl Simulation {
    /// Passung 0–100: 40 × Interessen + 25 × Altersnähe + 20 × gleiche Geselligkeit
    /// + 15 × gleicher Familienwunsch.
    pub fn passung(&self, a: &Resident, b: &Resident) -> f64 {
        let (ta, tb) = (self.traits(a), self.traits(b));
        let dage = (self.age_days(a) - self.age_days(b)).abs().min(20.0);
        let ds = (f64::from(ta.sozial) - f64::from(tb.sozial)).abs();
        let df = (f64::from(ta.familie) - f64::from(tb.familie)).abs();
        40.0 * interest_match(ta.interessen, tb.interessen)
            + 25.0 * (1.0 - dage / 20.0)
            + 20.0 * (1.0 - ds / 100.0)
            + 15.0 * (1.0 - df / 100.0)
    }

    /// Verwandt: Eltern, Kinder oder Geschwister (gemeinsamer Elternteil).
    pub fn related(a: &Resident, b: &Resident) -> bool {
        a.eltern.contains(&b.id)
            || b.eltern.contains(&a.id)
            || a.eltern.iter().any(|p| b.eltern.contains(p))
    }

    /// Wo jemand gerade andere treffen kann: Arbeitsplatz oder Schule, zu Hause
    /// (auch als Besuch), im Park oder beim Bummel.
    fn meeting_place(r: &Resident) -> Option<(u8, u32)> {
        if r.at_work {
            return r.place.as_ref().map(|p| (0, p.id));
        }
        match r.ort {
            Ort::Home if r.trip.is_none() => r.home.map(|h| (1, h)),
            Ort::Freizeit => r
                .place
                .as_ref()
                .filter(|p| p.kind == PlaceKind::Gebaeude)
                .map(|p| (1, p.id)),
            _ => {
                // Parks und Bummel: ein gemeinsamer Treffpunkt je Art in der Stadt
                let tr = r.trip.as_ref()?;
                if !matches!(tr.leg(), Some(Leg::Idle { .. })) {
                    return None;
                }
                match tr.to.kind {
                    PlaceKind::Park => Some((2, 0)),
                    PlaceKind::Bummel => Some((2, 1)),
                    _ => None,
                }
            }
        }
    }

    /// Jede Stunde des Tag-Nacht-Zyklus: In jeder Gruppe treffen sich max(1, n/4) Paare. Gut passende
    /// kommen sich näher (2–10 Punkte), schlecht passende (< 30) streiten sich.
    /// Die Hälfte der Treffen geht an schon Bekannte in derselben Gruppe; Singles
    /// suchen zu 40 % gezielt andere Singles, die zu ihnen passen könnten, meist
    /// die oder den, die sie schon am besten kennen.
    pub(crate) fn meetings(&mut self) {
        let mut groups: BTreeMap<(u8, u32), Vec<u32>> = BTreeMap::new();
        for r in self.residents.values() {
            if let Some(k) = Self::meeting_place(r) {
                groups.entry(k).or_default().push(r.id);
            }
        }
        for (_, ids) in groups {
            let n = ids.len();
            if n < 2 {
                continue;
            }
            for _ in 0..(n / 4).max(1) {
                let a = ids[self.rng.int(0, n as i64 - 1) as usize];
                let b = self.pick_counterpart(a, &ids);
                if let Some(b) = b.filter(|b| *b != a) {
                    self.meet(a, b);
                }
            }
        }
    }

    fn seeking(&self, r: &Resident) -> bool {
        r.partner.is_none() && (Phase::Ausbildung..=Phase::Beruf).contains(&self.phase(r))
    }

    /// Mit wem `a` in der Gruppe ins Gespräch kommt.
    pub(crate) fn pick_counterpart(&mut self, a: u32, ids: &[u32]) -> Option<u32> {
        let ra = self.residents.get(&a)?;
        if self.seeking(ra) && self.rng.chance(0.4) {
            let ta = self.traits(ra);
            let (w, age) = (ra.w, self.age_days(ra));
            let singles: Vec<u32> = ids
                .iter()
                .copied()
                .filter(|b| *b != a)
                .filter(|b| {
                    self.residents.get(b).is_some_and(|rb| {
                        let tb = self.traits(rb);
                        self.seeking(rb)
                            && tb.gleich == ta.gleich
                            && (rb.w == w) == ta.gleich
                            && (self.age_days(rb) - age).abs() <= PARTNER_ALTERSABSTAND
                    })
                })
                .collect();
            // meist die oder der, die man schon am besten kennt (Schwarm)
            let best = singles
                .iter()
                .map(|b| (*b, self.social.get(a, *b)))
                .filter(|x| x.1 > 0.0)
                .max_by(|x, y| x.1.total_cmp(&y.1));
            if let Some((b, _)) = best {
                if self.rng.chance(0.6) {
                    return Some(b);
                }
            }
            if !singles.is_empty() {
                return Some(*self.rng.pick(&singles));
            }
        }
        let known: Vec<u32> = self
            .social
            .contacts(a)
            .iter()
            .map(|e| e.0)
            .filter(|b| ids.contains(b))
            .collect();
        if !known.is_empty() && self.rng.chance(0.5) {
            return Some(*self.rng.pick(&known));
        }
        Some(ids[self.rng.int(0, ids.len() as i64 - 1) as usize])
    }

    /// Ein Treffen zweier Einwohner.
    pub(crate) fn meet(&mut self, a: u32, b: u32) {
        let (Some(ra), Some(rb)) = (self.residents.get(&a), self.residents.get(&b)) else {
            return;
        };
        let p = self.passung(ra, rb);
        let (sa, sb) = (self.traits(ra).sozial, self.traits(rb).sozial);
        let partners = ra.partner == Some(b);
        let old = self.social.get(a, b);
        let delta = if p < 30.0 {
            -(self.rng.range(0.0, 3.0) as f32)
        } else {
            let scale = (0.5 + p / 100.0) * (0.5 + (f64::from(sa) + f64::from(sb)) / 400.0);
            (self.rng.range(2.0, 10.0) * scale) as f32
        };
        if old == 0.0 && delta <= 0.0 {
            return;
        }
        let mut v = (old + delta).clamp(0.0, 100.0);
        // Höchstzahlen: neue Bekanntschaft verdrängt die schwächste, Freunde höchstens 8
        if old == 0.0 {
            for x in [a, b] {
                if self.social.acquaintances(x) >= BEKANNTE_MAX {
                    let weakest = self
                        .social
                        .contacts(x)
                        .iter()
                        .filter(|e| e.1 < FREUND_AB)
                        .min_by(|p, q| p.1.total_cmp(&q.1))
                        .copied();
                    match weakest {
                        Some((y, w)) if w <= v => self.social.remove(x, y),
                        _ => return,
                    }
                }
            }
        } else if old < FREUND_AB && v >= FREUND_AB && !partners {
            let full = [a, b]
                .iter()
                .any(|x| self.social.friends(*x) >= FREUNDE_MAX);
            if full {
                v = FREUND_AB - 0.1;
            }
        }
        self.social.set(a, b, v);
        if delta > 0.0 && v >= PARTNER_NAEHE {
            self.try_couple(a, b, p);
        }
    }

    /// Partnerwahl nach einem guten Treffen.
    fn try_couple(&mut self, a: u32, b: u32, passung: f64) {
        let now = self.sim_ms;
        let (Some(ra), Some(rb)) = (self.residents.get(&a), self.residents.get(&b)) else {
            return;
        };
        let free = |r: &Resident| {
            r.partner.is_none()
                && self.phase(r) >= Phase::Ausbildung
                && (r.trauer == 0.0 || now - r.trauer > TRAUER_TAGE * DAY)
        };
        let (ta, tb) = (self.traits(ra), self.traits(rb));
        let orientation = ta.gleich == tb.gleich && (ra.w == rb.w) == ta.gleich;
        let ok = free(ra)
            && free(rb)
            && orientation
            && passung >= PARTNER_PASSUNG
            && (self.age_days(ra) - self.age_days(rb)).abs() <= PARTNER_ALTERSABSTAND
            && !Self::related(ra, rb);
        if !ok {
            return;
        }
        for (x, y) in [(a, b), (b, a)] {
            self.set_resident(x, |r| {
                r.partner = Some(y);
                r.stand = Familienstand::Beziehung;
                r.paar_seit = now;
            });
            if self.visible.contains_key(&x) {
                self.show_emote(x, "verliebt", 7000.0);
            }
        }
    }

    /// Täglich: Beziehungen kühlen ab, wenn man sich nicht trifft.
    pub(crate) fn social_day(&mut self) {
        let partners: BTreeMap<u32, u32> = self
            .residents
            .values()
            .filter_map(|r| r.partner.map(|p| (r.id, p)))
            .collect();
        self.social.decay(|a| partners.get(&a).copied());
    }

    /// Start: Partner und Familie sind sich nah, dazu 2–4 Bekannte oder Freunde im Viertel.
    pub(crate) fn seed_friendships(&mut self) {
        let homes: Vec<Vec<u32>> = self
            .buildings
            .values()
            .filter(|b| b.kind == BuildingKind::Wohnen && b.bewohner.len() > 1)
            .map(|b| b.bewohner.clone())
            .collect();
        for ids in homes {
            for (i, a) in ids.iter().enumerate() {
                for b in &ids[i + 1..] {
                    let (Some(ra), Some(rb)) = (self.residents.get(a), self.residents.get(b))
                    else {
                        continue;
                    };
                    let v = if ra.partner == Some(*b) {
                        self.rng.range(85.0, 95.0)
                    } else if Self::related(ra, rb) {
                        self.rng.range(70.0, 90.0)
                    } else {
                        self.rng.range(15.0, 35.0)
                    };
                    self.social.set(*a, *b, v as f32);
                }
            }
        }
        let mut by_district: BTreeMap<usize, Vec<u32>> = BTreeMap::new();
        for r in self.residents.values() {
            if let Some(b) = r.home.and_then(|h| self.buildings.get(&h)) {
                by_district.entry(b.d).or_default().push(r.id);
            }
        }
        for ids in by_district.values() {
            if ids.len() < 2 {
                continue;
            }
            for a in ids {
                if self.phase_of(*a).is_none_or(|p| p < Phase::Schule) {
                    continue;
                }
                for _ in 0..self.rng.int(2, 4) {
                    let b = *self.rng.pick(ids);
                    if b == *a || self.social.get(*a, b) > 0.0 {
                        continue;
                    }
                    if self.social.contacts(*a).len() >= FREUNDE_MAX
                        || self.social.contacts(b).len() >= FREUNDE_MAX
                    {
                        continue;
                    }
                    let v = self.rng.range(25.0, 65.0) as f32;
                    self.social.set(*a, b, v);
                }
            }
        }
    }

    /// Einsam: weniger als 2 Freunde und kein Partner (Kinder ausgenommen).
    pub fn lonely(&self, r: &Resident) -> bool {
        r.partner.is_none() && self.phase(r) >= Phase::Schule && self.social.friends(r.id) < 2
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::testutil::sim;

    mod set {
        use super::*;

        #[test]
        fn closeness_is_symmetric_and_capped_at_100() {
            let mut s = Social::default();
            s.set(1, 2, 150.0);
            assert_eq!(s.get(1, 2), 100.0);
            assert_eq!(s.get(2, 1), 100.0);
            assert_eq!(s.pairs(), 1);
        }

        #[test]
        fn zero_removes_the_relationship() {
            let mut s = Social::default();
            s.set(1, 2, 30.0);
            s.set(1, 2, 0.0);
            assert_eq!(s.get(2, 1), 0.0);
            assert!(s.contacts(1).is_empty());
        }
    }

    mod remove_person {
        use super::*;

        #[test]
        fn person_disappears_from_all_lists() {
            let mut s = Social::default();
            s.set(1, 2, 30.0);
            s.set(1, 3, 50.0);
            s.set(2, 3, 50.0);
            s.remove_person(1);
            assert_eq!(s.pairs(), 1);
            assert_eq!(s.get(3, 1), 0.0);
        }

        #[test]
        fn unknown_person_changes_nothing() {
            let mut s = Social::default();
            s.set(1, 2, 30.0);
            s.remove_person(9);
            assert_eq!(s.pairs(), 1);
        }
    }

    mod decay {
        use super::*;

        #[test]
        fn acquaintances_fade_faster_than_close_friends() {
            let mut s = Social::default();
            s.set(1, 2, 10.0);
            s.set(1, 3, 50.0);
            s.set(1, 4, 80.0);
            s.decay(|_| None);
            assert_eq!((s.get(1, 2), s.get(1, 3), s.get(1, 4)), (8.0, 49.0, 79.5));
        }

        #[test]
        fn faded_relationships_are_removed_but_partners_last() {
            let mut s = Social::default();
            s.set(1, 2, 1.5);
            s.set(3, 4, 20.0);
            s.decay(|a| match a {
                3 => Some(4),
                4 => Some(3),
                _ => None,
            });
            assert_eq!(s.get(1, 2), 0.0);
            assert_eq!(s.get(3, 4), 19.5);
        }
    }

    mod to_saved {
        use super::*;

        #[test]
        fn each_pair_is_saved_once_and_restored() {
            let mut s = Social::default();
            s.set(5, 2, 33.33);
            s.set(2, 7, 70.0);
            let saved = s.to_saved();
            assert_eq!(saved, vec![(2, 5, 33.3), (2, 7, 70.0)]);
            let back = Social::from_saved(&saved);
            assert_eq!(back.get(5, 2), 33.3);
            assert_eq!(back.pairs(), 2);
        }

        #[test]
        fn empty_store_saves_nothing() {
            assert!(Social::default().to_saved().is_empty());
        }
    }

    mod interest_match {
        use super::*;

        #[test]
        fn same_interest_counts_fully_and_related_half() {
            assert_eq!(interest_match([0, KEIN_INTERESSE], [4, 0]), 1.0);
            assert_eq!(
                interest_match([0, KEIN_INTERESSE], [1, KEIN_INTERESSE]),
                0.5
            );
            assert_eq!(interest_match([3, 4], [2, KEIN_INTERESSE]), 0.5);
        }

        #[test]
        fn unrelated_interests_do_not_count() {
            assert_eq!(interest_match([0, KEIN_INTERESSE], [2, 4]), 0.0);
            assert_eq!(
                interest_match([KEIN_INTERESSE, KEIN_INTERESSE], [0, 1]),
                0.0
            );
        }
    }

    mod meet {
        use super::*;

        fn twins(s: &mut Simulation, same_sex: bool) -> (u32, u32) {
            let a = s.spawn_resident(0.0).unwrap();
            let b = s.spawn_resident(0.0).unwrap();
            let mut eig = s.traits(&s.residents[&a]);
            eig.gleich = same_sex;
            eig.interessen = [0, KEIN_INTERESSE];
            let geb = s.residents[&a].geb;
            s.set_resident(a, |r| {
                r.eig = Some(eig);
                r.w = true;
            });
            s.set_resident(b, |r| {
                r.eig = Some(eig);
                r.w = same_sex;
                r.geb = geb;
            });
            (a, b)
        }

        #[test]
        fn well_matched_singles_become_a_couple() {
            let mut s = sim(31);
            let (a, b) = twins(&mut s, false);
            for _ in 0..40 {
                s.meet(a, b);
            }
            assert!(s.social.get(a, b) >= PARTNER_NAEHE);
            assert_eq!(s.residents[&a].partner, Some(b));
            assert_eq!(s.residents[&b].stand, Familienstand::Beziehung);
        }

        #[test]
        fn orientation_and_family_ties_prevent_a_couple() {
            let mut s = sim(32);
            let (a, b) = twins(&mut s, false);
            // gleiches Geschlecht, aber beide suchen das andere Geschlecht
            s.set_resident(b, |r| r.w = true);
            for _ in 0..40 {
                s.meet(a, b);
            }
            assert_eq!(s.residents[&a].partner, None);
            let (c, d) = twins(&mut s, true);
            s.set_resident(c, |r| r.eltern = vec![900, 901]);
            s.set_resident(d, |r| r.eltern = vec![900, 901]);
            for _ in 0..40 {
                s.meet(c, d);
            }
            assert_eq!(s.residents[&c].partner, None);
            assert!(s.social.get(c, d) >= FREUND_AB);
        }
    }

    mod meetings {
        use super::*;

        #[test]
        fn people_at_the_same_workplace_get_to_know_each_other() {
            let mut s = sim(33);
            let ids: Vec<u32> = s.residents.keys().copied().collect();
            let job = s.residents[&ids[0]].job.unwrap();
            let place = s.building_place(job);
            for id in &ids {
                s.set_resident(*id, |r| {
                    r.at_work = true;
                    r.place = place.clone();
                });
            }
            for _ in 0..10 {
                s.meetings();
            }
            assert!(s.social.pairs() > 0);
        }

        #[test]
        fn people_on_the_way_meet_nobody() {
            let mut s = sim(33);
            let before = s.social.to_saved();
            for id in s.residents.keys().copied().collect::<Vec<_>>() {
                s.set_resident(id, |r| {
                    r.ort = Ort::Unterwegs;
                    r.at_work = false;
                });
            }
            s.meetings();
            assert_eq!(s.social.to_saved(), before);
        }
    }
}
