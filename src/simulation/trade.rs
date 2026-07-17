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
/// Share of every region's demand met by untracked local/subsistence
/// production. A region long-distance trade never reaches shows a real
/// scarcity premium (~1.7× base), not a runaway ceiling price.
const SUBSISTENCE_SHARE: f32 = 0.4;
/// The state's cut of merchant export profits.
const TRADE_PROFIT_SHARE: f32 = 0.06;

/// Run the full economic tick.
pub fn tick(state: &mut GameState, result: &mut TickResult, rng: &mut SmallRng) {
    let season = state.date.season;
    let season_mod = season.production_modifier();

    let routes = TradeRoutes::build(&state.provinces, &state.sea_zones, &state.adjacency);

    // 1. Production per province per good.
    let production = compute_production(state, season_mod);

    // 2. Demand per region per good, from population/development/plantations,
    //    shifted by season and by the spread of consumer culture — calibrated
    //    against production ONCE at campaign start, so that later booms can
    //    glut the market and scarcity can genuinely bite.
    let mut demand = compute_demand(&state.provinces, season);
    let world_enlightenment = {
        let n = state.provinces.len().max(1) as f32;
        state.provinces.values().map(|p| p.state.enlightenment).sum::<f32>() / n
    };
    if state.market.demand_scale.is_empty() {
        anchor_demand_scale(&mut state.market, &demand, &production);
    }
    apply_demand_scale(&mut demand, &state.market.demand_scale, world_enlightenment);

    // 3. Price-seeking flow: every producer ships to the best net-price
    //    markets that actually want the good.
    let (flows, delivered) = resolve_trade_flows(state, &production, &demand, &routes);

    // 4. Regional prices respond to delivered supply vs. demand.
    update_prices(state, &demand, &delivered);

    // 4b. Food security: grain reaching each region vs. its mouths.
    crate::simulation::population::update_food_security(state, &delivered);

    // 5. State revenue from taxes, customs, and trade profit.
    let havens = crate::model::faction::haven_states(&state.provinces);
    let reports = compute_revenues(state, &flows, &havens);
    apply_finances(state, &reports);
    apply_haven_prosperity(state, &havens);

    // 6. Human cost of the trade in enslaved people accrues in destinations.
    apply_slave_trade_consequences(state, &flows);

    // 7. Supply responds to the prices producers actually realised on their
    //    exports this tick: booms plant, gluts abandon.
    adjust_production_capacity(state, &flows, rng, result);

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
        for res in province.productions() {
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

/// Seasonal demand shifts: the fur market is a winter market, fleets refit in
/// the sailing season, the harvest glut cheapens autumn grain, and the winter
/// social season runs on tea, coffee, and sugar.
fn seasonal_demand_modifier(good: TradeGood, season: crate::simulation::turn::Season) -> f32 {
    use crate::simulation::turn::Season::*;
    match (good, season) {
        (TradeGood::Furs, Winter) => 1.5,
        (TradeGood::Furs, Summer) => 0.7,
        (TradeGood::Grain, Winter) => 1.25,
        (TradeGood::Grain, Autumn) => 0.9,
        (TradeGood::TimberAndNavalStores, Spring | Summer) => 1.25,
        (TradeGood::Tea | TradeGood::Coffee | TradeGood::Sugar, Winter) => 1.15,
        _ => 1.0,
    }
}

/// Consumer culture: as Enlightenment spreads (coffee houses, print, polite
/// society), demand for colonial consumables multiplies. This is what makes
/// tea, coffee, and sugar demand "explode after 1700" — not a scripted date,
/// but the spread of the culture that consumes them.
fn fashion_multiplier(good: TradeGood, region_enlightenment: f32) -> f32 {
    let appetite = match good {
        TradeGood::Tea => 2.5,
        TradeGood::Coffee => 2.5,
        TradeGood::PorcelainAndLuxuryGoods => 1.5,
        TradeGood::Sugar => 1.2,
        TradeGood::Cotton | TradeGood::Textiles => 1.0,
        TradeGood::Tobacco => 0.8,
        _ => 0.0,
    };
    1.0 + region_enlightenment.clamp(0.0, 1.0) * appetite
}

/// Demand index per (region, good), derived from the provinces in the region.
fn compute_demand(
    provinces: &BTreeMap<ProvinceId, Province>,
    season: crate::simulation::turn::Season,
) -> BTreeMap<String, BTreeMap<TradeGood, f32>> {
    // Region aggregates.
    struct Agg {
        population: f32,
        development: f32,
        ports: f32,
        /// Plantation-economy scale: output of cash crops in colonial provinces.
        plantations: f32,
        enlightenment_sum: f32,
        province_count: f32,
    }
    let mut aggs: BTreeMap<String, Agg> = BTreeMap::new();

    for p in provinces.values() {
        let agg = aggs.entry(p.subregion.clone()).or_insert(Agg {
            population: 0.0,
            development: 0.0,
            ports: 0.0,
            plantations: 0.0,
            enlightenment_sum: 0.0,
            province_count: 0.0,
        });
        agg.population += p.population_index();
        agg.development += p.state.development.as_f32();
        agg.enlightenment_sum += p.state.enlightenment;
        agg.province_count += 1.0;
        if p.has_port {
            agg.ports += 1.0;
        }
        if p.is_colonial() {
            agg.plantations += p
                .productions()
                .filter(|r| {
                    matches!(r.good, TradeGood::Sugar | TradeGood::Tobacco | TradeGood::Cotton)
                })
                .map(|r| r.output.as_f32())
                .sum::<f32>();
        }
    }

    aggs.into_iter()
        .map(|(region, a)| {
            let enlightenment = a.enlightenment_sum / a.province_count.max(1.0);
            let mut d = BTreeMap::new();
            for &good in TradeGood::all() {
                let base = match good {
                    TradeGood::Grain => a.population * 0.8,
                    TradeGood::Textiles => a.population * 0.3 + a.development * 0.3,
                    TradeGood::Sugar | TradeGood::Tobacco | TradeGood::Tea | TradeGood::Coffee => {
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
                let demand = base
                    * seasonal_demand_modifier(good, season)
                    * fashion_multiplier(good, enlightenment);
                d.insert(good, demand);
            }
            (region, d)
        })
        .collect()
}

/// How scarce a good should structurally be, as a global demand/supply target.
/// Staples clear the market; colonial consumables run scarcer — and scarcer
/// still as consumer culture spreads, which is the sustained price pressure
/// that pulls plantations, and everything they imply, into existence.
fn target_scarcity(good: TradeGood, world_enlightenment: f32) -> f32 {
    match good {
        TradeGood::Sugar | TradeGood::Tobacco | TradeGood::Tea | TradeGood::Coffee | TradeGood::Cotton => {
            1.15 + world_enlightenment.clamp(0.0, 1.0) * 0.5
        }
        TradeGood::Silk
        | TradeGood::Spices
        | TradeGood::PorcelainAndLuxuryGoods
        | TradeGood::PreciousMetals
        | TradeGood::Furs => 1.1,
        _ => 1.0,
    }
}

/// Fix the per-good demand scale so that, at campaign start, global market
/// demand equals global production ÷ (1 − subsistence share): a balanced
/// opening market. The scale never changes again — from here on demand moves
/// with population, development, and culture, supply with planting and war,
/// and their divergence is the commodity cycle.
fn anchor_demand_scale(
    market: &mut crate::model::economy::GlobalMarket,
    raw_demand: &BTreeMap<String, BTreeMap<TradeGood, f32>>,
    production: &ProductionMap,
) {
    let mut supply_totals: BTreeMap<TradeGood, f32> = BTreeMap::new();
    for goods in production.values() {
        for (&good, &volume) in goods {
            *supply_totals.entry(good).or_insert(0.0) += volume;
        }
    }
    let mut demand_totals: BTreeMap<TradeGood, f32> = BTreeMap::new();
    for region in raw_demand.values() {
        for (&good, &v) in region {
            *demand_totals.entry(good).or_insert(0.0) += v;
        }
    }
    for &good in TradeGood::all() {
        let d = demand_totals.get(&good).copied().unwrap_or(0.0);
        let s = supply_totals.get(&good).copied().unwrap_or(0.0);
        let scale = if d > 0.0 && s > 0.0 {
            s / ((1.0 - SUBSISTENCE_SHARE) * d)
        } else if d > 0.0 {
            0.1 / d // nothing produced anywhere: a vestigial market
        } else {
            1.0
        };
        market.demand_scale.insert(good, scale);
    }
}

/// Apply the anchored scale plus the slowly rising scarcity target for
/// colonial consumables (consumer culture outgrowing supply).
fn apply_demand_scale(
    demand: &mut BTreeMap<String, BTreeMap<TradeGood, f32>>,
    scale: &BTreeMap<TradeGood, f32>,
    world_enlightenment: f32,
) {
    for region in demand.values_mut() {
        for (good, v) in region.iter_mut() {
            let s = scale.get(good).copied().unwrap_or(1.0);
            *v *= s * target_scarcity(*good, world_enlightenment);
        }
    }
}

// ── Trade flow resolution ─────────────────────────────────────────────────────

type DeliveredMap = BTreeMap<String, BTreeMap<TradeGood, f32>>;

fn resolve_trade_flows(
    state: &GameState,
    production: &ProductionMap,
    demand: &BTreeMap<String, BTreeMap<TradeGood, f32>>,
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

            // Merchants diversify: cargo splits across the best few markets,
            // weighted by net price. All-or-nothing shipping to the single
            // top market left every other region starved at ceiling prices.
            let mut destinations: Vec<(&str, f32)> = routes
                .regions()
                .iter()
                .filter_map(|region| {
                    // A region with no appetite for the good is not a market,
                    // however cheap it is to reach.
                    let wants = demand
                        .get(region)
                        .and_then(|d| d.get(&good))
                        .copied()
                        .unwrap_or(0.0);
                    if wants <= 0.01 {
                        return None;
                    }
                    let dist = routes.distance(origin_region, region);
                    if dist >= UNREACHABLE {
                        return None;
                    }
                    let net = state.market.regional_price(region, good) - freight * dist;
                    Some((region.as_str(), net))
                })
                .collect();
            destinations
                .sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
            destinations.truncate(4);
            if destinations.is_empty() {
                continue;
            }
            let total_weight: f32 = destinations
                .iter()
                .map(|(_, net)| net.max(base * 0.05).powi(2))
                .sum();

            // Smuggling: prohibitive tariffs push trade into unofficial channels.
            let is_smuggled = {
                let owner = origin.state.controller.as_ref();
                owner.and_then(|fid| state.factions.get(fid)).map_or(false, |f| {
                    f.trade_policies
                        .get(&good)
                        .map_or(false, |pol| pol.import_tariff > 0.25)
                })
            };

            for (dest_region, net) in destinations {
                let weight = net.max(base * 0.05).powi(2) / total_weight;
                let shipped = volume * weight;
                if shipped <= 0.0 {
                    continue;
                }
                let net_price = net.max(base * 0.1); // distress sale floor
                flows.push(TradeFlow {
                    good,
                    origin: origin_id.0.clone(),
                    destination: dest_region.to_string(),
                    volume: shipped,
                    value: shipped * net_price,
                    is_smuggled,
                });
                *delivered
                    .entry(dest_region.to_string())
                    .or_default()
                    .entry(good)
                    .or_insert(0.0) += shipped;
            }
        }
    }

    (flows, delivered)
}

// ── Price updates ─────────────────────────────────────────────────────────────

/// How strongly a good's price responds to scarcity or glut. Luxuries are
/// speculative and volatile; grain is a staple everyone must buy, so its
/// price is steadier around the base — but nothing is immune to a real crash.
fn price_elasticity(good: TradeGood, is_luxury: bool) -> f32 {
    if good == TradeGood::Grain {
        0.45
    } else if is_luxury {
        0.75
    } else {
        0.6
    }
}

/// Target price for a scarcity ratio (demand/delivered). Wide clamps so a
/// flooded market genuinely crashes and a blockaded one genuinely spikes.
fn price_target(base: f32, ratio: f32, elasticity: f32) -> f32 {
    let ratio = ratio.clamp(0.08, 8.0);
    (base * ratio.powf(elasticity)).clamp(base * 0.15, base * 6.0)
}

fn update_prices(
    state: &mut GameState,
    demand: &BTreeMap<String, BTreeMap<TradeGood, f32>>,
    delivered: &DeliveredMap,
) {
    // Base prices and luxury flags are needed inside the loop; collect once.
    let good_info: BTreeMap<TradeGood, (f32, bool)> = state
        .market
        .prices
        .iter()
        .map(|(&g, p)| (g, (p.base_price, p.is_luxury)))
        .collect();

    for (region, region_demand) in demand {
        let market = state.market.regions.entry(region.clone()).or_default();
        let empty = BTreeMap::new();
        let region_delivered = delivered.get(region).unwrap_or(&empty);

        for &good in TradeGood::all() {
            let (base, is_luxury) = good_info.get(&good).copied().unwrap_or((1.0, false));
            let d = region_demand.get(&good).copied().unwrap_or(0.0);
            let s = region_delivered.get(&good).copied().unwrap_or(0.0);

            // Local subsistence covers part of demand; the market supplies
            // the rest. An unsupplied region shows a scarcity premium, not a
            // runaway ceiling.
            let effective_supply = s + d * SUBSISTENCE_SHARE;
            let ratio = (d + 0.05) / (effective_supply + 0.05);
            let target = price_target(base, ratio, price_elasticity(good, is_luxury));

            let price = market.prices.entry(good).or_insert(base);
            *price += (target - *price) * 0.2;
            *price = price.clamp(base * 0.15, base * 6.0);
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
    // Naval upkeep per vessel
    for fleet in &state.fleets {
        let report = reports.entry(fleet.owner.clone()).or_default();
        report.naval_expenditure +=
            fleet.vessels.len() as f32 * crate::simulation::navy::VESSEL_UPKEEP;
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

// ── Commodity cycles ──────────────────────────────────────────────────────────

/// Supply chases price: sustained high prices draw new planting (a sugar boom
/// clears more Caribbean land), sustained gluts drive abandonment. The signal
/// is the unit price the producer actually realised on this tick's exports —
/// not the local market, which a pure exporter always leaves starved. The
/// lag — slow, probabilistic tier changes against a fast-moving price — is
/// what produces the classic commodity cycle: boom, overplanting, crash.
fn adjust_production_capacity(
    state: &mut GameState,
    flows: &[TradeFlow],
    rng: &mut SmallRng,
    result: &mut TickResult,
) {
    use crate::model::province::Tier;
    use rand::Rng;

    let mut changes: Vec<(ProvinceId, TradeGood, bool)> = Vec::new(); // (province, good, expand)

    // Volume-weighted average realised price per (origin, good) — one signal
    // per producer per tick, however many markets the cargo split across.
    let mut realised: BTreeMap<(&str, TradeGood), (f32, f32)> = BTreeMap::new(); // (value, volume)
    for flow in flows {
        let e = realised.entry((flow.origin.as_str(), flow.good)).or_insert((0.0, 0.0));
        e.0 += flow.value;
        e.1 += flow.volume;
    }

    for ((origin, good), (value, volume)) in realised {
        if volume <= 0.0 {
            continue;
        }
        let pid = ProvinceId(origin.to_string());
        let Some(p) = state.provinces.get(&pid) else { continue };
        if p.state.occupier.is_some() {
            continue;
        }
        let Some(res) = p.productions().find(|r| r.good == good) else { continue };

        let base = state.market.base_price_of(good);
        let unit = (value / volume) / base;

        if unit > 1.35 && res.output.0 < 5 && rng.gen::<f32>() < 0.015 {
            changes.push((pid, good, true));
        } else if unit < 0.55 && res.output.0 > 1 && rng.gen::<f32>() < 0.01 {
            changes.push((pid, good, false));
        }
    }

    for (pid, good, expand) in changes {
        let Some(p) = state.provinces.get_mut(&pid) else { continue };
        let name = p.name.clone();
        if let Some(res) = p.productions_mut().find(|r| r.good == good) {
            if expand {
                res.output = Tier::new((res.output.0 + 1).min(5));
                result.log(format!(
                    "  [BOOM] High prices draw new {} production in {} (output {} → {}).",
                    good.display_name(), name, res.output.0 - 1, res.output.0
                ));
            } else {
                res.output = Tier::new((res.output.0 - 1).max(1));
                result.log(format!(
                    "  [GLUT] Collapsed prices idle {} production in {} (output {} → {}).",
                    good.display_name(), name, res.output.0 + 1, res.output.0
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simulation::turn::Season;

    #[test]
    fn oversupply_crashes_prices_scarcity_spikes_them() {
        let base = 10.0;
        let elasticity = price_elasticity(TradeGood::Sugar, false);
        let glut = price_target(base, 0.1, elasticity);
        let famine = price_target(base, 6.0, elasticity);
        assert!(glut < base * 0.4, "a flooded market must crash: {glut}");
        assert!(famine > base * 2.5, "a starved market must spike: {famine}");
    }

    #[test]
    fn luxuries_swing_harder_than_grain() {
        let base = 10.0;
        let ratio = 3.0;
        let luxury = price_target(base, ratio, price_elasticity(TradeGood::Silk, true));
        let staple = price_target(base, ratio, price_elasticity(TradeGood::Grain, false));
        assert!(
            luxury > staple,
            "same scarcity must move a luxury further than a staple ({luxury} vs {staple})"
        );
    }

    #[test]
    fn coffee_house_culture_multiplies_tea_demand() {
        let sleepy = fashion_multiplier(TradeGood::Tea, 0.05);
        let enlightened = fashion_multiplier(TradeGood::Tea, 0.6);
        assert!(enlightened > 2.0, "high-Enlightenment regions drink deep: {enlightened}");
        assert!(enlightened > sleepy * 2.0);
        // Staples are fashion-proof.
        assert_eq!(fashion_multiplier(TradeGood::Grain, 0.9), 1.0);
    }

    #[test]
    fn fur_demand_is_a_winter_market() {
        let winter = seasonal_demand_modifier(TradeGood::Furs, Season::Winter);
        let summer = seasonal_demand_modifier(TradeGood::Furs, Season::Summer);
        assert!(winter > 1.0 && summer < 1.0 && winter > summer * 2.0);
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
