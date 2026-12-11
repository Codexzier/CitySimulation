//! Gedanken (Emotes) über Figuren und Gebäuden, Verlieben im Park.

use super::model::*;
use super::weather::WeatherType;
use super::Simulation;
use crate::config::DAY;
use crate::util::round;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ctx {
    Walk,
    Car,
    Wait,
    Park,
    Home,
    Work,
}

impl Simulation {
    pub(crate) fn show_emote(&mut self, rid: u32, k: &'static str, d: f64) {
        let until = self.sim_ms + d * self.cfg.zeitraffer;
        self.set_resident(rid, |r| {
            r.emo = Some(Emo {
                k: k.to_string(),
                until,
            })
        });
        self.emit(Event::Emote {
            id: rid,
            k,
            d: round(d),
        });
    }

    pub(crate) fn building_emote(&mut self, bid: u32, k: &'static str, d: f64) {
        self.emit(Event::BuildingEmote {
            id: bid,
            k,
            d: round(d),
        });
    }

    /// Zwei Alleinstehende treffen sich im Park und verlieben sich vielleicht.
    pub(crate) fn park_encounter(&mut self, rid: u32) {
        let Some(r) = self.residents.get(&rid) else {
            return;
        };
        if r.partner.is_some() || self.phase(r) == Phase::Rente {
            return;
        }
        let Some(to) = r.trip.as_ref().map(|t| (t.to.x, t.to.z)) else {
            return;
        };
        let mut partner = None;
        for id in self.visible.keys() {
            if *id == rid {
                continue;
            }
            let Some(o) = self.residents.get(id) else {
                continue;
            };
            if o.partner.is_some() {
                continue;
            }
            let Some(tr) = o.trip.as_ref() else { continue };
            if tr.to.kind != PlaceKind::Park {
                continue;
            }
            let Some(Leg::Idle { x, z, .. }) = tr.leg() else {
                continue;
            };
            if (x - to.0).hypot(z - to.1) > 6.0 {
                continue;
            }
            partner = Some(*id);
            break;
        }
        if let Some(oid) = partner {
            if self.rng.chance(0.15) {
                self.set_resident(rid, |r| r.partner = Some(oid));
                self.set_resident(oid, |o| o.partner = Some(rid));
                self.show_emote(rid, "verliebt", 7000.0);
                self.show_emote(oid, "verliebt", 7000.0);
            }
        }
    }

    pub(crate) fn pick_emote(&mut self, rid: u32, ctx: Ctx) -> Option<&'static str> {
        let r = self.residents.get(&rid)?;
        let now = self.sim_ms;
        let w = &self.weather.aktuell;
        let g = r.glueck;
        let phase = self.phase(r);
        let mut items: Vec<(&'static str, f64)> = Vec::with_capacity(16);
        if r.partner.is_some() {
            items.push(("verliebt", if g > 55.0 { 3.0 } else { 1.0 }));
        }
        if r.trauer != 0.0 && now - r.trauer < 2.0 * DAY {
            items.push(("liebeskummer", 5.0));
        }
        if r.job.is_none() && phase != Phase::Rente {
            items.extend([("enttaeuscht", 3.0), ("fragend", 2.0)]);
        }
        if g < 45.0 {
            items.extend([("enttaeuscht", 2.0), ("abweisend", 2.0)]);
        }
        if g < 32.0 {
            items.push(("boese", 3.0));
        }
        if g > 60.0 {
            items.push(("freuen", 3.0));
        }
        if g > 68.0 && matches!(ctx, Ctx::Walk | Ctx::Park) {
            items.push(("singen", 3.0));
        }
        if g > 72.0 && r.job.is_some() {
            items.push(("sorglos", 2.0));
        }
        if ctx == Ctx::Car && r.trip.as_ref().map(|t| t.stau).unwrap_or(false) {
            items.push(("boese", 7.0));
        }
        if ctx == Ctx::Wait {
            items.push(("fragend", 1.0));
        }
        if w.temp > 25.0 {
            items.push(("schwitzend", 4.0));
        }
        if ctx == Ctx::Walk {
            if let Some(Leg::Walk { len, .. }) = r.trip.as_ref().and_then(|t| t.leg()) {
                if *len > 25.0 {
                    items.push(("schwitzend", 2.0));
                }
            }
        }
        if ctx == Ctx::Work {
            items.extend([("schwitzend", 1.0), ("freuen", 1.0)]);
        }
        if r.umzug != 0.0 && now - r.umzug < 2.0 * DAY {
            items.extend([("entsetzt", 5.0), ("boese", 2.0)]);
        }
        let aqi = r
            .home
            .and_then(|h| self.buildings.get(&h))
            .map(|b| self.aqi_at(Some(self.world.plots[b.plot].front)))
            .unwrap_or(80.0);
        if aqi < 45.0 {
            items.extend([("benommen", 3.0), ("entsetzt", 1.0)]);
        }
        let h = self.hod();
        if r.schicht == Schicht::Nacht && h > 5.0 && h < 9.0 {
            items.extend([("benommen", 2.0), ("schlafend", 2.0)]);
        }
        if ctx == Ctx::Home && !(5.5..21.5).contains(&h) {
            items.push(("schlafend", 8.0));
        }
        if now - r.geb < 0.3 * DAY {
            items.push(("fragend", 3.0));
        }
        if phase == Phase::Rente {
            items.extend([("benommen", 0.5), ("sorglos", 1.0)]);
        }
        if matches!(w.typ, WeatherType::Regen | WeatherType::Gewitter) && ctx == Ctx::Walk {
            items.push(("abweisend", 2.0));
        }
        items.push(("freuen", 0.5));
        self.rng.weighted(&items)
    }

