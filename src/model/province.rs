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

impl GovernanceType {
    /// Priority for war territory transfer: lowest value = easiest to seize first.
    /// Frontier provinces are never transferred (u8::MAX).
    pub fn transfer_priority(self) -> u8 {
        match self {
            GovernanceType::TradingPost      => 0,
            GovernanceType::CompanyTerritory => 1,
            GovernanceType::CharterColony    => 2,
            GovernanceType::CrownColony      => 3,
            GovernanceType::VassalTributary  => 4,
            GovernanceType::CoreTerritory    => 5,
            GovernanceType::Frontier         => u8::MAX,
        }
    }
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

/// A named settlement in a province — ETW-style: pre-seeded at campaign
/// start, some already working a trade, the rest waiting for enough
/// population to develop them. The first town is the provincial capital.
/// What a developed port town specialises in — the ETW triad.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PortKind {
    /// Commercial harbour: carries a trade good and gives the proper
    /// harbour rate on sea routes.
    Trading,
    /// Fishing port: produces food (grain-equivalent) into the market,
    /// feeding the region.
    Fishery,
    /// Naval shipyard: no trade good; grows naval manpower and — once the
    /// fleet layer lands — builds warships.
    Shipyard,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Town {
    pub name: String,
    /// The town's working trade; None = undeveloped (or a shipyard).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub production: Option<ResourceProduction>,
    /// Port towns anchor the province's sea-trade connection — a developed
    /// port is a proper harbour, an undeveloped one a rough anchorage that
    /// costs more to ship through. Coastal provinces can have several.
    #[serde(default)]
    pub is_port: bool,
    /// Specialisation chosen when a port town develops.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port_kind: Option<PortKind>,
    /// Where the town is, as [latitude, longitude] in degrees.
    ///
    /// Filled in from data/map/towns.toml, which mapgen derives — see
    /// docs/MAP.md. `None` only when the map has not been generated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<[f64; 2]>,
}

impl Town {
    /// Developed = working a trade, or operating as a shipyard.
    pub fn is_developed(&self) -> bool {
        self.production.is_some() || self.port_kind == Some(PortKind::Shipyard)
    }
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
    /// Wartime military occupier, if an enemy army holds the province.
    /// Cleared at peace: the province is either transferred or restored.
    #[serde(default)]
    pub occupier: Option<FactionId>,
    pub governance: GovernanceType,
    /// Population in thousands of people.
    pub population: u32,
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
    /// Named towns, capital first. Developed towns carry the production.
    pub towns: Vec<Town>,
    pub has_coastline: bool,
    pub has_port: bool,
    pub sea_zone_access: Vec<SeaZoneId>,
    pub emerging_nations: Vec<EmergingNation>,
    pub state: ProvinceState,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;
    use crate::model::religion::Faith;

    fn make_province(loyalty: f32, grievance: f32, garrison: u32) -> Province {
        Province {
            id: ProvinceId("test".into()),
            name: "Test Province".into(),
            subregion: "Test".into(),
            terrain: Terrain::Plains,
            climate: Climate::Temperate,
            towns: vec![],
            has_coastline: false,
            has_port: false,
            sea_zone_access: vec![],
            emerging_nations: vec![],
            state: ProvinceState {
                controller: None,
                occupier: None,
                governance: GovernanceType::CoreTerritory,
                population: 1000,
                development: Tier::new(3),
                loyalty,
                grievance,
                enlightenment: 0.0,
                garrison,
                fortification_level: 0,
                dominant_faith: Faith::Catholic,
                religious_tension: 0.0,
            },
        }
    }

    #[test]
    fn no_risk_when_loyal_and_content() {
        let p = make_province(0.9, 0.05, 0);
        assert!(p.uprising_risk(None) < 0.01);
    }

    #[test]
    fn high_risk_when_aggrieved_and_disloyal() {
        let p = make_province(0.1, 0.9, 0);
        let risk = p.uprising_risk(None);
        assert!(risk > 0.5, "expected high risk, got {}", risk);
    }

    #[test]
    fn garrison_suppresses_risk() {
        let no_garrison = make_province(0.2, 0.8, 0);
        let garrisoned = make_province(0.2, 0.8, 12);
        assert!(garrisoned.uprising_risk(None) < no_garrison.uprising_risk(None));
    }

