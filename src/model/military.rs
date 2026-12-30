use crate::model::faction::FactionId;
use crate::model::province::ProvinceId;
use serde::{Deserialize, Serialize};

// ── Unit types ────────────────────────────────────────────────────────────────

/// The mechanical class of a unit — how it fights. Historical identity
/// (Janissaries, Winged Hussars, Green Standard Infantry…) lives in the
/// data-driven `UnitTemplate`s that reference these roles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnitType {
    /// Drilled musket-and-bayonet infantry fighting in line.
    LineInfantry,
    /// Skirmishers, jägers, rangers.
    LightInfantry,
    /// Firearm or spear infantry without European line drill.
    IrregularInfantry,
    /// Shock infantry fighting hand-to-hand (samurai, Janissary charges).
    MeleeInfantry,
    Militia,
    /// Cuirassiers, winged hussars, banner cavalry, war elephants.
    HeavyCavalry,
    /// Hussars, Cossacks, deli, pindari, plains horsemen.
    LightCavalry,
    /// Composite-bow cavalry of the steppe.
    HorseArcher,
    FieldArtillery,
    SiegeArtillery,
    HorseArtillery,
}

impl UnitType {
    /// Fallback combat power when no template is attached.
    pub fn base_combat_power(self) -> f32 {
        match self {
            UnitType::LineInfantry => 1.0,
            UnitType::LightInfantry => 0.9,
            UnitType::IrregularInfantry => 0.7,
            UnitType::MeleeInfantry => 0.9,
            UnitType::Militia => 0.5,
            UnitType::HeavyCavalry => 1.3,
            UnitType::LightCavalry => 1.0,
            UnitType::HorseArcher => 1.0,
            UnitType::FieldArtillery => 1.5,
            UnitType::SiegeArtillery => 1.4,
            UnitType::HorseArtillery => 1.7,
        }
    }
}

// ── Military cultures ─────────────────────────────────────────────────────────

/// Which military tradition a faction recruits from. Determines the unit
/// roster: European colonial powers drill line infantry; the Qing field
/// banner cavalry and matchlock masses; the steppe fights on horseback.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MilitaryCulture {
    WesternEuropean,
    /// Russia, Poland-Lithuania, the Danubian principalities — westernises
    /// on the Petrine schedule via later-dated templates.
    EasternEuropean,
    /// Ottoman, Persian, and Barbary gunpowder traditions.
    IslamicGunpowder,
    /// Mughal, Maratha, Deccani, and south Indian warfare.
    SouthAsian,
    /// Qing, Joseon, Tokugawa, and mainland/maritime Southeast Asia.
    EastAsian,
    /// Kazakh, Kalmyk, Dzungar, Crimean, and Central Asian khanates.
    SteppeNomad,
    IndigenousAmerican,
    African,
    Oceanian,
}

// ── Unit templates ────────────────────────────────────────────────────────────

/// A historical unit type loaded from data/units.toml: a named, culture- and
/// era-gated recruitable with its own power and costs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UnitTemplate {
    pub id: String,
    pub name: String,
    pub role: UnitType,
    pub cultures: Vec<MilitaryCulture>,
    /// First year the unit can be raised.
    #[serde(default = "default_from")]
    pub from: u16,
    /// Last year (inclusive) it remains in service.
    #[serde(default = "default_until")]
    pub until: u16,
    /// Combat power of one full-strength regiment.
    pub power: f32,
    /// Gold to raise one regiment.
    pub gold_cost: f32,
    /// Men drawn from the manpower pool per regiment.
    pub men: u32,
    /// If non-empty, only these faction ids may raise the unit
    /// (Janissaries are Ottoman, the Eight Banners are Qing).
    #[serde(default)]
    pub factions: Vec<String>,
}

fn default_from() -> u16 {
    1680
}
fn default_until() -> u16 {
    1820
}

impl UnitTemplate {
    pub fn available(&self, culture: MilitaryCulture, year: u16, faction_id: &str) -> bool {
        self.cultures.contains(&culture)
            && year >= self.from
            && year <= self.until
            && (self.factions.is_empty() || self.factions.iter().any(|f| f == faction_id))
    }
}

// ── Regiment ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Regiment {
    /// Historical unit name from the template ("Janissaries", "Line Infantry").
    pub name: String,
    pub unit_type: UnitType,
    /// Combat power at full strength (from the template).
    pub power: f32,
    /// Men in the regiment at full strength.
    pub men: u32,
    /// Strength 0.0–1.0 (1.0 = full strength).
    pub strength: f32,
    /// Morale 0.0–1.0.
    pub morale: f32,
    /// Province where the regiment was recruited (affects loyalty/nationalism).
    pub home_province: ProvinceId,
}

impl Regiment {
    pub fn effective_power(&self) -> f32 {
        self.power * self.strength * (0.5 + 0.5 * self.morale)
    }
}

// ── Army ──────────────────────────────────────────────────────────────────────

