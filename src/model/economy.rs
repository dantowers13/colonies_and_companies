use crate::data::loader::WorldData;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

// ── Trade goods ───────────────────────────────────────────────────────────────

/// The 14 canonical trade goods of the simulation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TradeGood {
    Sugar,
    Tobacco,
    Cotton,
    Silk,
    Spices,
    Tea,
    Coffee,
    PreciousMetals,
    /// Manufactured cloth and textiles.
    Textiles,
    Grain,
    TimberAndNavalStores,
    Furs,
    /// Modelled as a trade good with unique stability consequences.
    EnslavedPeople,
    IronAndArmaments,
    PorcelainAndLuxuryGoods,
}

impl TradeGood {
    pub fn all() -> &'static [TradeGood] {
        use TradeGood::*;
        &[
            Sugar, Tobacco, Cotton, Silk, Spices, Tea, Coffee, PreciousMetals,
            Textiles, Grain, TimberAndNavalStores, Furs, EnslavedPeople,
            IronAndArmaments, PorcelainAndLuxuryGoods,
        ]
    }

    pub fn display_name(self) -> &'static str {
        use TradeGood::*;
        match self {
            Sugar => "Sugar",
            Tobacco => "Tobacco",
            Cotton => "Cotton",
            Silk => "Silk",
            Spices => "Spices",
            Tea => "Tea",
            Coffee => "Coffee",
            PreciousMetals => "Precious Metals",
            Textiles => "Textiles (Manufactured)",
            Grain => "Grain",
            TimberAndNavalStores => "Timber & Naval Stores",
            Furs => "Furs",
            EnslavedPeople => "Enslaved People",
            IronAndArmaments => "Iron & Armaments",
            PorcelainAndLuxuryGoods => "Porcelain & Luxury Goods",
        }
    }

    /// Does trade in this good generate loyalty penalties in destination provinces?
    pub fn causes_stability_penalty(self) -> bool {
        self == TradeGood::EnslavedPeople
    }
}

// ── Market prices ─────────────────────────────────────────────────────────────

/// A snapshot of market conditions for one trade good.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoodPrice {
    pub good: TradeGood,
    /// Current world price in gold units.
    pub price: f32,
    /// Base price; market fluctuates around this.
    pub base_price: f32,
    /// 0 = perfectly free market, 1 = completely state-controlled.
    pub market_restriction: f32,
    /// Luxuries have more volatile prices (from the good definition).
    #[serde(default)]
    pub is_luxury: bool,
}

impl GoodPrice {
    pub fn price_ratio(&self) -> f32 {
        self.price / self.base_price
    }
}

// ── Trade flows ───────────────────────────────────────────────────────────────

/// A resolved trade connection between two points for a given good.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TradeFlow {
    pub good: TradeGood,
    /// Province or zone where the good originates.
    pub origin: String,
    /// Province or zone where the good is consumed / taxed.
    pub destination: String,
    /// Volume of goods shipped this tick.
    pub volume: f32,
    /// Gold value transferred (after tariffs).
    pub value: f32,
    /// Whether this flow bypasses official channels.
    pub is_smuggled: bool,
}

// ── Policy levers ─────────────────────────────────────────────────────────────

/// Player-controllable policies that redirect trade flows.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TradePolicy {
    /// Tariff rate 0.0–1.0 applied to imports of this good.
    pub import_tariff: f32,
    /// Whether a Navigation Act forces goods through home ports.
    pub navigation_act: bool,
    /// Whether manufacturing of this good in colonies is banned.
    pub manufacturing_ban: bool,
    /// Whether a monopoly charter is in force for this good.
    pub monopoly_charter: bool,
    /// Embargo against a specific faction.
    pub embargoed_factions: Vec<crate::model::faction::FactionId>,
}

impl Default for TradePolicy {
    fn default() -> Self {
        TradePolicy {
            import_tariff: 0.05,
            navigation_act: false,
            manufacturing_ban: false,
            monopoly_charter: false,
            embargoed_factions: Vec::new(),
        }
    }
}

