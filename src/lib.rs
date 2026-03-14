//! Colonies & Companies — 18th Century Grand Strategy Simulation Engine
//!
//! This crate is the pure-Rust simulation kernel. It can be driven headlessly
//! via the CLI binary (`colonies`) or called from Godot 4 via GDExtension.

pub mod data;
pub mod model;
pub mod simulation;

pub use model::economy::TradeGood;
pub use model::faction::{Faction, FactionId, GovernmentType};
pub use model::military::{Army, Fleet};
pub use model::province::{Province, ProvinceId};
pub use model::sea_zone::{SeaZone, SeaZoneId};
pub use simulation::turn::{GameDate, Season};

use anyhow::Result;
use rand::{rngs::SmallRng, SeedableRng};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

// ── Central game state ────────────────────────────────────────────────────────

/// The complete, serialisable state of a running campaign.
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
    pub pending_events: Vec<simulation::events::PendingEvent>,
    /// Deterministic seed; recreate RNG from this when randomness is needed.
    pub rng_seed: u64,
}

impl GameState {
    /// Load a new campaign from the data directory.
    pub fn new_campaign(data_dir: &Path, rng_seed: u64) -> Result<Self> {
        let world = data::loader::load_world(data_dir)?;
        data::validation::validate(&world)?;

        let market = model::economy::GlobalMarket::from_world(&world);
        let diplomacy = model::diplomacy::DiplomacyState::default();

        Ok(GameState {
            date: GameDate { year: 1680, season: Season::Spring },
            provinces: world.provinces,
            factions: world.factions,
            sea_zones: world.sea_zones,
            armies: Vec::new(),
            fleets: Vec::new(),
            market,
            diplomacy,
            pending_events: Vec::new(),
            rng_seed,
        })
    }

    /// Advance the simulation by one seasonal tick.
    pub fn advance_tick(&mut self) -> Result<simulation::turn::TickResult> {
        let mut rng = SmallRng::seed_from_u64(self.rng_seed ^ self.date.absolute_tick() as u64);
        simulation::turn::advance(self, &mut rng)
    }

    /// Return an RNG seeded deterministically for this tick.
    pub fn rng_for_tick(&self) -> SmallRng {
        SmallRng::seed_from_u64(self.rng_seed ^ self.date.absolute_tick() as u64)
    }
}
