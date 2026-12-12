//! Browser-Ansicht: Startdaten für neue Verbindungen und Detailinfos für Klicks.

use super::catalog;
use super::model::*;
use super::names::EMOTES;
use super::supply;
use super::transit::LineKind;
use super::world::DISTRICTS;
use super::Simulation;
use crate::config::DAY;
use crate::util::{r2, round};
use serde_json::{json, Map, Value};

fn letters(a: u8, b: u8) -> impl Iterator<Item = char> {
    (a..=b).map(char::from)
}

pub fn char_models() -> Vec<String> {
    letters(b'a', b'f')
        .map(|c| format!("characters/character-female-{c}"))
        .chain(letters(b'a', b'f').map(|c| format!("characters/character-male-{c}")))
        .collect()
}

pub const CAR_MODELS: [&str; 7] = [
    "cars/sedan",
    "cars/suv",
    "cars/hatchback-sports",
    "cars/van",
    "cars/suv-luxury",
    "cars/sedan-sports",
    "cars/taxi",
];

impl Simulation {
    pub fn client_building(&self, bid: u32) -> Option<ClientBuilding> {
        let b = self.buildings.get(&bid)?;
        let p = &self.world.plots[b.plot];
        Some(ClientBuilding {
            id: b.id,
            k: match b.kind {
                BuildingKind::Wohnen => "w",
                BuildingKind::Industrie => "i",
                BuildingKind::Versorgung => "v",
                BuildingKind::Oeffentlich => "o",
            },
            key: b.key.clone(),
            p: b.plot,
            l: b.level,
            m: if self.cfg.kenney_modelle {
                catalog::legacy_model(&b.key, b.variante).unwrap_or_default()
            } else {
                String::new()
            },
            r: r2(p.rot),
            px: b.extra.clone(),
        })
    }

    /// Startdaten für eine neue Verbindung (`event: init`).
    pub fn client_init(&self) -> Value {
        let buildings: Vec<ClientBuilding> = self
            .buildings
            .keys()
            .filter_map(|id| self.client_building(*id))
            .collect();
        let agents: Vec<Event> = if self.figuren_sichtbar() {
            self.visible.values().cloned().map(Event::Agent).collect()
        } else {
            Vec::new()
        };
        let emotes: Map<String, Value> = EMOTES
            .iter()
            .map(|(k, sym, _)| (k.to_string(), json!(sym)))
            .collect();
        let news: Vec<&News> = self.news.iter().rev().take(5).rev().collect();
        json!({
            "name": self.cfg.stadt_name,
            "gegruendet": self.founded,
            "cfg": {
                "zeitraffer": self.rate(),
                "tempo": self.tempo_view(),
                "cycleMs": self.cycle_ms,
                "jahrMs": self.cfg.jahr_ms,
                "dayMs": DAY,
                "clientLimit": self.cfg.client_limit_prozent,
                "clientMaxFps": self.cfg.client_max_fps,
                "historieTage": self.cfg.historie_tage,
            },
            "clock": { "sim": self.sim_ms, "real": self.clock.now().timestamp_millis() },
            "world": self.world.client(),
            "districts": DISTRICTS,
            "buildings": buildings,
            "stations": self.transit.client_stations(),
            "lines": self.transit.client_lines(),
            "agents": agents,
            "models": { "char": char_models(), "car": CAR_MODELS },
            "katalog": catalog::client_catalog(),
            "emotes": emotes,
            "stats": self.compute_stats(),
            "history": self.history,
            "news": news,
        })
    }

