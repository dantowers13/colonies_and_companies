use crate::model::economy::TradeGood;
use crate::model::faction::FactionId;
use crate::model::religion::Faith;
use crate::model::sea_zone::SeaZoneId;
use serde::{Deserialize, Serialize};

// ── Identifiers ───────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ProvinceId(pub String);

impl std::fmt::Display for ProvinceId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

// ── Static geography ──────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Terrain {
    Plains,
    Hills,
    Mountains,
    Forest,
    Desert,
    Jungle,
    Swamp,
    Steppe,
    Tundra,
    Coast,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Climate {
    Temperate,
    Mediterranean,
    Continental,
    Tropical,
    Arid,
    Subarctic,
    Arctic,
    Monsoon,
}

/// How strongly a province is integrated into its controlling faction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GovernanceType {
    /// Fully integrated home territory.
    CoreTerritory,
    /// Governed directly by the crown but overseas.
    CrownColony,
    /// Self-governing colony under a royal charter.
    CharterColony,
    /// Small commercial outpost, minimal settlement.
    TradingPost,
    /// Territory administered by a chartered company.
    CompanyTerritory,
    /// Nominally subordinate state; pays tribute.
    VassalTributary,
    /// Province currently uncontrolled / frontier.
    Frontier,
}

/// 1 (lowest) to 5 (highest), matching the design spreadsheet tiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Tier(pub u8);

impl Tier {
    pub fn new(v: u8) -> Self {
        assert!((1..=5).contains(&v), "Tier must be 1–5");
        Tier(v)
    }
    pub fn as_f32(self) -> f32 { self.0 as f32 }
}

/// A resource this province can produce, with its base output tier.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceProduction {
    pub good: TradeGood,
    pub output: Tier,
}

/// The nation or polity this province could become under the right conditions.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmergingNation {
    pub name: String,
    pub transformation_type: TransformationType,
    pub key_triggers: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransformationType {
    ColonialIndependence,
    NationalLiberation,
    RepublicanRevolution,
    FrontierConsolidation,
    SeparatistFragmentation,
    CompanyBreakaway,
    Conquest,
    SuccessionCrisis,
}

// ── Dynamic province state ────────────────────────────────────────────────────

/// All mutable state for a province during a campaign.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProvinceState {
    /// Currently controlling faction (None = frontier / contested).
    pub controller: Option<FactionId>,
    pub governance: GovernanceType,
    /// Population scale 1–5.
    pub population: Tier,
    /// Economic development 1–5.
    pub development: Tier,
    /// 0.0 = total disloyalty, 1.0 = perfectly loyal.
    pub loyalty: f32,
    /// Accumulated colonial/political grievance 0.0–1.0.
    pub grievance: f32,
    /// Enlightenment idea penetration 0.0–1.0.
    pub enlightenment: f32,
    /// Number of garrison troops (abstract units).
    pub garrison: u32,
    /// Star-fort level 0–3.
    pub fortification_level: u8,
    /// Dominant faith in this province.
    pub dominant_faith: Faith,
    /// Religious tension 0.0–1.0 (0 = homogeneous, 1 = near-explosion).
    pub religious_tension: f32,
}

// ── Full province ─────────────────────────────────────────────────────────────

/// A geographic province: immutable geography + mutable campaign state.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Province {
    pub id: ProvinceId,
    pub name: String,
    pub subregion: String,
    pub terrain: Terrain,
    pub climate: Climate,
    pub resources: Vec<ResourceProduction>,
    pub has_coastline: bool,
    pub has_port: bool,
    pub sea_zone_access: Vec<SeaZoneId>,
    pub emerging_nations: Vec<EmergingNation>,
    pub state: ProvinceState,
}

impl Province {
    /// Base tax income in gold per season (before modifiers).
    pub fn base_tax(&self) -> f32 {
        self.state.development.as_f32() * 5.0 * self.state.loyalty
    }

    /// Effective production multiplier accounting for population and development.
    pub fn production_multiplier(&self) -> f32 {
        (self.state.population.as_f32() * self.state.development.as_f32()) / 25.0
    }

    /// Whether independence conditions are approaching.
    pub fn independence_risk(&self) -> f32 {
        (self.state.grievance * 0.6 + self.state.enlightenment * 0.4)
            * (1.0 - self.state.loyalty)
    }

    pub fn is_colonial(&self) -> bool {
        matches!(
            self.state.governance,
            GovernanceType::CrownColony
                | GovernanceType::CharterColony
                | GovernanceType::CompanyTerritory
        )
    }

    /// Risk of an uprising in a core or vassal province this tick (0.0–1.0).
    ///
    /// `bankruptcy_ticks` is the number of ticks the controlling faction has been
    /// bankrupt — this exponentially amplifies unrest as unpaid soldiers and empty
    /// treasuries radicalise the population.
    pub fn uprising_risk(&self, bankruptcy_ticks: Option<u32>) -> f32 {
        if !matches!(
            self.state.governance,
            GovernanceType::CoreTerritory | GovernanceType::VassalTributary
        ) {
            return 0.0;
        }

        // Base risk: high grievance + low loyalty = combustible combination
        let base = self.state.grievance * (1.0 - self.state.loyalty);

        // Enlightenment gives the population vocabulary, organisation, and
        // historical examples — they know a revolution is possible
        let enlightenment_factor = 1.0 + self.state.enlightenment * 0.6;

        // Garrison suppresses active unrest
        let suppression = (self.state.garrison as f32 * 0.04).min(0.5);

        // Bankruptcy of the controlling faction exponentially amplifies unrest:
        // unpaid garrison, absent administrators, seized grain stores
        let bankruptcy_factor = match bankruptcy_ticks {
            None => 1.0,
            Some(t) => (1.0 + t as f32 / 25.0).powi(2).min(5.0),
        };

        ((base * enlightenment_factor * bankruptcy_factor) - suppression).clamp(0.0, 1.0)
    }
}
