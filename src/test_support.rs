//! Shared fixtures for unit tests.

use crate::model::diplomacy::{CasusBelli, DiplomacyState, War, WarId};
use crate::model::faction::{DomesticFactions, Faction, FactionId, GovernmentType};
use crate::model::military::{
    Army, Fleet, MilitaryCulture, Regiment, ShipRole, UnitType, Vessel,
};
use crate::model::province::{
    Climate, GovernanceType, PortKind, Province, ProvinceId, ProvinceState, ResourceProduction,
    Terrain, Tier, Town,
};
use crate::model::religion::Faith;
use crate::model::sea_zone::SeaZoneId;
use crate::{GameState, TradeGood};
use rand::{rngs::SmallRng, SeedableRng};
use std::collections::BTreeMap;
use std::path::Path;

pub fn fid(s: &str) -> FactionId {
    FactionId(s.into())
}

pub fn pid(s: &str) -> ProvinceId {
    ProvinceId(s.into())
}

pub fn zid(s: &str) -> SeaZoneId {
    SeaZoneId(s.into())
}

pub fn seeded(seed: u64) -> SmallRng {
    SmallRng::seed_from_u64(seed)
}

/// The real world of 1680.
pub fn world_1680() -> GameState {
    GameState::new_campaign(Path::new("data"), 5).expect("campaign loads")
}

/// An inland, contented, middling core province with no towns.
pub fn a_province(id: &str, subregion: &str, controller: Option<&str>) -> Province {
    Province {
        id: pid(id),
        name: id.into(),
        subregion: subregion.into(),
        terrain: Terrain::Plains,
        climate: Climate::Temperate,
        towns: vec![],
        has_coastline: false,
        has_port: false,
        sea_zone_access: vec![],
        emerging_nations: vec![],
        state: ProvinceState {
            controller: controller.map(fid),
            occupier: None,
            governance: GovernanceType::CoreTerritory,
            population: 1000,
            development: Tier::new(3),
            loyalty: 0.8,
            grievance: 0.1,
            enlightenment: 0.0,
            garrison: 0,
            fortification_level: 0,
            dominant_faith: Faith::Catholic,
            religious_tension: 0.0,
        },
    }
}

pub fn a_faction(id: &str, capital: &str) -> Faction {
    Faction {
        id: fid(id),
        name: id.into(),
        adjective: id.into(),
        government_type: GovernmentType::AbsoluteMonarchy,
        capital: pid(capital),
        treasury: 1000.0,
        debt: 0.0,
        stability: 0.7,
        prestige: 0.5,
        domestic_factions: DomesticFactions::default(),
        trade_policies: BTreeMap::new(),
        manpower: 5000,
        naval_manpower: 0,
        is_bankrupt: false,
        bankruptcy_ticks: 0,
        reputation: 0.5,
        aggression: 0.5,
        primary_faith: Faith::Catholic,
        rivals: Vec::new(),
        military_culture: MilitaryCulture::WesternEuropean,
    }
}

/// A town: undeveloped, unless given a good.
pub fn a_town(name: &str, good: Option<TradeGood>) -> Town {
    Town {
        name: name.into(),
        production: good.map(|good| ResourceProduction { good, output: Tier::new(2) }),
        is_port: false,
        port_kind: None,
        position: None,
    }
}

pub fn a_port(name: &str, kind: Option<PortKind>) -> Town {
    Town { is_port: true, port_kind: kind, ..a_town(name, None) }
}

/// Fully supplied, full-strength, full-morale: power is `regiments × power`.
pub fn an_army(id: u32, owner: &str, location: &str, regiments: usize, power: f32) -> Army {
    Army {
        id,
        owner: fid(owner),
        name: format!("{owner} army {id}"),
        location: pid(location),
        regiments: (0..regiments)
            .map(|_| Regiment {
                name: "Line Infantry".into(),
                unit_type: UnitType::LineInfantry,
                power,
                men: 1000,
                strength: 1.0,
                morale: 1.0,
                home_province: pid(location),
            })
            .collect(),
        supply_level: 1.0,
        attrition: 0.0,
        is_besieging: false,
        order: None,
    }
}

pub fn a_fleet(id: u32, owner: &str, zone: &str, vessels: usize, power: f32) -> Fleet {
    Fleet {
        id,
        owner: fid(owner),
        name: format!("{owner} fleet {id}"),
        location: zid(zone),
        vessels: (0..vessels)
            .map(|_| Vessel {
                name: "Frigate".into(),
                role: ShipRole::Frigate,
                power,
                crew: 200,
                strength: 1.0,
            })
            .collect(),
        transporting: None,
        order: None,
    }
}

pub fn start_war(diplomacy: &mut DiplomacyState, attacker: &str, defender: &str) -> WarId {
    let id = diplomacy.next_war_id();
    diplomacy.wars.insert(
        id.clone(),
        War {
            id: id.clone(),
            name: format!("{attacker} vs. {defender} War"),
            attackers: vec![fid(attacker)],
            defenders: vec![fid(defender)],
            started_turn: 0,
            casus_belli: CasusBelli::BalanceOfPower,
            war_score: 0,
        },
    );
    id
}