    /// Detailinfos für Klicks im Browser; `None` = nicht gefunden.
    pub fn info(&self, typ: &str, id: &str) -> Option<Value> {
        match typ {
            "gebaeude" => self.building_info(id.trim().parse().ok()?),
            "person" => self.person_info(id.trim().parse().ok()?),
            "fahrzeug" => {
                let (line_id, k) = id.split_once(':')?;
                let (line_id, k): (u32, usize) =
                    (line_id.trim().parse().ok()?, k.trim().parse().ok()?);
                let line = self.transit.line(line_id)?;
                let pass: Vec<&Resident> = self
                    .transit
                    .passengers
                    .get(&(line_id, k))
                    .map(|v| v.iter().filter_map(|rid| self.residents.get(rid)).collect())
                    .unwrap_or_default();
                Some(json!({
                    "typ": "fahrzeug",
                    "titel": if line.kind == LineKind::Ring { "Ringbahn" } else { "Straßenbahn" },
                    "linie": line.name,
                    "fahrzeug": k + 1,
                    "fahrzeuge": line.vehicles,
                    "fahrgaeste": pass.len(),
                    "kapazitaet": line.capacity,
                    "haltestellen": line.stations.iter().map(|sid| self.transit.stations[*sid].name.clone()).collect::<Vec<_>>(),
                    "personen": pass.iter().take(12).map(|r| self.person_short(r)).collect::<Vec<_>>(),
                }))
            }
            "station" => {
                let sid: usize = id.trim().parse().ok()?;
                let st = self.transit.stations.get(sid)?;
                let wartend = self
                    .visible
                    .values()
                    .filter(|m| {
                        m.k == "i" && m.p.len() >= 2 && (m.p[0] - st.px).hypot(m.p[1] - st.pz) < 0.8
                    })
                    .count();
                let linien: Vec<String> = st
                    .lines
                    .iter()
                    .filter_map(|lid| self.transit.line(*lid).map(|l| l.name.clone()))
                    .collect();
                Some(json!({
                    "typ": "station",
                    "titel": st.name,
                    "art": if st.kind == LineKind::Ring { "Bahnhof (Ringbahn)" } else { "Straßenbahn-Haltestelle" },
                    "linien": linien,
                    "wartend": wartend,
                }))
            }
            _ => None,
        }
    }

    fn emo_now(&self, r: &Resident) -> Option<String> {
        r.emo
            .as_ref()
            .filter(|e| e.until > self.sim_ms)
            .map(|e| e.k.clone())
    }

    pub fn person_short(&self, r: &Resident) -> Value {
        json!({
            "id": r.id,
            "name": format!("{} {}", r.vn, r.nn),
            "alter": self.age_days(r).floor() as i64,
            "beruf": self.beruf_text(r),
            "glueck": round(r.glueck) as i64,
            "ort": r.ort,
            "gedanke": self.emo_now(r),
        })
    }

    pub fn beruf_text(&self, r: &Resident) -> String {
        match self.phase(r) {
            Phase::Rente => if r.w { "Rentnerin" } else { "Rentner" }.into(),
            Phase::Kind => "Kind".into(),
            Phase::Schule => if r.w { "Schülerin" } else { "Schüler" }.into(),
            Phase::Studium => if r.w { "Studentin" } else { "Student" }.into(),
            _ if r.job.is_none() => if r.w {
                "Arbeitssuchende"
            } else {
                "Arbeitssuchender"
            }
            .into(),
            Phase::Ausbildung => format!(
                "{} ({})",
                if r.w {
                    "Auszubildende"
                } else {
                    "Auszubildender"
                },
                r.beruf.clone().unwrap_or_default()
            ),
            Phase::Beruf => r.beruf.clone().unwrap_or_default(),
        }
    }