    #[test]
    fn bankruptcy_amplifies_risk() {
        let solvent = make_province(0.3, 0.5, 0);
        let risk_solvent = solvent.uprising_risk(None);
        let risk_bankrupt = solvent.uprising_risk(Some(40)); // 10 years bankrupt
        assert!(risk_bankrupt > risk_solvent, "bankruptcy should amplify risk");
    }

    #[test]
    fn colonies_return_zero_risk() {
        let mut p = make_province(0.1, 0.9, 0);
        p.state.governance = GovernanceType::CrownColony;
        assert_eq!(p.uprising_risk(None), 0.0);
    }

    #[test]
    fn risk_clamped_to_one() {
        // Extreme conditions — risk must not exceed 1.0
        let p = make_province(0.0, 1.0, 0);
        assert!(p.uprising_risk(Some(200)) <= 1.0);
    }

    #[test]
    fn transfer_priority_ordering() {
        // Periphery (trading posts, company land) should yield before core territory
        assert!(
            GovernanceType::TradingPost.transfer_priority()
                < GovernanceType::CoreTerritory.transfer_priority()
        );
        assert!(
            GovernanceType::CharterColony.transfer_priority()
                < GovernanceType::CoreTerritory.transfer_priority()
        );
        // Frontier provinces are never transferred
        assert_eq!(GovernanceType::Frontier.transfer_priority(), u8::MAX);
    }

    #[test]
    fn enlightenment_raises_risk() {
        let mut low = make_province(0.2, 0.6, 0);
        let mut high = make_province(0.2, 0.6, 0);
        high.state.enlightenment = 0.8;
        assert!(
            high.uprising_risk(None) > low.uprising_risk(None),
            "enlightenment should raise uprising risk"
        );
        // suppress the unused-mut warning in test
        low.state.enlightenment = 0.0;
    }

    #[test]
    fn tiers_accept_one_to_five() {
        for v in 1..=5 {
            assert_eq!(Tier::new(v).as_f32(), v as f32);
        }
    }

    #[test]
    #[should_panic(expected = "Tier must be")]
    fn tier_zero_is_rejected() {
        Tier::new(0);
    }

    #[test]
    #[should_panic(expected = "Tier must be")]
    fn tier_six_is_rejected() {
        Tier::new(6);
    }

    #[test]
    fn population_index_is_a_bounded_rising_scale() {
        let index = |thousands| {
            let mut p = make_province(0.5, 0.5, 0);
            p.state.population = thousands;
            p.population_index()
        };
        assert_eq!(index(0), 0.5, "floor");
        assert!((index(100) - 1.0).abs() < 1e-6, "100k is the unit");
        assert_eq!(index(30_000), 10.0, "ceiling");
        assert!(index(1_000) < index(2_000) && index(2_000) < 2.0 * index(1_000), "diminishing");
    }

    #[test]
    fn only_overseas_rule_is_colonial() {
        use GovernanceType::*;
        for (governance, colonial) in [
            (CrownColony, true),
            (CharterColony, true),
            (CompanyTerritory, true),
            (CoreTerritory, false),
            (TradingPost, false),
            (VassalTributary, false),
            (Frontier, false),
        ] {
            let mut p = make_province(0.5, 0.5, 0);
            p.state.governance = governance;
            assert_eq!(p.is_colonial(), colonial, "{governance:?}");
        }
    }

    #[test]
    fn vassals_can_rise_but_ungoverned_land_cannot() {
        let mut p = make_province(0.1, 0.9, 0);
        p.state.governance = GovernanceType::VassalTributary;
        assert!(p.uprising_risk(None) > 0.5);
        p.state.governance = GovernanceType::Frontier;
        assert_eq!(p.uprising_risk(None), 0.0);
    }