    pub(crate) fn random_emotes(&mut self, dt_sim: f64) {
        // Raten in Echtzeit, damit auch im Zeitraffer nicht zu viele Blasen gleichzeitig erscheinen
        let sec = dt_sim / 1000.0 / self.cfg.zeitraffer;
        // Social Media: Gedankenblasen doppelt so oft
        let rate = 0.035 * (1.0 + self.effect(super::tech::Ziel::Emotes));
        self.emote_acc += self.visible.len() as f64 * sec * rate;
        let mut n = self.emote_acc.floor().min(10.0) as usize;
        self.emote_acc -= self.emote_acc.floor();
        if n > 0 && !self.visible.is_empty() {
            let ids: Vec<u32> = self.visible.keys().copied().collect();
            while n > 0 {
                n -= 1;
                let id = *self.rng.pick(&ids);
                let Some(r) = self.residents.get(&id) else {
                    continue;
                };
                if r.emo
                    .as_ref()
                    .map(|e| e.until > self.sim_ms)
                    .unwrap_or(false)
                {
                    continue;
                }
                let Some(msg) = self.visible.get(&id) else {
                    continue;
                };
                let ctx = match msg.k {
                    "c" => Ctx::Car,
                    "w" => Ctx::Walk,
                    _ if r
                        .trip
                        .as_ref()
                        .map(|t| t.to.kind == PlaceKind::Park)
                        .unwrap_or(false) =>
                    {
                        Ctx::Park
                    }
                    _ => Ctx::Wait,
                };
                if let Some(k) = self.pick_emote(id, ctx) {
                    let d = self.rng.range(3500.0, 6000.0);
                    self.show_emote(id, k, d);
                }
            }
        }
        // Gedanken über Gebäuden (Schlafende, Arbeitende)
        self.building_emote_acc += sec * 0.3 * (1.0 + self.buildings.len() as f64 / 60.0).min(3.0);
        let mut m = self.building_emote_acc.floor().min(8.0) as usize;
        self.building_emote_acc -= self.building_emote_acc.floor();
        if m == 0 || self.buildings.is_empty() {
            return;
        }
        let all: Vec<u32> = self.buildings.keys().copied().collect();
        let h = self.hod();
        let night = !(5.5..21.5).contains(&h);
        while m > 0 {
            m -= 1;
            let bid = *self.rng.pick(&all);
            let Some(b) = self.buildings.get(&bid) else {
                continue;
            };
            if b.kind == BuildingKind::Wohnen {
                let at_home: Vec<u32> = b
                    .bewohner
                    .iter()
                    .filter(|id| {
                        self.residents
                            .get(id)
                            .map(|r| r.ort == Ort::Home)
                            .unwrap_or(false)
                    })
                    .copied()
                    .collect();
                if at_home.is_empty() {
                    continue;
                }
                let k = if night {
                    Some("schlafend")
                } else {
                    let who = *self.rng.pick(&at_home);
                    self.pick_emote(who, Ctx::Home)
                };
                if let Some(k) = k {
                    let d = self.rng.range(4000.0, 7000.0);
                    self.building_emote(bid, k, d);
                }
            } else if b.anwesend > 0 {
                let present: Vec<u32> = b
                    .arbeiter
                    .iter()
                    .filter(|id| self.residents.get(id).map(|r| r.at_work).unwrap_or(false))
                    .copied()
                    .collect();
                if present.is_empty() {
                    continue;
                }
                let who = *self.rng.pick(&present);
                if let Some(k) = self.pick_emote(who, Ctx::Work) {
                    let d = self.rng.range(4000.0, 7000.0);
                    self.building_emote(bid, k, d);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::testutil::sim;

    mod pick_emote {
        use super::*;

        #[test]
        fn unemployed_unhappy_resident_thinks_negative() {
            let mut s = sim(8);
            let rid = *s.residents.keys().next().unwrap();
            s.quit_job(rid);
            s.set_resident(rid, |r| r.glueck = 10.0);
            for _ in 0..50 {
                let k = s.pick_emote(rid, Ctx::Wait).unwrap();
                assert!(
                    [
                        "enttaeuscht",
                        "fragend",
                        "abweisend",
                        "boese",
                        "freuen",
                        "benommen",
                        "schlafend",
                        "liebeskummer",
                        "schwitzend"
                    ]
                    .contains(&k),
                    "{k}"
                );
            }
        }

        #[test]
        fn unknown_resident_has_no_emote() {
            let mut s = sim(8);
            assert_eq!(s.pick_emote(999_999, Ctx::Home), None);
        }
    }

    mod show_emote {
        use super::*;

        #[test]
        fn emote_sets_thought_and_emits_event() {
            let mut s = sim(8);
            let rid = *s.residents.keys().next().unwrap();
            s.outbox.clear();
            s.show_emote(rid, "singen", 4000.0);
            assert_eq!(s.residents[&rid].emo.as_ref().unwrap().k, "singen");
            assert!(matches!(s.outbox[0], Event::Emote { k: "singen", .. }));
        }

        #[test]
        fn building_emote_only_emits() {
            let mut s = sim(8);
            s.outbox.clear();
            s.building_emote(1, "schlafend", 5000.0);
            assert_eq!(s.outbox.len(), 1);
        }
    }
}
