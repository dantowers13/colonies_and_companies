//! The economic tick: production → price-seeking trade flow → regional
//! prices → state revenue.
//!
//! Markets are subregions. Each producing province ships its output to the
//! market where it fetches the best price *net of transport* along the route
//! network (sea legs far cheaper than land — see `trade_routes`). Regional
//! prices then respond to what was actually delivered versus local demand,
//! so gluts depress ports and scarcity draws imports: the triangular trade,
//! Baltic grain, and the Canton run should all emerge from the flow rule
//! rather than being scripted.

use crate::model::economy::{FinancialReport, TradeFlow, TradeGood};
use crate::model::faction::FactionId;
use crate::model::province::{Province, ProvinceId};
use crate::simulation::trade_routes::{TradeRoutes, UNREACHABLE};
use crate::simulation::turn::TickResult;
use crate::GameState;
use rand::rngs::SmallRng;
use std::collections::BTreeMap;

/// Fraction of a good's base price paid per unit of route distance.
const TRANSPORT_RATE: f32 = 0.04;
/// The state's cut of merchant export profits.
const TRADE_PROFIT_SHARE: f32 = 0.06;

/// Run the full economic tick.
pub fn tick(state: &mut GameState, result: &mut TickResult, _rng: &mut SmallRng) {
    let season_mod = state.date.season.production_modifier();

    let routes = TradeRoutes::build(&state.provinces, &state.sea_zones, &state.adjacency);

    // 1. Production per province per good.
    let production = compute_production(state, season_mod);

    // 2. Demand per region per good, from population/development/plantations.
    let demand = compute_demand(&state.provinces);

    // 3. Price-seeking flow: every producer ships to the best net-price market.
    let (flows, delivered) = resolve_trade_flows(state, &production, &routes);

    // 4. Regional prices respond to delivered supply vs. demand.
    update_prices(state, &demand, &delivered);

    // 5. State revenue from taxes, customs, and trade profit.
    let havens = crate::model::faction::haven_states(&state.provinces);
    let reports = compute_revenues(state, &flows, &havens);
    apply_finances(state, &reports);
    apply_haven_prosperity(state, &havens);

    // 6. Human cost of the trade in enslaved people accrues in destinations.
    apply_slave_trade_consequences(state, &flows);

    state.market.last_tick_flows = flows;
    result.log(format!("  Trade tick complete. {} producing provinces.", production.len()));
}

// ── Production ────────────────────────────────────────────────────────────────

type ProductionMap = BTreeMap<ProvinceId, BTreeMap<TradeGood, f32>>;

fn compute_production(state: &GameState, season_mod: f32) -> ProductionMap {
    let mut map = ProductionMap::new();
    for (id, province) in &state.provinces {
        if province.state.controller.is_none() {
            continue; // Frontier — no organised production
        }
        if province.state.occupier.is_some() {
            continue; // Occupied — production requisitioned/disrupted
        }
        let mut goods = BTreeMap::new();
        let base_mult = province.production_multiplier() * season_mod;
        for res in &province.resources {
            let output = res.output.as_f32() * base_mult;
            goods.insert(res.good, output);
        }
        if !goods.is_empty() {
            map.insert(id.clone(), goods);
        }
    }
    map
}

// ── Demand ────────────────────────────────────────────────────────────────────

/// Demand index per (region, good), derived from the provinces in the region.
fn compute_demand(
    provinces: &BTreeMap<ProvinceId, Province>,
) -> BTreeMap<String, BTreeMap<TradeGood, f32>> {
    // Region aggregates.
    struct Agg {
        population: f32,
        development: f32,
        ports: f32,
        /// Plantation-economy scale: output of cash crops in colonial provinces.
        plantations: f32,
    }
    let mut aggs: BTreeMap<String, Agg> = BTreeMap::new();

    for p in provinces.values() {
        let agg = aggs.entry(p.subregion.clone()).or_insert(Agg {
            population: 0.0,
            development: 0.0,
            ports: 0.0,
            plantations: 0.0,
        });
        agg.population += p.state.population.as_f32();
        agg.development += p.state.development.as_f32();
        if p.has_port {
            agg.ports += 1.0;
        }
        if p.is_colonial() {
            agg.plantations += p
                .resources
                .iter()
                .filter(|r| {
                    matches!(r.good, TradeGood::Sugar | TradeGood::Tobacco | TradeGood::Cotton)
                })
                .map(|r| r.output.as_f32())
                .sum::<f32>();
        }
    }

    aggs.into_iter()
        .map(|(region, a)| {
            let mut d = BTreeMap::new();
            for &good in TradeGood::all() {
                let demand = match good {
                    TradeGood::Grain => a.population * 0.8,
                    TradeGood::Textiles => a.population * 0.3 + a.development * 0.3,
                    TradeGood::Sugar | TradeGood::Tobacco | TradeGood::TeaAndCoffee => {
                        a.development * 0.35
                    }
                    TradeGood::Silk
                    | TradeGood::Spices
                    | TradeGood::PorcelainAndLuxuryGoods
                    | TradeGood::PreciousMetals => a.development * 0.25,
                    TradeGood::TimberAndNavalStores => a.development * 0.2 + a.ports * 0.8,
                    TradeGood::Furs => a.development * 0.2,
                    TradeGood::IronAndArmaments => a.development * 0.3,
                    TradeGood::Cotton => a.development * 0.3,
                    // Demand for enslaved labour comes from plantation
                    // economies — this is what routes the middle passage
                    // toward the Caribbean and Brazil.
                    TradeGood::EnslavedPeople => a.plantations * 0.6,
                };
                d.insert(good, demand);
            }
            (region, d)
        })
        .collect()
}

