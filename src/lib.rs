pub mod data;
pub mod model;
pub mod simulation;

pub use model::economy::TradeGood;
pub use model::faction::{Faction, FactionId, GovernmentType};
pub use model::military::{Army, Fleet};
pub use model::province::{Province, ProvinceId};
pub use model::sea_zone::{SeaZone, SeaZoneId};
pub use simulation::events::EventDef;
pub use simulation::turn::{GameDate, Season, TickResult};

pub use data::adjacency::SubregionAdjacency;
pub use data::province_adjacency::{Border, BorderCrossing, Pass, ProvinceAdjacency};
pub use model::geography::{
    CoastalWaters, Hydrology, Lake, ProvinceGeography, Relief, River,
};

use anyhow::Result;
use rand::{rngs::SmallRng, SeedableRng};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

// ── Central game state ────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameState {
    pub date: GameDate,
    pub provinces: BTreeMap<ProvinceId, Province>,
    pub factions: BTreeMap<FactionId, Faction>,
    pub sea_zones: BTreeMap<SeaZoneId, SeaZone>,
    pub armies: Vec<Army>,
    pub fleets: Vec<Fleet>,
    pub market: model::economy::GlobalMarket,
    pub diplomacy: model::diplomacy::DiplomacyState,
    /// All event definitions loaded from data/events/*.toml
    pub event_defs: Vec<EventDef>,
    /// IDs of non-repeatable events that have already fired.
    pub fired_event_ids: BTreeSet<String>,
    /// Subregion land-border pairs — used to restrict war declarations to
    /// geographically plausible opponents.
    pub adjacency: SubregionAdjacency,
    /// Province-level land borders with their lengths, derived from the map
    /// raster (data/map/province_adjacency.toml). This is what armies march
    /// along. Empty when the map has not been generated, in which case
    /// movement falls back to the coarse subregion graph.
    #[serde(default)]
    pub province_adjacency: ProvinceAdjacency,
    /// Relief, coastal waters, area and centroid per province — measured off
    /// the map raster, not authored.
    #[serde(default)]
    pub geography: BTreeMap<ProvinceId, model::geography::ProvinceGeography>,
    /// Rivers and lakes as routes: which provinces they link, and how far up a
    /// boat gets.
    #[serde(default)]
    pub hydrology: model::geography::Hydrology,
    /// Historical unit roster, culture- and era-gated (data/units.toml).
    #[serde(default)]
    pub unit_templates: Vec<model::military::UnitTemplate>,
    /// Naval roster (data/ships.toml).
    #[serde(default)]
    pub ship_templates: Vec<model::military::ShipTemplate>,
    pub rng_seed: u64,
}

impl GameState {
    pub fn new_campaign(data_dir: &Path, rng_seed: u64) -> Result<Self> {
        let mut world = data::loader::load_world(data_dir)?;
        let placed = data::loader::apply_town_positions(data_dir, &mut world.provinces)?;
        data::validation::validate(&world)?;

        let market = model::economy::GlobalMarket::from_world(&world);
        let event_defs = data::loader::load_events(data_dir)?;
        let adjacency = data::loader::load_adjacency(data_dir)?;
        let province_adjacency = data::loader::load_province_adjacency(data_dir)?;
        let geography = data::loader::load_province_geography(data_dir)?;
        let hydrology = data::loader::load_hydrology(data_dir)?;
        let unit_templates = data::loader::load_units(data_dir)?;
        let ship_templates = data::loader::load_ships(data_dir)?;

        // A border naming a province that does not exist means the map and the
        // province data have drifted apart — usually a province renamed without
        // regenerating the map. Left alone it silently strands armies.
        for id in province_adjacency.province_ids() {
            if !world.provinces.contains_key(id) {
                anyhow::bail!(
                    "data/map/province_adjacency.toml has a border for '{id}', which is \
                     not a known province. Regenerate the map: \
                     cargo run --release -p mapgen -- build"
                );
            }
        }

        log::info!(
            "Loaded {} event definitions, {} subregion borders, {} provinces with \
             land borders, {} with relief, {} rivers, {} lakes and {} placed towns.",
            event_defs.len(),
            adjacency.len(),
            province_adjacency.len(),
            geography.len(),
            hydrology.rivers.len(),
            hydrology.lakes.len(),
            placed
        );

        Ok(GameState {
            date: GameDate { year: 1680, season: Season::Spring },
            provinces: world.provinces,
            factions: world.factions,
            sea_zones: world.sea_zones,
            armies: Vec::new(),
            fleets: Vec::new(),
            market,
            diplomacy: model::diplomacy::DiplomacyState::default(),
            event_defs,
            fired_event_ids: BTreeSet::new(),
            adjacency,
            province_adjacency,
            geography,
            hydrology,
            unit_templates,
            ship_templates,
            rng_seed,
        })
    }

    pub fn advance_tick(&mut self) -> Result<TickResult> {
        let mut rng = self.rng_for_tick();
        simulation::turn::advance(self, &mut rng)
    }

    /// Save the full campaign state to a RON file (human-readable; RON is
    /// used because our maps have tuple and enum keys JSON cannot express).
    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = ron::ser::to_string(self)?;
        std::fs::write(path, text)?;
        Ok(())
    }

    /// Load a campaign saved with [`GameState::save`].
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)?;
        Ok(ron::de::from_str(&text)?)
    }

    pub fn rng_for_tick(&self) -> SmallRng {
        SmallRng::seed_from_u64(self.rng_seed ^ self.date.absolute_tick() as u64)
    }

    /// Number of provinces controlled by a faction.
    pub fn province_count(&self, fid: &FactionId) -> usize {
        self.provinces
            .values()
            .filter(|p| p.is_controlled_by(fid))
            .count()
    }

    /// Current number of active wars.
    pub fn active_war_count(&self) -> usize {
        self.diplomacy.wars.len()
    }
}
