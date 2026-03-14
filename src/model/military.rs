use crate::model::faction::FactionId;
use crate::model::province::ProvinceId;
use serde::{Deserialize, Serialize};

// ── Unit types ────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnitType {
    LineInfantry,
    LightInfantry,
    Cavalry,
    Artillery,
    Militia,
    Irregulars,
    NavalInfantry,
}

impl UnitType {
    /// Combat power of one regiment of this type.
    pub fn base_combat_power(self) -> f32 {
        match self {
            UnitType::LineInfantry => 1.0,
            UnitType::LightInfantry => 0.85,
            UnitType::Cavalry => 1.3,
            UnitType::Artillery => 1.5,
            UnitType::Militia => 0.5,
            UnitType::Irregulars => 0.6,
            UnitType::NavalInfantry => 0.9,
        }
    }

    /// Manpower cost to recruit one regiment.
    pub fn recruitment_cost(self) -> u32 {
        match self {
            UnitType::Artillery => 800,
            UnitType::Cavalry => 600,
            UnitType::LineInfantry => 500,
            UnitType::LightInfantry => 450,
            UnitType::NavalInfantry => 450,
            UnitType::Irregulars => 300,
            UnitType::Militia => 200,
        }
    }
}

// ── Regiment ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Regiment {
    pub unit_type: UnitType,
    /// Strength 0.0–1.0 (1.0 = full strength).
    pub strength: f32,
    /// Morale 0.0–1.0.
    pub morale: f32,
    /// Province where the regiment was recruited (affects loyalty/nationalism).
    pub home_province: ProvinceId,
}

impl Regiment {
    pub fn effective_power(&self) -> f32 {
        self.unit_type.base_combat_power() * self.strength * (0.5 + 0.5 * self.morale)
    }
}

// ── Army ──────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Army {
    pub id: u32,
    pub owner: FactionId,
    pub name: String,
    pub location: ProvinceId,
    pub regiments: Vec<Regiment>,
    /// 0.0 = starving, 1.0 = fully supplied.
    pub supply_level: f32,
    /// Accumulated attrition this season.
    pub attrition: f32,
    pub is_besieging: bool,
}

impl Army {
    pub fn total_power(&self) -> f32 {
        self.regiments.iter().map(|r| r.effective_power()).sum::<f32>()
            * (0.5 + 0.5 * self.supply_level)
    }

    pub fn manpower_count(&self) -> u32 {
        self.regiments.len() as u32
    }

    pub fn average_morale(&self) -> f32 {
        if self.regiments.is_empty() {
            return 0.0;
        }
        self.regiments.iter().map(|r| r.morale).sum::<f32>() / self.regiments.len() as f32
    }
}

// ── Naval vessels ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShipType {
    FirstRate,
    ThirdRate,
    Frigate,
    Sloop,
    Transport,
    FireShip,
}

impl ShipType {
    pub fn combat_power(self) -> f32 {
        match self {
            ShipType::FirstRate => 10.0,
            ShipType::ThirdRate => 6.0,
            ShipType::Frigate => 2.5,
            ShipType::Sloop => 1.0,
            ShipType::Transport => 0.1,
            ShipType::FireShip => 3.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Vessel {
    pub ship_type: ShipType,
    pub strength: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Fleet {
    pub id: u32,
    pub owner: FactionId,
    pub name: String,
    pub location: crate::model::sea_zone::SeaZoneId,
    pub vessels: Vec<Vessel>,
    pub transporting: Option<u32>,
}

impl Fleet {
    pub fn total_power(&self) -> f32 {
        self.vessels.iter().map(|v| v.ship_type.combat_power() * v.strength).sum()
    }
}

// ── Battle ────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BattleStance {
    AggressiveAssault,
    Cautious,
    FlankingManoeuvre,
    Defensive,
    Siege,
    AvoidBattle,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BattleResult {
    pub attacker: FactionId,
    pub defender: FactionId,
    pub province: ProvinceId,
    pub attacker_won: bool,
    pub attacker_casualties: f32,
    pub defender_casualties: f32,
    pub narrative: String,
}
