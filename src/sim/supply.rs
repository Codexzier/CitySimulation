//! Versorgung (Baustein B3): Nahrung, Wasser und Abwasser, Strom und Müll.
//!
//! Jede Simulationsstunde werden je Gut Angebot und Bedarf verbucht; um Mitternacht
//! wird die Tagesbilanz abgeschlossen. Mangel (Anteil des ungedeckten Bedarfs) senkt
//! die Zufriedenheit. Die Stadt baut fehlende Versorgungsgebäude selbst und ohne
//! Kosten, bis es eine Währung gibt (Technologiebaum, Annahme A2).
//!
//! Werte aus der Spezifikation „Versorgung“ und dem Technologiebaum (Annahme A3):
//! ein Bauer ernährt 5 Einwohner, 1/5 der Einwohner sind Bauern, das Lager fasst
//! 3 Tagesbedarfe, ein Kraftwerk versorgt 1000 Einwohner samt Arbeitsplätzen,
//! ab 90 % Auslastung wird ein weiteres gebaut, Müll wird je Viertel alle 3 Tage abgeholt.

use super::calendar::Season;
use super::catalog;
use super::model::*;
use super::population::{address, RES_STREETS};
use super::tech::Ziel;
use super::work::IND_STREETS;
use super::world::{BLOCK, DISTRICTS, IND_DISTRICTS, RES_DISTRICTS};
use super::Simulation;
use crate::config::{DAY, HOUR};
use crate::util::{r1, round};
use serde::{Deserialize, Serialize};

pub const FARM: &str = "bauernhof";
pub const STORE: &str = "lager";
pub const WATERWORKS: &str = "stadtwerke";
pub const POWER_PLANT: &str = "fabrik_energie";
pub const SEWAGE_PLANT: &str = "klaerwerk";
/// Die Lebensmittelfabrik zählt als Lager (Spezifikation Versorgung, Rückfrage 3).
pub const FOOD_FACTORY: &str = "fabrik_lebensmittel";

/// Ein Lager fasst so viele Tagesbedarfe der Stadt
pub const LAGER_TAGE: f64 = 3.0;
/// Einwohner (samt Arbeitsplätzen), die ein Kraftwerk versorgt
pub const KRAFTWERK_EINWOHNER: f64 = 1000.0;
/// Auslastung, ab der ein weiteres Kraftwerk gebaut wird
pub const KRAFTWERK_NEUBAU_AB: f64 = 0.9;
/// Verschmutzung senkt das Wasserangebot um bis zu diesen Anteil
pub const WASSER_VERLUST_MAX: f64 = 0.5;
/// Müll wird je Viertel alle so viele Tage abgeholt
pub const MUELL_TAGE: i64 = 3;
/// Stunde des Simulationstags, zu der die Müllabfuhr fährt
pub const MUELL_STUNDE: i64 = 8;
/// Geruch je Bewohner und Stunde, wenn der Müll liegen bleibt (Annahme)
const MUELL_SCHMUTZ: f64 = 0.1;
/// Notfallplan Hungersnot: so viel mehr Bauern als nötig
pub const NOTFALL_BAUERN: f64 = 1.25;
/// Notfallplan endet, wenn das Lager so weit gefüllt ist
pub const NOTFALL_ENDE: f64 = 0.8;
/// Höchstens so viele Arbeiter wechseln je Stunde auf einen Bauernhof
const BAUERN_JE_STUNDE: usize = 20;

/// Erntefaktor je Jahreszeit. Herbst 1,5 ist eine Annahme: die Spezifikation nennt
/// den Herbst „Erntezeit“, aber keine Zahl.
pub fn harvest_factor(season: Season, drought: bool) -> f64 {
    match season {
        Season::Fruehling => 1.0,
        Season::Sommer if drought => 0.5,
        Season::Sommer => 1.2,
        Season::Herbst => 1.5,
        Season::Winter => 0.3,
    }
}

/// Strom für Kühlen im Sommer und Heizen im Winter: +20 %.
pub fn power_factor(season: Season) -> f64 {
    match season {
        Season::Sommer | Season::Winter => 1.2,
        _ => 1.0,
    }
}

/// Angebot und Bedarf eines Guts über einen Tag.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Flow {
    /// Erzeugung bzw. Leistung (Wasser, Strom), beim Abwasser das angefallene,
    /// beim Müll der angefallene Müll
    pub erzeugt: f64,
    /// Bedarf; beim Abwasser das geklärte, beim Müll der abgeholte
    pub verbraucht: f64,
    /// ungedeckter Bedarf
    pub fehlend: f64,
    /// Überschuss, der nicht mehr ins Lager passte (verdorben)
    pub verfallen: f64,
}

impl Flow {
    /// Tagesbilanz: Erzeugung − Verbrauch.
    pub fn bilanz(&self) -> f64 {
        self.erzeugt - self.verbraucht
    }