// ── Trade flow resolution ─────────────────────────────────────────────────────

type DeliveredMap = BTreeMap<String, BTreeMap<TradeGood, f32>>;

fn resolve_trade_flows(
    state: &GameState,
    production: &ProductionMap,
    routes: &TradeRoutes,
) -> (Vec<TradeFlow>, DeliveredMap) {
    let mut flows = Vec::new();
    let mut delivered: DeliveredMap = BTreeMap::new();

    for (origin_id, goods) in production {
        let Some(origin) = state.provinces.get(origin_id) else { continue };
        let origin_region = origin.subregion.as_str();

        for (&good, &volume) in goods {
            let base = state.market.base_price_of(good);
            let freight = base * TRANSPORT_RATE;

            // Best destination by price net of transport (own region included
            // at distance 0).
            let mut best: Option<(&str, f32)> = None;
            for region in routes.regions() {
                let dist = routes.distance(origin_region, region);
                if dist >= UNREACHABLE {
                    continue;
                }
                let net = state.market.regional_price(region, good) - freight * dist;
                if best.map_or(true, |(_, b)| net > b) {
                    best = Some((region, net));
                }
            }
            let Some((dest_region, net_price)) = best else { continue };
            let net_price = net_price.max(base * 0.1); // distress sale floor

            // Smuggling: prohibitive tariffs push trade into unofficial channels.
            let is_smuggled = {
                let owner = origin.state.controller.as_ref();
                owner.and_then(|fid| state.factions.get(fid)).map_or(false, |f| {
                    f.trade_policies
                        .get(&good)
                        .map_or(false, |pol| pol.import_tariff > 0.25)
                })
            };

            flows.push(TradeFlow {
                good,
                origin: origin_id.0.clone(),
                destination: dest_region.to_string(),
                volume,
                value: volume * net_price,
                is_smuggled,
            });
            *delivered
                .entry(dest_region.to_string())
                .or_default()
                .entry(good)
                .or_insert(0.0) += volume;
        }
    }

    (flows, delivered)
}

// ── Price updates ─────────────────────────────────────────────────────────────

fn update_prices(
    state: &mut GameState,
    demand: &BTreeMap<String, BTreeMap<TradeGood, f32>>,
    delivered: &DeliveredMap,
) {
    // Base prices are needed inside the loop; collect once.
    let base_prices: BTreeMap<TradeGood, f32> = state
        .market
        .prices
        .iter()
        .map(|(&g, p)| (g, p.base_price))
        .collect();

    for (region, region_demand) in demand {
        let market = state.market.regions.entry(region.clone()).or_default();
        let empty = BTreeMap::new();
        let region_delivered = delivered.get(region).unwrap_or(&empty);

        for &good in TradeGood::all() {
            let base = base_prices.get(&good).copied().unwrap_or(1.0);
            let d = region_demand.get(&good).copied().unwrap_or(0.0);
            let s = region_delivered.get(&good).copied().unwrap_or(0.0);

            // Scarcity ratio, damped by sqrt so prices move but don't explode.
            let ratio = ((d + 0.1) / (s + 0.1)).clamp(0.25, 4.0);
            let target = base * ratio.sqrt();

            let price = market.prices.entry(good).or_insert(base);
            *price += (target - *price) * 0.15;
            *price = price.clamp(base * 0.3, base * 5.0);
        }

        market.demand = region_demand.clone();
        market.delivered = region_delivered.clone();
    }

    // World display price: mean of regional prices.
    let regions = &state.market.regions;
    let n = regions.len().max(1) as f32;
    let mut means: BTreeMap<TradeGood, f32> = BTreeMap::new();
    for market in regions.values() {
        for (&good, &price) in &market.prices {
            *means.entry(good).or_insert(0.0) += price / n;
        }
    }
    for (good, entry) in state.market.prices.iter_mut() {
        if let Some(&mean) = means.get(good) {
            entry.price = mean;
        }
    }
}