    fn building_info(&self, bid: u32) -> Option<Value> {
        let b = self.buildings.get(&bid)?;
        let p = &self.world.plots[b.plot];
        let mut v = json!({
            "typ": "gebaeude",
            "id": b.id,
            "viertel": DISTRICTS[b.d].name,
            "adresse": b.adresse,
            "luft": round(self.aqi_at(Some(p.front))) as i64,
            "zustand": self.economy.zustand.get(&b.id).copied().unwrap_or(100),
        });
        let avg = |list: &[&Resident]| -> Value {
            if list.is_empty() {
                Value::Null
            } else {
                json!(round(list.iter().map(|r| r.glueck).sum::<f64>() / list.len() as f64) as i64)
            }
        };
        let extra = if b.kind == BuildingKind::Wohnen {
            let res: Vec<&Resident> = b
                .bewohner
                .iter()
                .filter_map(|id| self.residents.get(id))
                .collect();
            let working = res
                .iter()
                .filter(|r| r.job.is_some() && self.phase(r).works())
                .count();
            json!({
                "titel": LEVEL_NAME[b.level as usize],
                "art": "Wohngebäude",
                "stufe": b.level,
                "einwohner": res.len(),
                "kapazitaet": self.capacity(b.level),
                "arbeiter": working,
                "zuhause": res.iter().filter(|r| r.ort == Ort::Home).count(),
                "glueck": avg(&res),
                "personen": res.iter().take(20).map(|r| self.person_short(r)).collect::<Vec<_>>(),
            })
        } else {
            let workers: Vec<&Resident> = b
                .arbeiter
                .iter()
                .filter_map(|id| self.residents.get(id))
                .collect();
            let branche = b.branche.clone().unwrap_or_default();
            let typ = catalog::get(&b.key);
            let art = match b.kind {
                BuildingKind::Versorgung => "Versorgung".to_string(),
                BuildingKind::Oeffentlich => typ.map_or("Öffentlich", |t| t.art.name()).to_string(),
                _ if b.key == supply::POWER_PLANT => "Kraftwerk".to_string(),
                _ => format!("Industrie ({branche})"),
            };
            let emission = if b.kind == BuildingKind::Industrie {
                json!(round((2.0 + 1.2 * f64::from(b.anwesend)) * self.emission_factor(b)) as i64)
            } else {
                Value::Null
            };
            let homeoffice = if b.key == super::research::ZENTRUM {
                json!(b
                    .arbeiter
                    .len()
                    .saturating_sub(super::research::VOR_ORT_MAX))
            } else {
                Value::Null
            };
            json!({
                "titel": b.name,
                "art": art,
                "homeoffice": homeoffice,
                "branche": branche,
                "schluessel": b.key,
                "funktion": typ.map(|t| t.funktion),
                "arbeiter": workers.len(),
                "jobs": b.jobs,
                "anwesend": b.anwesend,
                "emission": emission,
                "glueck": avg(&workers),
                "personen": workers.iter().take(20).map(|r| self.person_short(r)).collect::<Vec<_>>(),
            })
        };
        if let (Some(obj), Value::Object(more)) = (v.as_object_mut(), extra) {
            obj.extend(more);
        }
        Some(v)
    }