    #[test]
    fn independence_needs_disloyalty_whatever_the_grievance() {
        let mut p = make_province(1.0, 1.0, 0);
        p.state.enlightenment = 1.0;
        assert_eq!(p.independence_risk(), 0.0, "perfect loyalty holds");
        p.state.loyalty = 0.0;
        assert!((p.independence_risk() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn grievance_outweighs_enlightenment_in_independence() {
        let mut aggrieved = make_province(0.2, 0.8, 0);
        aggrieved.state.enlightenment = 0.0;
        let mut enlightened = make_province(0.2, 0.0, 0);
        enlightened.state.enlightenment = 0.8;
        assert!(aggrieved.independence_risk() > enlightened.independence_risk());
        assert!(enlightened.independence_risk() > 0.0);
    }

    #[test]
    fn tax_follows_development_and_loyalty() {
        let p = make_province(0.5, 0.0, 0); // development 3
        assert_eq!(p.base_tax(), 7.5);
        assert_eq!(make_province(0.0, 0.0, 0).base_tax(), 0.0, "the disloyal do not pay");
    }

    #[test]
    fn a_town_is_developed_by_a_trade_or_a_shipyard() {
        assert!(!a_town("Hamlet", None).is_developed());
        assert!(a_town("Mill", Some(TradeGood::Textiles)).is_developed());
        assert!(a_port("Yard", Some(PortKind::Shipyard)).is_developed());
        assert!(!a_port("Cove", None).is_developed());
    }

    #[test]
    fn undeveloped_slots_are_found_in_order_and_by_kind() {
        let mut p = make_province(0.5, 0.0, 0);
        p.towns = vec![
            a_town("Capital", Some(TradeGood::Grain)),
            a_town("Inland", None),
            a_port("Harbour", None),
        ];
        assert_eq!(p.undeveloped_town_index(), Some(1));
        assert_eq!(p.undeveloped_port_index(), Some(2));
        assert_eq!(p.developed_town_count(), 1);
        assert!(!p.has_active_port());

        p.towns[1] = a_town("Inland", Some(TradeGood::Furs));
        p.towns[2] = a_port("Harbour", Some(PortKind::Shipyard));
        assert_eq!(p.undeveloped_town_index(), None);
        assert_eq!(p.undeveloped_port_index(), None);
        assert!(p.has_active_port());
        assert_eq!(p.shipyard_count(), 1);
    }

    #[test]
    fn production_comes_from_every_developed_town() {
        let mut p = make_province(0.5, 0.0, 0);
        p.towns = vec![
            a_town("A", Some(TradeGood::Grain)),
            a_town("B", None),
            a_town("C", Some(TradeGood::Silk)),
        ];
        assert_eq!(p.productions().count(), 2);
        assert!(p.produces(TradeGood::Silk) && !p.produces(TradeGood::Tea));
    }
}

impl Province {
    /// True if `id` is the current controller of this province.
    pub fn is_controlled_by(&self, id: &FactionId) -> bool {
        self.state.controller.as_ref() == Some(id)
    }

    /// Active productions: every developed town's trade.
    pub fn productions(&self) -> impl Iterator<Item = &ResourceProduction> {
        self.towns.iter().filter_map(|t| t.production.as_ref())
    }

    pub fn productions_mut(&mut self) -> impl Iterator<Item = &mut ResourceProduction> {
        self.towns.iter_mut().filter_map(|t| t.production.as_mut())
    }

    pub fn developed_town_count(&self) -> usize {
        self.towns.iter().filter(|t| t.is_developed()).count()
    }

    pub fn produces(&self, good: TradeGood) -> bool {
        self.productions().any(|r| r.good == good)
    }

    /// Index of the next undeveloped town, if any. Prefers land towns; use
    /// `undeveloped_port_index` to target a port slot.
    pub fn undeveloped_town_index(&self) -> Option<usize> {
        self.towns.iter().position(|t| !t.is_developed())
    }

    /// Index of the next undeveloped port town, if any.
    pub fn undeveloped_port_index(&self) -> Option<usize> {
        self.towns.iter().position(|t| t.is_port && !t.is_developed())
    }

    /// A developed port town: a proper working harbour.
    pub fn has_active_port(&self) -> bool {
        self.towns.iter().any(|t| t.is_port && t.is_developed())
    }

    /// Number of working shipyards (naval construction capacity).
    pub fn shipyard_count(&self) -> usize {
        self.towns
            .iter()
            .filter(|t| t.port_kind == Some(PortKind::Shipyard))
            .count()
    }

    /// Population expressed on the classic 1–10 index scale used by the
    /// simulation formulas. Population is stored in thousands; the power
    /// curve keeps small provinces near the old tier values while letting
    /// the great Asian provinces weigh what they truly weighed.
    pub fn population_index(&self) -> f32 {
        (self.state.population as f32 / 100.0).powf(0.45).clamp(0.5, 10.0)
    }

    /// Base tax income in gold per season (before modifiers).
    pub fn base_tax(&self) -> f32 {
        self.state.development.as_f32() * 5.0 * self.state.loyalty
    }

    /// Effective production multiplier accounting for population and development.
    pub fn production_multiplier(&self) -> f32 {
        (self.population_index() * self.state.development.as_f32()) / 25.0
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