    fn add(&mut self, erzeugt: f64, verbraucht: f64, fehlend: f64, verfallen: f64) {
        self.erzeugt += erzeugt;
        self.verbraucht += verbraucht;
        self.fehlend += fehlend;
        self.verfallen += verfallen;
    }
}

/// Nahrungslager.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
pub struct Store {
    pub bestand: f64,
    pub kapazitaet: f64,
}

impl Store {
    /// Lagert ein; gibt zurück, was nicht mehr hineinpasst.
    pub fn einlagern(&mut self, menge: f64) -> f64 {
        let frei = (self.kapazitaet - self.bestand).max(0.0);
        let rein = menge.max(0.0).min(frei);
        self.bestand += rein;
        menge.max(0.0) - rein
    }

    /// Entnimmt; gibt zurück, was fehlt.
    pub fn entnehmen(&mut self, menge: f64) -> f64 {
        let raus = menge.max(0.0).min(self.bestand);
        self.bestand -= raus;
        menge.max(0.0) - raus
    }

    /// Neue Größe; was nicht mehr passt, verdirbt (Rückgabe).
    pub fn resize(&mut self, kapazitaet: f64) -> f64 {
        self.kapazitaet = kapazitaet.max(0.0);
        let zuviel = (self.bestand - self.kapazitaet).max(0.0);
        self.bestand -= zuviel;
        zuviel
    }
}

/// Bilanzen aller Güter eines Tages.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct SupplyDay {
    pub nahrung: Flow,
    pub wasser: Flow,
    pub abwasser: Flow,
    pub strom: Flow,
    pub muell: Flow,
}

/// Ungedeckter Anteil des Bedarfs in der letzten Stunde (0 = gedeckt, 1 = nichts da).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
pub struct Mangel {
    pub nahrung: f64,
    pub wasser: f64,
    pub strom: f64,
}

/// Zustand der Versorgung (im Spielstand als `versorgung`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Supply {
    /// Erste Stunde verbucht (Lager beim Start gefüllt, Gebäude gebaut)
    pub gestartet: bool,
    pub lager: Store,
    /// Liegender Müll je Viertel
    pub muell: Vec<f64>,
    /// Tag der letzten Abholung je Viertel
    pub abgeholt: Vec<i64>,
    pub heute: SupplyDay,
    pub gestern: Option<SupplyDay>,
    pub mangel: Mangel,
    /// Auslastung der Kraftwerke bzw. Stadtwerke in der letzten Stunde (1 = voll)
    pub strom_last: f64,
    pub wasser_last: f64,
    /// Notfallplan nach einer Vorwarnung Hungersnot: mehr Bauern, bis das Lager
    /// wieder zu 80 % gefüllt ist (B7)
    pub notfall: bool,
}