    fn person_info(&self, rid: u32) -> Option<Value> {
        let r = self.residents.get(&rid)?;
        let home = r.home.and_then(|h| self.buildings.get(&h));
        let job = r.job.and_then(|j| self.buildings.get(&j));
        let partner = r.partner.and_then(|p| self.residents.get(&p));
        let phase = self.phase(r);
        let mut taetigkeit = match r.ort {
            Ort::Home => "Zuhause",
            Ort::Work => "Bei der Arbeit",
            Ort::Freizeit => "Zu Besuch",
            Ort::Unterwegs => "Unterwegs",
        }
        .to_string();
        if let Some(trip) = &r.trip {
            let leg = trip.leg();
            let ziel = match trip.purpose {
                Purpose::Work => "zur Arbeit",
                Purpose::Home => "nach Hause",
                Purpose::Leisure => "in der Freizeit",
            };
            let (wie, idle) = match leg {
                Some(Leg::Walk { .. }) => ("zu Fuß", false),
                Some(Leg::Car { .. }) => ("mit dem Auto", false),
                Some(Leg::Wait { .. }) => ("wartet auf die Bahn", false),
                Some(Leg::Ride { .. }) => ("in der Bahn", false),
                Some(Leg::Idle { .. }) => (
                    if trip.to.kind == PlaceKind::Park {
                        "im Park"
                    } else {
                        "bummelt"
                    },
                    true,
                ),
                None => ("", false),
            };
            taetigkeit = format!("{wie} {}", if idle { "" } else { ziel })
                .trim()
                .to_string();
        }
        let verkehrsmittel = match (job.is_some() && phase.works(), r.modus) {
            (true, Some(TravelMode::Fuss)) => "zu Fuß",
            (true, Some(TravelMode::Auto)) => "Auto",
            (true, Some(TravelMode::Bahn)) => "Bahn",
            _ => "–",
        };
        let w = self
            .politics
            .member(r.id)
            .map_or_else(|| self.werte(r), |m| m.werte);
        let ueberzeugungen = json!({
            "richtung": w.richtung().name(),
            "werte": super::politics::WERTE_NAMEN.iter().zip(w.arr()).map(|(n, v)| json!({"name": n, "wert": (v * 100.0).round()})).collect::<Vec<_>>(),
            "sturheit": w.sturheit,
        });
        let rat = self.politics.member(r.id).map(|m| json!({
            "rolle": if m.buergermeister { if r.w { "Bürgermeisterin" } else { "Bürgermeister" } } else { "Ratsmitglied" },
            "beliebtheit": m.beliebtheit.round(),
            "gedanke": m.gedanke,
        }));
        Some(json!({
            "typ": "person",
            "id": r.id,
            "titel": format!("{} {}", r.vn, r.nn),
            "weiblich": r.w,
            "alter": (self.age_days(r) * 10.0).floor() / 10.0,
            "lebensphase": phase.name(),
            "lebensdauer": (self.lifespan_days(r)).round() as i64,
            "familienstand": r.stand.name(),
            "kinder": r.kinder.iter().filter_map(|k| self.residents.get(k)).map(|k| format!("{} ({} Tage)", k.vn, self.age_days(k).floor() as i64)).collect::<Vec<_>>(),
            "freunde": self.social.friends(r.id),
            "bekannte": self.social.acquaintances(r.id),
            "schule": r.schule.and_then(|s| self.buildings.get(&s)).filter(|_| matches!(phase, Phase::Schule | Phase::Studium)).map(|s| format!("{} ({})", s.name.clone().unwrap_or_else(|| super::catalog::get(&s.key).map(|t| t.name.to_string()).unwrap_or_default()), DISTRICTS[s.d].name)),
            "eigenschaften": r.eig.map(|t| json!({
                "geselligkeit": t.sozial, "begabung": t.begabung, "fitness": t.fitness,
                "ehrgeiz": t.ehrgeiz, "familienwunsch": t.familie,
                "gesetzestreue": t.gesetzestreue.min(100), "gier": t.gier.min(100),
                "interessen": t.interessen.iter().filter(|i| **i != KEIN_INTERESSE).map(|i| INTERESSEN[*i as usize % INTERESSEN.len()]).collect::<Vec<_>>(),
            })),
            "beruf": self.beruf_text(r),
            "arbeitgeber": job.map(|j| format!("{} ({})", j.name.clone().unwrap_or_default(), DISTRICTS[j.d].name)),
            "wohnort": home.map(|h| format!("{}, {} ({})", LEVEL_NAME[h.level as usize], h.adresse, DISTRICTS[h.d].name)),
            "glueck": round(r.glueck) as i64,
            "einkommen": round(f64::from(r.einkommen)) as i64,
            "haushaltseinkommen": round(f64::from(r.haushalt)) as i64,
            "gedanke": self.emo_now(r),
            "taetigkeit": taetigkeit,
            "verkehrsmittel": verkehrsmittel,
            "pendelzeit": if r.pendel != 0.0 { json!(round(r.pendel) as i64) } else { Value::Null },
            "partner": partner.map(|p| format!("{} {}", p.vn, p.nn)),
            "schicht": if r.schicht == Schicht::Nacht { "Nachtschicht" } else { "Tagschicht" },
            "krank": self.is_sick(r),
            "akte": self.crime.akte(r.id).map(|a| {
                let now = self.sim_ms;
                let tag = |t: f64| self.cal.day_index(t) + 1;
                json!({
                    "haftBis": (a.haft_bis > now).then(|| tag(a.haft_bis)),
                    "dienstBis": (a.dienst_bis > now).then(|| tag(a.dienst_bis)),
                    "vorstrafeBis": (a.vorstrafe_bis > now).then(|| tag(a.vorstrafe_bis)),
                    "opfer": a.opfer_bis > now,
                    "strafen": a.strafen,
                })
            }),
            "superheld": self.crime.held == Some(r.id),
            "ueberzeugungen": ueberzeugungen,
            "rat": rat,
        }))
    }
}

#[cfg(test)]
mod tests {
    use crate::sim::catalog;
    use crate::sim::testutil::{cfg, quiet_sim, sim};

    mod client_init {
        use super::*;