/// A standing player order. `None` means the army follows the automatic
/// campaign logic (defend the realm, carry the war to the enemy).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArmyOrder {
    /// Stand fast (still fights if attacked; still pinned by enemies).
    Hold,
    /// March toward the given province, then hold there.
    MoveTo(ProvinceId),
}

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
    /// Player order; None = automatic behaviour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<ArmyOrder>,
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

/// Mechanical class of a warship; historical identity lives in ShipTemplates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShipRole {
    /// Capital ships fighting in the line of battle.
    ShipOfTheLine,
    /// Cruisers: frigates, ghurabs, war junks.
    Frigate,
    /// Sloops, xebecs, dhows, war canoes.
    LightCraft,
    /// Oared Mediterranean/Baltic craft — obsolete by the 1770s.
    Galley,
}

/// A historical warship type from data/ships.toml, gated like land units.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShipTemplate {
    pub id: String,
    pub name: String,
    pub role: ShipRole,
    pub cultures: Vec<MilitaryCulture>,
    #[serde(default = "default_from")]
    pub from: u16,
    #[serde(default = "default_until")]
    pub until: u16,
    pub power: f32,
    pub gold_cost: f32,
    /// Sailors drawn from the naval manpower pool.
    pub crew: u32,
    #[serde(default)]
    pub factions: Vec<String>,
}

impl ShipTemplate {
    pub fn available(&self, culture: MilitaryCulture, year: u16, faction_id: &str) -> bool {
        self.cultures.contains(&culture)
            && year >= self.from
            && year <= self.until
            && (self.factions.is_empty() || self.factions.iter().any(|f| f == faction_id))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Vessel {
    /// Historical type name from the template ("74-Gun Ship of the Line").
    pub name: String,
    pub role: ShipRole,
    pub power: f32,
    pub crew: u32,
    pub strength: f32,
}

/// A standing player order for a fleet. `None` = automatic cruising.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FleetOrder {
    /// Stay on station in the current zone.
    Hold,
    /// Sail toward the given zone, then hold station there.
    MoveTo(crate::model::sea_zone::SeaZoneId),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Fleet {
    pub id: u32,
    pub owner: FactionId,
    pub name: String,
    pub location: crate::model::sea_zone::SeaZoneId,
    pub vessels: Vec<Vessel>,
    pub transporting: Option<u32>,
    /// Player order; None = automatic behaviour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<FleetOrder>,
}

impl Fleet {
    pub fn total_power(&self) -> f32 {
        self.vessels.iter().map(|v| v.power * v.strength).sum()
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;

    fn template(from: u16, until: u16, factions: &[&str]) -> UnitTemplate {
        UnitTemplate {
            id: "guards".into(),
            name: "Guards".into(),
            role: UnitType::LineInfantry,
            cultures: vec![MilitaryCulture::WesternEuropean],
            from,
            until,
            power: 1.0,
            gold_cost: 10.0,
            men: 1000,
            factions: factions.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn units_serve_from_first_year_to_last_inclusive() {
        let t = template(1700, 1750, &[]);
        let serves = |year| t.available(MilitaryCulture::WesternEuropean, year, "france");
        assert!(!serves(1699));
        assert!(serves(1700) && serves(1750));
        assert!(!serves(1751));
    }

    #[test]
    fn units_are_gated_by_culture_and_faction() {
        let any = template(1680, 1820, &[]);
        assert!(!any.available(MilitaryCulture::EastAsian, 1700, "qing"));
        let french = template(1680, 1820, &["france"]);
        assert!(french.available(MilitaryCulture::WesternEuropean, 1700, "france"));
        assert!(!french.available(MilitaryCulture::WesternEuropean, 1700, "spain"));
    }

    #[test]
    fn a_regiment_fights_by_strength_and_half_by_morale() {
        let mut r = an_army(0, "france", "paris", 1, 2.0).regiments.remove(0);
        assert_eq!(r.effective_power(), 2.0);
        r.morale = 0.0;
        assert_eq!(r.effective_power(), 1.0, "broken men still fight at half");
        r.strength = 0.5;
        assert_eq!(r.effective_power(), 0.5);
    }

    #[test]
    fn a_starving_army_fights_at_half_power() {
        let mut army = an_army(0, "france", "paris", 4, 1.0);
        assert_eq!(army.total_power(), 4.0);
        army.supply_level = 0.0;
        assert_eq!(army.total_power(), 2.0);
    }

    #[test]
    fn an_empty_force_has_no_power() {
        assert_eq!(an_army(0, "france", "paris", 0, 1.0).total_power(), 0.0);
        assert_eq!(a_fleet(0, "france", "north_sea", 0, 1.0).total_power(), 0.0);
    }

    #[test]
    fn a_damaged_fleet_loses_power_in_proportion() {
        let mut fleet = a_fleet(0, "england", "north_sea", 4, 2.0);
        assert_eq!(fleet.total_power(), 8.0);
        fleet.vessels[0].strength = 0.5;
        assert_eq!(fleet.total_power(), 7.0);
    }
}