// ── Revenue ───────────────────────────────────────────────────────────────────

fn compute_revenues(
    state: &GameState,
    flows: &[TradeFlow],
    havens: &std::collections::BTreeSet<FactionId>,
) -> BTreeMap<FactionId, FinancialReport> {
    let mut reports: BTreeMap<FactionId, FinancialReport> = BTreeMap::new();

    // Tax revenue from provinces (enemy-occupied provinces yield nothing)
    for province in state.provinces.values() {
        if let Some(owner) = &province.state.controller {
            if province.state.occupier.is_some() {
                continue;
            }
            let report = reports.entry(owner.clone()).or_default();
            report.tax_revenue += province.base_tax();
        }
    }

    // Customs and trade profit from flows, credited to the exporter's state.
    for flow in flows {
        let Some(province) = state
            .provinces
            .iter()
            .find(|(id, _)| id.0 == flow.origin)
            .map(|(_, p)| p)
        else {
            continue;
        };
        let Some(owner) = &province.state.controller else { continue };
        let report = reports.entry(owner.clone()).or_default();

        if !flow.is_smuggled {
            let tariff = state
                .factions
                .get(owner)
                .and_then(|f| f.trade_policies.get(&flow.good))
                .map(|p| p.import_tariff)
                .unwrap_or(0.05);
            report.customs_revenue += flow.value * tariff;
        }
        // Merchants pay their share whether or not the cargo cleared customs —
        // smuggled goods still enrich the port cities, at a reduced state cut.
        let mut share = if flow.is_smuggled { TRADE_PROFIT_SHARE * 0.3 } else { TRADE_PROFIT_SHARE };
        // Neutral-flag premium: haven micro-states carry cargo no belligerent
        // flag can, and bank the proceeds.
        if havens.contains(owner) {
            share *= 2.5;
        }
        report.trade_profit += flow.value * share;
    }

    // Military and admin expenditure (simplified: 1.5 gold per regiment per tick)
    for army in &state.armies {
        let report = reports.entry(army.owner.clone()).or_default();
        report.military_expenditure += army.regiments.len() as f32 * 1.5;
    }

    reports
}

fn apply_finances(state: &mut GameState, reports: &BTreeMap<FactionId, FinancialReport>) {
    for (fid, faction) in state.factions.iter_mut() {
        if let Some(report) = reports.get(fid) {
            faction.treasury += report.net_income();
        }
        // Debt interest
        faction.debt *= 1.0 + faction.debt_interest_rate() / 4.0;
        // Bankruptcy check
        if faction.treasury < -500.0 && faction.debt > 1000.0 {
            faction.is_bankrupt = true;
        }
        if faction.is_bankrupt && faction.treasury > 0.0 {
            faction.is_bankrupt = false; // recovered
        }
    }
}

// ── Haven prosperity ──────────────────────────────────────────────────────────

/// Neutral wealth trickles down: haven micro-states are prosperous, contented
/// places — banking centres don't storm their own counting houses. Keeps the
/// map's smallest states from revolving-door revolutions.
fn apply_haven_prosperity(
    state: &mut GameState,
    havens: &std::collections::BTreeSet<FactionId>,
) {
    for fid in havens {
        if let Some(f) = state.factions.get_mut(fid) {
            if f.stability < 0.75 {
                f.stability = (f.stability + 0.004).min(0.75);
            }
        }
    }
    for p in state.provinces.values_mut() {
        let Some(owner) = &p.state.controller else { continue };
        if havens.contains(owner) {
            p.state.loyalty = (p.state.loyalty + 0.003).min(0.9);
            p.state.grievance = (p.state.grievance - 0.002).max(0.0);
        }
    }
}

// ── Slave trade consequences ──────────────────────────────────────────────────

/// The trade in enslaved people leaves its mark where they are taken: rising
/// grievance in destination plantation provinces — the demographic pressure
/// behind eventual revolt (Saint-Domingue above all).
fn apply_slave_trade_consequences(state: &mut GameState, flows: &[TradeFlow]) {
    let mut inflow_by_region: BTreeMap<&str, f32> = BTreeMap::new();
    for flow in flows {
        if flow.good == TradeGood::EnslavedPeople {
            *inflow_by_region.entry(flow.destination.as_str()).or_insert(0.0) += flow.volume;
        }
    }
    if inflow_by_region.is_empty() {
        return;
    }
    let inflow_by_region: BTreeMap<String, f32> = inflow_by_region
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();

    for p in state.provinces.values_mut() {
        if !p.is_colonial() {
            continue;
        }
        if let Some(&volume) = inflow_by_region.get(p.subregion.as_str()) {
            p.state.grievance = (p.state.grievance + volume * 0.0004).min(1.0);
        }
    }
}