/// Versorgungslage für Infoleiste und Export.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SupplyStats {
    pub nahrung: FoodStats,
    pub wasser: UtilStats,
    pub strom: UtilStats,
    pub muell: WasteStats,
    /// Tagesbilanzen von gestern (fehlt am ersten Tag)
    pub gestern: Option<SupplyDay>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FoodStats {
    pub vorrat: f64,
    pub kapazitaet: f64,
    /// Lager samt Lebensmittelfabriken (je 3 Tagesbedarfe)
    pub lager: usize,
    /// Vorrat in Tagesbedarfen
    pub tage: f64,
    pub bauern: usize,
    pub bauern_soll: usize,
    pub erntefaktor: f64,
    /// ungedeckter Bedarf in % (letzte Stunde)
    pub mangel: f64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UtilStats {
    /// Bedarf in % der Leistung
    pub auslastung: f64,
    pub mangel: f64,
    /// Kraftwerke bzw. Stadtwerke
    pub anlagen: usize,
    /// Klärwerk vorhanden (nur Wasser)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub klaerwerk: Option<bool>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WasteStats {
    pub liegt: f64,
    /// Viertel, in denen die Abholung ausgefallen ist
    pub ueberfaellig: Vec<&'static str>,
}

fn rounded(f: &Flow) -> Flow {
    Flow {
        erzeugt: r1(f.erzeugt),
        verbraucht: r1(f.verbraucht),
        fehlend: r1(f.fehlend),
        verfallen: r1(f.verfallen),
    }
}

fn rounded_day(d: &SupplyDay) -> SupplyDay {
    SupplyDay {
        nahrung: rounded(&d.nahrung),
        wasser: rounded(&d.wasser),
        abwasser: rounded(&d.abwasser),
        strom: rounded(&d.strom),
        muell: rounded(&d.muell),
    }
}

impl Simulation {
    pub fn count_key(&self, key: &str) -> usize {
        self.buildings.values().filter(|b| b.key == key).count()
    }

    /// Bauern = Beschäftigte auf allen Bauernhöfen.
    pub fn farmers(&self) -> usize {
        self.buildings
            .values()
            .filter(|b| b.key == FARM)
            .map(|b| b.arbeiter.len())
            .sum()
    }

    /// Einwohner, die ein Bauer ernährt: 5 zum Start (1/5 der Einwohner sind
    /// Bauern), mit jeder Landwirtschaftsstufe mehr (Technologiebaum L1–L8).
    pub fn feeds_per_farmer(&self) -> f64 {
        let stufe = (1..=8u8)
            .rev()
            .find(|n| self.research.has(&format!("L{n}")))
            .unwrap_or(0);
        super::tech::einwohner_je_bauer(stufe, self.cfg.max_einwohner)
    }

    pub fn farmers_needed(&self) -> usize {
        let notfall = if self.supply.notfall {
            NOTFALL_BAUERN
        } else {
            1.0
        };
        (self.residents.len() as f64 * notfall / self.feeds_per_farmer()).ceil() as usize
    }

    /// Lager und Lebensmittelfabriken
    pub fn food_stores(&self) -> usize {
        self.buildings
            .values()
            .filter(|b| b.key == STORE || b.key == FOOD_FACTORY)
            .count()
    }

    /// Lagergröße: je Lager 3 Tagesbedarfe der Stadt.
    pub(crate) fn food_capacity(&self) -> f64 {
        LAGER_TAGE
            * self.residents.len() as f64
            * self.food_stores() as f64
            * (1.0 + self.effect(Ziel::LagerFaktor))
    }

    /// Lager, die für den Winter gebraucht werden: der Fehlbedarf einer Jahreszeit
    /// mit Winterernte (20 Tage × 0,7 = 14 Tagesbedarfe) passt in 5 Lager.
    pub fn food_stores_for_winter(&self) -> usize {
        let days = self.cfg.jahr_ms / 4.0 / DAY;
        let deficit = days * (1.0 - harvest_factor(Season::Winter, false));
        ((deficit / LAGER_TAGE).ceil() as usize).max(1)
    }

    /// Erntefaktor jetzt; Wolkenimpfen halbiert den Ausfall durch Dürre.
    pub(crate) fn harvest_now(&self, season: Season) -> f64 {
        let normal = harvest_factor(season, false);
        if !self.weather.aktuell.trockenzeit {
            return normal;
        }
        let dry = harvest_factor(season, true);
        let schutz = (-self.effect(Ziel::Duerre)).clamp(0.0, 1.0);
        dry + (normal - dry) * schutz
    }

    fn power_plants(&self) -> usize {
        self.count_key(POWER_PLANT)
    }

    /// Strombedarf in Einwohnern (samt Arbeitsplätzen) bei der aktuellen Jahreszeit.
    pub(crate) fn power_demand(&self) -> f64 {
        self.residents.len() as f64
            * power_factor(self.cal.season(self.sim_ms))
            * (1.0 + self.effect(Ziel::Stromverbrauch)).max(0.1)
    }

    /// Leistung eines Kraftwerks in Einwohnern (Stromnetz-Ausbau +25 %).
    pub(crate) fn plant_capacity(&self) -> f64 {
        KRAFTWERK_EINWOHNER * (1.0 + self.effect(Ziel::KraftwerkLeistung))
    }

    /// Start der Versorgung (neue Stadt oder älterer Spielstand ohne Versorgung):
    /// Gebäude bauen, Bauern anwerben, Lager füllen.
    pub(crate) fn start_supply(&mut self) {
        self.plan_supply();
        self.recruit_farmers();
        let cap = self
            .food_capacity()
            .min(LAGER_TAGE * self.residents.len() as f64);
        self.supply.lager = Store {
            bestand: cap,
            kapazitaet: cap,
        };
        self.supply.gestartet = true;
    }

    /// Jede Simulationsstunde: bauen, Bauern anwerben, Güter verbuchen.
    pub(crate) fn supply_hour(&mut self, t: f64) {
        let lager = self.supply.lager;
        if self.supply.notfall
            && lager.kapazitaet > 0.0
            && lager.bestand >= NOTFALL_ENDE * lager.kapazitaet
        {
            self.supply.notfall = false;
            self.push_news(
                Kat::Versorgung,
                "Das Lager ist wieder gefüllt, der Notfallplan endet".into(),
            );
        }
        if self.supply.gestartet {
            self.plan_supply();
            self.recruit_farmers();
        } else {
            self.start_supply();
        }
        self.account_hour(t);
    }

    /// Verbucht Angebot und Bedarf aller Güter für die Stunde, die bei `t` endet.
    pub(crate) fn account_hour(&mut self, t: f64) {
        let day = self.cal.day_index(t - 1.0);
        if self.supply.muell.len() != DISTRICTS.len() {
            self.supply.muell = vec![0.0; DISTRICTS.len()];
        }
        if self.supply.abgeholt.len() != DISTRICTS.len() {
            // feste Abholtage: Viertel d am Tag d mod 3, 3 + d mod 3, …
            self.supply.abgeholt = (0..DISTRICTS.len())
                .map(|d| day - (day - d as i64).rem_euclid(MUELL_TAGE))
                .collect();
        }
        let pop = self.residents.len() as f64;
        let season = self.cal.season(t);

        // Nahrung
        let bedarf = pop / 24.0;
        let erzeugt =
            self.farmers() as f64 * self.feeds_per_farmer() * self.harvest_now(season) / 24.0;
        let cap = self.food_capacity();
        let mut verfallen = self.supply.lager.resize(cap);
        let fehlend = if erzeugt >= bedarf {
            verfallen += self.supply.lager.einlagern(erzeugt - bedarf);
            0.0
        } else {
            self.supply.lager.entnehmen(bedarf - erzeugt)
        };
        self.supply
            .heute
            .nahrung
            .add(erzeugt, bedarf, fehlend, verfallen);
        self.supply.mangel.nahrung = share(fehlend, bedarf);

        // Wasser und Abwasser
        let werke = self.count_key(WATERWORKS);
        let klaerwerk = self.count_key(SEWAGE_PLANT) > 0;
        let schmutz = (100.0 - self.air_quality().index).clamp(0.0, 100.0) / 100.0;
        let verlust = if klaerwerk {
            0.0
        } else {
            WASSER_VERLUST_MAX * schmutz
        };
        let leistung = if werke > 0 {
            self.cfg.max_einwohner * (1.0 - verlust) * self.water_disaster_factor() / 24.0
        } else {
            0.0
        };
        let bedarf = pop / 24.0;
        let geliefert = bedarf.min(leistung);
        self.supply
            .heute
            .wasser
            .add(leistung, bedarf, bedarf - geliefert, 0.0);
        self.supply.mangel.wasser = share(bedarf - geliefert, bedarf);
        self.supply.wasser_last = share(bedarf, leistung);
        let geklaert = if klaerwerk { geliefert } else { 0.0 };
        self.supply
            .heute
            .abwasser
            .add(geliefert, geklaert, 0.0, 0.0);

        // Strom
        let leistung = self.power_plants() as f64 * self.plant_capacity() / 24.0;
        let bedarf = self.power_demand() / 24.0;
        let fehlend = (bedarf - leistung).max(0.0);
        self.supply.heute.strom.add(leistung, bedarf, fehlend, 0.0);
        self.supply.mangel.strom = share(fehlend, bedarf);
        self.supply.strom_last = share(bedarf, leistung);

        // Müll
        let abfuhr = werke > 0 && self.waste_collection_runs();
        self.waste_hour(t, day, abfuhr);
    }

    fn waste_hour(&mut self, t: f64, day: i64, abfuhr: bool) {
        let mut per_district = vec![0usize; DISTRICTS.len()];
        for r in self.residents.values() {
            if let Some(b) = r.home.and_then(|h| self.buildings.get(&h)) {
                per_district[b.d] += 1;
            }
        }
        let mut angefallen = 0.0;
        // Mülltrennung −20 %, Kreislaufwirtschaft −30 %
        let menge = (1.0 + self.effect(Ziel::Muell)).max(0.1);
        for (d, n) in per_district.iter().enumerate() {
            let m = *n as f64 * menge / 24.0;
            self.supply.muell[d] += m;
            angefallen += m;
        }
        let mut abgeholt = 0.0;
        let hour = (((t - 1.0) % DAY) / HOUR).floor() as i64;
        if hour == MUELL_STUNDE && abfuhr {
            for d in 0..DISTRICTS.len() {
                // fällig am festen Tag; fiel die Abfuhr aus, wird am nächsten Tag nachgeholt
                if day - self.supply.abgeholt[d] >= MUELL_TAGE {
                    abgeholt += self.supply.muell[d];
                    self.supply.muell[d] = 0.0;
                    self.supply.abgeholt[d] = day - (day - d as i64).rem_euclid(MUELL_TAGE);
                }
            }
        }
        self.supply.heute.muell.add(angefallen, abgeholt, 0.0, 0.0);
        // Liegen gebliebener Müll verschmutzt das Viertel
        let mut dirt: Vec<(usize, f64)> = Vec::new();
        for d in self.overdue_districts(day, hour) {
            for b in self.buildings.values() {
                if b.d == d && b.kind == BuildingKind::Wohnen && !b.bewohner.is_empty() {
                    let front = self.world.plots[b.plot].front;
                    dirt.push((front, MUELL_SCHMUTZ * b.bewohner.len() as f64));
                }
            }
        }
        for (k, amount) in dirt {
            let c = self.cell_of(k);
            self.pollution[c] += amount as f32;
        }
    }

    /// Viertel, deren Müll über den Abholtag hinaus liegt.
    pub fn overdue_districts(&self, day: i64, hour: i64) -> Vec<usize> {
        (0..self.supply.abgeholt.len())
            .filter(|d| {
                let since = day - self.supply.abgeholt[*d];
                self.supply.muell[*d] > 0.0
                    && (since > MUELL_TAGE || (since == MUELL_TAGE && hour > MUELL_STUNDE))
            })
            .collect()
    }

    /// Baut fehlende Versorgungsgebäude (ohne Kosten, bis es eine Währung gibt).
    pub(crate) fn plan_supply(&mut self) {
        if self.count_key(WATERWORKS) == 0 {
            self.build_supply(WATERWORKS, 3);
        }
        // Ein Lager immer; ab Sommer so viele, dass der Vorrat durch den Winter reicht
        let season = self.cal.season(self.sim_ms);
        let target = if matches!(season, Season::Sommer | Season::Herbst) {
            self.food_stores_for_winter()
        } else {
            1
        };
        if self.food_stores() < target {
            self.build_supply(STORE, 5);
        }
        let plants = self.power_plants();
        if plants == 0
            || self.power_demand() >= KRAFTWERK_NEUBAU_AB * plants as f64 * self.plant_capacity()
        {
            let d = std::iter::once(3)
                .chain(IND_DISTRICTS)
                .find(|d| self.free_plot_in(*d).is_some());
            if let Some(d) = d {
                if self.build_factory_of(d, Some("Energie")).is_some() {
                    self.push_news(Kat::Versorgung, "Ein neues Kraftwerk geht ans Netz".into());
                }
            }
        }
        let jobs = catalog::get(FARM).map_or(20, |t| t.jobs) as usize;
        for _ in 0..100 {
            let farm_jobs = self.count_key(FARM) * jobs;
            if farm_jobs >= self.farmers_needed() || self.build_supply(FARM, 0).is_none() {
                break;
            }
        }
    }

    fn free_plot_in(&self, d: usize) -> Option<usize> {
        self.world.district_plots[d]
            .iter()
            .copied()
            .find(|p| self.world.plots[*p].is_free())
    }

    /// Baut ein Versorgungsgebäude. Bauernhöfe liegen am Stadtrand (freies
    /// Grundstück am Rand der Bebauung), alles andere bevorzugt im Industrieviertel
    /// `prefer`.
    pub(crate) fn build_supply(&mut self, key: &str, prefer: usize) -> Option<u32> {
        let typ = catalog::get(key)?;
        let plot_id = if key == FARM {
            // Rand der bebauten Fläche: höchstens einen Block weiter draußen als das
            // äußerste Gebäude, damit die Wege kurz bleiben
            let edge = self
                .world
                .plots
                .iter()
                .filter(|p| p.building_id.is_some())
                .map(|p| p.dist)
                .fold(0.0, f64::max)
                + BLOCK as f64;
            let free = || self.world.plots.iter().filter(|p| p.is_free());
            free()
                .filter(|p| p.dist <= edge)
                .max_by(|a, b| a.dist.total_cmp(&b.dist).then(b.id.cmp(&a.id)))
                .or_else(|| free().min_by(|a, b| a.dist.total_cmp(&b.dist)))
                .map(|p| p.id)?
        } else {
            std::iter::once(prefer)
                .chain(IND_DISTRICTS)
                .chain(RES_DISTRICTS)
                .find_map(|d| self.free_plot_in(d))?
        };
        let plot = &self.world.plots[plot_id];
        let d = plot.district;
        let streets: &[&str] = if IND_DISTRICTS.contains(&d) {
            &IND_STREETS
        } else {
            &RES_STREETS
        };
        let branche = match key {
            FARM => "Landwirtschaft",
            STORE => "Lager",
            _ => "Wasser",
        };
        let id = self.next_bid;
        self.next_bid += 1;
        let b = Building {
            id,
            kind: BuildingKind::Versorgung,
            plot: plot_id,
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
            branche: Some(branche.to_string()),
            name: Some(format!("{} {}", typ.name, DISTRICTS[d].name)),
            extra: Vec::new(),
        };
        self.add_building(b);
        Some(id)
    }

    /// Fehlen Bauern, wechseln Arbeitslose und dann Fabrikarbeiter (nicht gerade
    /// in der Schicht) auf die Höfe: Hofstellen werden vor Fabrikstellen besetzt.
    pub(crate) fn recruit_farmers(&mut self) {
        let (have, need) = (self.farmers(), self.farmers_needed());
        let farm_jobs = catalog::get(FARM).map_or(20, |t| t.jobs) as usize;
        if have > need + farm_jobs {
            // bessere Landwirtschaft: überzählige Bauern suchen andere Arbeit
            self.release_farmers((have - need).min(BAUERN_JE_STUNDE));
            return;
        }
        let missing = need.saturating_sub(have).min(BAUERN_JE_STUNDE);
        if missing == 0 {
            return;
        }
        let mut jobless = Vec::new();
        let mut factory = Vec::new();
        for r in self.residents.values() {
            if r.home.is_none() || !self.phase(r).works() || r.at_work {
                continue;
            }
            match r.job.and_then(|j| self.buildings.get(&j)) {
                None if self.wants_job(r) => jobless.push(r.id),
                None => {}
                Some(b) if b.kind == BuildingKind::Industrie && b.key != POWER_PLANT => {
                    factory.push(r.id)
                }
                _ => {}
            }
        }
        for rid in jobless.into_iter().chain(factory).take(missing) {
            let farm = self
                .buildings
                .values()
                .filter(|b| b.key == FARM && b.arbeiter.len() < b.jobs as usize)
                .map(|b| b.id)
                .next();
            let Some(farm) = farm else { break };
            self.take_job(rid, farm);
        }
    }

    fn release_farmers(&mut self, n: usize) {
        let ids: Vec<u32> = self
            .buildings
            .values()
            .filter(|b| b.key == FARM)
            .flat_map(|b| b.arbeiter.iter().copied())
            .filter(|rid| self.residents.get(rid).is_some_and(|r| !r.at_work))
            .take(n)
            .collect();
        for rid in ids {
            self.quit_job(rid);
            self.find_job(rid);
        }
    }

    /// Tagesabschluss: heutige Bilanz wird zu „gestern“.
    pub(crate) fn close_supply_day(&mut self) -> SupplyDay {
        let day = std::mem::take(&mut self.supply.heute);
        self.supply.gestern = Some(day.clone());
        day
    }

    pub fn supply_stats(&self) -> SupplyStats {
        let s = &self.supply;
        let pop = self.residents.len() as f64;
        let day = self.cal.day_index((self.sim_ms - 1.0).max(0.0));
        let hour = ((self.sim_ms.max(1.0) - 1.0) % DAY / HOUR).floor() as i64;
        SupplyStats {
            nahrung: FoodStats {
                vorrat: r1(s.lager.bestand),
                kapazitaet: r1(s.lager.kapazitaet),
                lager: self.food_stores(),
                tage: if pop > 0.0 {
                    r1(s.lager.bestand / pop)
                } else {
                    0.0
                },
                bauern: self.farmers(),
                bauern_soll: self.farmers_needed(),
                erntefaktor: self.harvest_now(self.cal.season(self.sim_ms)),
                mangel: round(s.mangel.nahrung * 100.0),
            },
            wasser: UtilStats {
                auslastung: round(s.wasser_last * 100.0),
                mangel: round(s.mangel.wasser * 100.0),
                anlagen: self.count_key(WATERWORKS),
                klaerwerk: Some(self.count_key(SEWAGE_PLANT) > 0),
            },
            strom: UtilStats {
                auslastung: round(s.strom_last * 100.0),
                mangel: round(s.mangel.strom * 100.0),
                anlagen: self.power_plants(),
                klaerwerk: None,
            },
            muell: WasteStats {
                liegt: round(s.muell.iter().sum()),
                ueberfaellig: self
                    .overdue_districts(day, hour)
                    .into_iter()
                    .map(|d| DISTRICTS[d].name)
                    .collect(),
            },
            gestern: s.gestern.as_ref().map(rounded_day),
        }
    }
}

/// Anteil `a / b`, 0 bei `b = 0` (ohne Bedarf kein Mangel); höchstens 9,99.
fn share(a: f64, b: f64) -> f64 {
    if b <= 0.0 {
        if a > 0.0 {
            9.99
        } else {
            0.0
        }
    } else {
        (a / b).clamp(0.0, 9.99)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::testutil::sim;

    fn hours(s: &mut crate::sim::Simulation, n: usize) {
        for _ in 0..n * 2 {
            s.step(HOUR / 2.0);
            s.outbox.clear();
        }
    }

    mod flow {
        use super::*;

        #[test]
        fn balance_is_production_minus_consumption() {
            let mut f = Flow::default();
            f.add(12.0, 8.0, 0.0, 0.0);
            assert_eq!(f.bilanz(), 4.0);
            f.add(1.0, 10.0, 3.0, 0.0);
            assert_eq!(f.bilanz(), -5.0);
            assert_eq!(f.fehlend, 3.0);
        }

        #[test]
        fn daily_food_balance_matches_hours() {
            let mut s = sim(31);
            hours(&mut s, 24);
            let d = s.supply.gestern.clone().expect("Tag abgeschlossen");
            let n = &d.nahrung;
            assert!(n.verbraucht > 0.0);
            assert!((n.bilanz() - (n.erzeugt - n.verbraucht)).abs() < 1e-9);
            assert_eq!(s.history.tage[0].nahrung_bilanz, r1(n.bilanz()));
        }
    }

    mod store {
        use super::*;

        #[test]
        fn full_store_takes_nothing_more() {
            let mut st = Store {
                bestand: 30.0,
                kapazitaet: 30.0,
            };
            assert_eq!(st.einlagern(5.0), 5.0);
            assert_eq!(st.bestand, 30.0);
        }

        #[test]
        fn store_fills_up_to_capacity_and_reports_shortfall() {
            let mut st = Store {
                bestand: 0.0,
                kapazitaet: 10.0,
            };
            assert_eq!(st.einlagern(4.0), 0.0);
            assert_eq!(st.einlagern(8.0), 2.0);
            assert_eq!(st.bestand, 10.0);
            assert_eq!(st.entnehmen(12.0), 2.0);
            assert_eq!(st.bestand, 0.0);
            assert_eq!(st.einlagern(-3.0), 0.0);
        }

        #[test]
        fn shrinking_store_spoils_the_excess() {
            let mut st = Store {
                bestand: 10.0,
                kapazitaet: 10.0,
            };
            assert_eq!(st.resize(6.0), 4.0);
            assert_eq!(st.bestand, 6.0);
            assert_eq!(st.resize(20.0), 0.0);
        }
    }

    mod harvest_factor {
        use super::*;

        #[test]
        fn summer_drought_halves_the_harvest() {
            assert_eq!(harvest_factor(Season::Sommer, false), 1.2);
            assert_eq!(harvest_factor(Season::Sommer, true), 0.5);
        }

        #[test]
        fn winter_harvest_is_low_and_drought_only_matters_in_summer() {
            assert_eq!(harvest_factor(Season::Winter, false), 0.3);
            assert_eq!(harvest_factor(Season::Fruehling, true), 1.0);
            assert_eq!(power_factor(Season::Winter), 1.2);
            assert_eq!(power_factor(Season::Herbst), 1.0);
        }
    }

    mod plan_supply {
        use super::*;

        #[test]
        fn new_city_has_waterworks_store_power_plant_and_farm() {
            let s = sim(32);
            assert_eq!(s.count_key(WATERWORKS), 1);
            // Lager oder Lebensmittelfabrik (zählt als Lager)
            assert!(s.food_stores() >= 1);
            assert!(s.count_key(STORE) + s.count_key(FOOD_FACTORY) >= 1);
            assert!(s.count_key(POWER_PLANT) >= 1);
            assert!(s.count_key(FARM) >= 1);
            assert!(s.farmers() >= s.farmers_needed());
        }

        #[test]
        fn power_plant_is_added_at_ninety_percent_load() {
            let mut s = sim(33);
            let before = s.count_key(POWER_PLANT);
            // 1000 Einwohner je Kraftwerk; 90 % ist erreicht, sobald genug Einwohner da sind
            while s.power_demand() < 0.9 * before as f64 * KRAFTWERK_EINWOHNER {
                if s.spawn_resident(0.0).is_none() {
                    break;
                }
            }
            s.plan_supply();
            assert_eq!(s.count_key(POWER_PLANT), before + 1);
        }

        #[test]
        fn farms_are_built_at_the_edge_for_one_fifth_farmers() {
            let mut s = sim(34);
            for _ in 0..60 {
                s.spawn_resident(0.0);
            }
            s.plan_supply();
            s.recruit_farmers();
            assert!(s.farmers() >= s.farmers_needed());
            let others: Vec<f64> = s
                .buildings
                .values()
                .filter(|b| b.key != FARM)
                .map(|b| s.world.plots[b.plot].dist)
                .collect();
            let edge = others.iter().copied().fold(0.0, f64::max);
            for farm in s.buildings.values().filter(|b| b.key == FARM) {
                let d = s.world.plots[farm.plot].dist;
                // am Rand: weiter draußen als die meisten Gebäude, aber nah an der Stadt
                assert!(d <= edge + 2.0 * BLOCK as f64, "{d} > {edge}");
                let inner = others.iter().filter(|x| **x < d).count();
                assert!(
                    inner * 10 >= others.len() * 7,
                    "{inner} von {}",
                    others.len()
                );
            }
        }
    }

    mod supply_hour {
        use super::*;

        #[test]
        fn store_starts_full_and_one_store_lasts_three_winter_days() {
            let mut s = sim(35);
            hours(&mut s, 1);
            assert!(s.supply.lager.bestand > 0.0);
            assert_eq!(s.supply.mangel.nahrung, 0.0);
            // Winter mit nur einem Lager: Ernte 0,3 → nach 3 Tagen Vorrat herrscht Mangel
            assert_eq!(s.food_stores(), 1);
            s.sim_ms = 61.0 * DAY;
            s.init_runtime();
            hours(&mut s, 24 * 5);
            assert_eq!(s.cal.season(s.sim_ms), Season::Winter);
            assert!(s.supply.mangel.nahrung > 0.3, "{:?}", s.supply.mangel);
        }

        #[test]
        fn each_store_holds_three_days_and_city_builds_stores_before_winter() {
            let mut s = sim(38);
            let pop = s.residents.len() as f64;
            assert_eq!(s.food_stores(), 1);
            assert_eq!(s.food_capacity(), 3.0 * pop);
            assert_eq!(s.food_stores_for_winter(), 5);
            // Herbst: die Stadt baut Lager für den Winter
            s.sim_ms = 45.0 * DAY;
            s.init_runtime();
            for _ in 0..6 {
                s.plan_supply();
            }
            assert_eq!(s.food_stores(), 5);
            assert_eq!(s.food_capacity(), 15.0 * pop);
        }

        #[test]
        fn water_needs_waterworks() {
            let mut s = sim(36);
            hours(&mut s, 1);
            assert_eq!(s.supply.mangel.wasser, 0.0);
            // ohne Stadtwerke kein Wasser (bis die Stadt neue baut)
            s.buildings.retain(|_, b| b.key != WATERWORKS);
            s.account_hour(s.sim_ms);
            assert_eq!(s.supply.mangel.wasser, 1.0);
            s.plan_supply();
            assert_eq!(s.count_key(WATERWORKS), 1);
        }

        #[test]
        fn garbage_is_collected_every_three_days() {
            let mut s = sim(37);
            hours(&mut s, 24 * 4);
            let d = s.supply.gestern.clone().unwrap();
            assert!(d.muell.erzeugt > 0.0);
            let total: f64 = s.supply.muell.iter().sum();
            // höchstens 3 Tage Müll liegt je Viertel
            assert!(total <= s.residents.len() as f64 * 3.0 + 1e-6);
            // Tag 4 (Index 3) ist zu Ende: jedes Viertel wurde pünktlich geleert
            assert!(s.overdue_districts(3, 23).is_empty());
            assert!(s.supply.abgeholt.iter().all(|a| (1..=3).contains(a)));
        }
    }

    mod feeds_per_farmer {
        use super::*;
        use crate::sim::testutil::learn;

        #[test]
        fn agriculture_stages_follow_the_table() {
            let mut s = sim(51);
            assert_eq!(s.feeds_per_farmer(), 5.0);
            learn(&mut s, &["L1", "L2"]);
            assert_eq!(s.feeds_per_farmer(), 12.0);
        }

        #[test]
        fn fewer_farmers_are_needed_and_the_rest_moves_on() {
            let mut s = sim(51);
            for _ in 0..300 {
                s.spawn_resident(0.0);
            }
            hours(&mut s, 2);
            let before = s.farmers_needed();
            learn(&mut s, &["L1", "L2", "L3", "L4"]);
            assert!(s.farmers_needed() * 4 < before);
            for _ in 0..30 {
                s.recruit_farmers();
            }
            assert!(s.farmers() <= s.farmers_needed() + 20);
        }
    }

    mod farmers_needed {
        use super::*;

        #[test]
        fn one_farmer_per_five_residents() {
            let mut s = sim(52);
            for _ in 0..32 {
                s.spawn_resident(0.0);
            }
            assert_eq!(s.residents.len(), 40);
            assert_eq!(s.farmers_needed(), 8);
        }

        #[test]
        fn emergency_plan_needs_a_quarter_more() {
            let mut s = sim(52);
            for _ in 0..32 {
                s.spawn_resident(0.0);
            }
            s.supply.notfall = true;
            assert_eq!(s.farmers_needed(), 10);
        }
    }

    mod research_effects {
        use super::*;
        use crate::sim::testutil::learn;

        #[test]
        fn grid_expansion_raises_plant_capacity_and_smart_grid_cuts_demand() {
            let mut s = sim(52);
            let (cap, demand) = (s.plant_capacity(), s.power_demand());
            learn(
                &mut s,
                &[
                    "T1", "T2", "T3", "T4", "I1", "I2", "T5", "T6", "S2", "T7", "T8", "I3", "I4",
                    "L1", "L2", "L3", "L4", "I5",
                ],
            );
            assert_eq!(s.plant_capacity(), cap * 1.25);
            assert!((s.power_demand() - demand * 0.9).abs() < 1e-9);
        }

        #[test]
        fn storage_doubles_and_cloud_seeding_halves_drought_losses() {
            let mut s = sim(52);
            let cap = s.food_capacity();
            learn(&mut s, &["I1"]);
            assert_eq!(s.food_capacity(), cap * 2.0);
            s.weather.aktuell.trockenzeit = true;
            assert_eq!(s.harvest_now(Season::Sommer), 0.5);
            learn(
                &mut s,
                &[
                    "T1", "T2", "T3", "T4", "T5", "S2", "T6", "T7", "T8", "L1", "L2", "L3", "L4",
                    "U1", "M1", "U2", "U3", "I2", "U4", "K1", "U5", "U6", "M2", "M3", "M4", "M5",
                    "T9", "U7", "U8",
                ],
            );
            assert!((s.harvest_now(Season::Sommer) - 0.85).abs() < 1e-9);
        }
    }
}