// ── Regional markets ──────────────────────────────────────────────────────────

/// Market state for one region (subregion): local prices that respond to
/// what was actually delivered there versus local demand.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RegionalMarket {
    pub prices: BTreeMap<TradeGood, f32>,
    /// Demand index last tick (for display / AI reasoning).
    pub demand: BTreeMap<TradeGood, f32>,
    /// Goods delivered here last tick.
    pub delivered: BTreeMap<TradeGood, f32>,
    /// Grain available vs. population need (1.0 = exactly fed). Drives
    /// population growth, famine, and town founding.
    #[serde(default)]
    pub food_security: f32,
}

// ── Global market ─────────────────────────────────────────────────────────────

/// World-market state: world-average prices for display, per-region markets
/// beneath, and recent flow history.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GlobalMarket {
    /// World-average prices (volume-agnostic mean over regions) — used for
    /// display and as the fallback when a region has no local price yet.
    pub prices: BTreeMap<TradeGood, GoodPrice>,
    /// Per-region markets, keyed by subregion name.
    #[serde(default)]
    pub regions: BTreeMap<String, RegionalMarket>,
    /// Per-good demand calibration, fixed at campaign start so that initial
    /// global demand matches initial global production. Anchoring it once —
    /// rather than re-normalising every tick — is what lets later
    /// overproduction genuinely glut the market (and scarcity genuinely bite).
    #[serde(default)]
    pub demand_scale: BTreeMap<TradeGood, f32>,
    /// Flows resolved last tick (for display / AI reasoning).
    pub last_tick_flows: Vec<TradeFlow>,
}

impl GlobalMarket {
    pub fn from_world(world: &WorldData) -> Self {
        let prices = world
            .goods
            .iter()
            .map(|(good, def)| {
                (
                    *good,
                    GoodPrice {
                        good: *good,
                        price: def.base_price,
                        base_price: def.base_price,
                        market_restriction: 0.0,
                        is_luxury: def.is_luxury,
                    },
                )
            })
            .collect();
        GlobalMarket {
            prices,
            regions: BTreeMap::new(),
            demand_scale: BTreeMap::new(),
            last_tick_flows: Vec::new(),
        }
    }

    pub fn price_of(&self, good: TradeGood) -> f32 {
        self.prices.get(&good).map(|p| p.price).unwrap_or(1.0)
    }

    pub fn base_price_of(&self, good: TradeGood) -> f32 {
        self.prices.get(&good).map(|p| p.base_price).unwrap_or(1.0)
    }

    /// Local price of a good in a region, falling back to the world price.
    pub fn regional_price(&self, region: &str, good: TradeGood) -> f32 {
        self.regions
            .get(region)
            .and_then(|r| r.prices.get(&good).copied())
            .unwrap_or_else(|| self.price_of(good))
    }
}

// ── Trade good definition (from data files) ───────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TradeGoodDef {
    pub good: TradeGood,
    pub base_price: f32,
    pub description: String,
    /// Whether this is a luxury (higher price volatility).
    pub is_luxury: bool,
    /// Whether this is a strategic military good.
    pub is_strategic: bool,
}

// ── State finances ────────────────────────────────────────────────────────────

/// Per-faction financial ledger for one tick.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FinancialReport {
    pub tax_revenue: f32,
    pub customs_revenue: f32,
    /// The state's share of merchant trade profits from exports.
    pub trade_profit: f32,
    pub colonial_remittances: f32,
    pub military_expenditure: f32,
    pub naval_expenditure: f32,
    pub administration_expenditure: f32,
    pub debt_service: f32,
}

impl FinancialReport {
    pub fn net_income(&self) -> f32 {
        self.tax_revenue + self.customs_revenue + self.trade_profit + self.colonial_remittances
            - self.military_expenditure
            - self.naval_expenditure
            - self.administration_expenditure
            - self.debt_service
    }
}