        #[test]
        fn init_contains_everything_the_browser_reads() {
            let s = sim(15);
            let v = s.client_init();
            for key in [
                "name",
                "gegruendet",
                "cfg",
                "clock",
                "world",
                "districts",
                "buildings",
                "stations",
                "lines",
                "agents",
                "models",
                "katalog",
                "emotes",
                "stats",
                "history",
                "news",
            ] {
                assert!(v.get(key).is_some(), "{key}");
            }
            assert_eq!(v["cfg"]["dayMs"], 86_400_000.0);
            assert_eq!(v["lines"].as_array().unwrap().len(), 2);
            assert_eq!(v["models"]["char"].as_array().unwrap().len(), 12);
            assert_eq!(v["emotes"]["verliebt"], "hearts");
        }

        #[test]
        fn building_list_matches_buildings() {
            let s = sim(15);
            let v = s.client_init();
            assert_eq!(v["buildings"].as_array().unwrap().len(), s.buildings.len());
            assert!(v["buildings"][0]["k"] == "i" || v["buildings"][0]["k"] == "w");
        }

        #[test]
        fn box_size_follows_catalog() {
            let v = sim(15).client_init();
            let list = v["katalog"].as_array().unwrap();
            assert_eq!(list.len(), catalog::CATALOG.len());
            for t in list {
                let typ = catalog::get(t["key"].as_str().unwrap()).unwrap();
                let q: Vec<f64> = t["q"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|x| x.as_f64().unwrap())
                    .collect();
                assert_eq!(q, typ.quader.to_vec(), "{}", typ.key);
            }
        }
    }

    mod client_building {
        use super::*;

        #[test]
        fn sends_key_and_kenney_model_by_default() {
            let s = sim(15);
            for id in s.buildings.keys() {
                let b = s.client_building(*id).unwrap();
                assert_eq!(b.key, s.buildings[id].key);
                assert!(catalog::get(&b.key).is_some());
                if catalog::legacy_pool(&b.key).is_empty() {
                    assert!(b.m.is_empty(), "{} hat kein Modell", b.key);
                } else {
                    assert!(!b.m.is_empty(), "{} hat ein Modell", b.key);
                }
            }
        }

        #[test]
        fn box_mode_sends_no_models() {
            let mut c = cfg(15);
            c.kenney_modelle = false;
            let mut s = quiet_sim(c);
            s.init(None);
            assert!(s
                .buildings
                .keys()
                .all(|id| s.client_building(*id).unwrap().m.is_empty()));
        }
    }

    mod info {
        use super::*;

        #[test]
        fn info_for_person_building_station_and_train() {
            let s = sim(16);
            let rid = *s.residents.keys().next().unwrap();
            let p = s.info("person", &rid.to_string()).unwrap();
            assert_eq!(p["typ"], "person");
            let bid = s.residents[&rid].home.unwrap();
            let b = s.info("gebaeude", &bid.to_string()).unwrap();
            assert_eq!(b["art"], "Wohngebäude");
            assert!(b["personen"]
                .as_array()
                .unwrap()
                .iter()
                .any(|x| x["id"] == rid));
            assert_eq!(s.info("station", "0").unwrap()["art"], "Bahnhof (Ringbahn)");
            assert_eq!(s.info("fahrzeug", "1:0").unwrap()["titel"], "Ringbahn");
        }

        #[test]
        fn supply_building_shows_function_and_workers() {
            let s = sim(16);
            let farm = s.buildings.values().find(|b| b.key == "bauernhof").unwrap();
            let v = s.info("gebaeude", &farm.id.to_string()).unwrap();
            assert_eq!(v["art"], "Versorgung");
            assert_eq!(v["schluessel"], "bauernhof");
            assert_eq!(v["jobs"], 20);
            assert!(v["emission"].is_null());
            assert!(v["arbeiter"].as_u64().unwrap() >= 1);
        }

        #[test]
        fn unknown_or_invalid_ids_give_none() {
            let s = sim(16);
            assert!(s.info("person", "abc").is_none());
            assert!(s.info("gebaeude", "99999").is_none());
            assert!(s.info("fahrzeug", "9:0").is_none());
            assert!(s.info("fahrzeug", "kaputt").is_none());
            assert!(s.info("unbekannt", "1").is_none());
        }
    }
}
