use crate::model::economy::{FinancialReport, TradeFlow, TradeGood};
use crate::model::faction::FactionId;
use crate::model::province::ProvinceId;
use crate::simulation::turn::TickResult;
use crate::GameState;
use rand::rngs::SmallRng;
use std::collections::BTreeMap;

/// Run the full economic tick: production → market flow → state revenue.
pub fn tick(state: &mut GameState, result: &mut TickResult, _rng: &mut SmallRng) {
    let season_mod = state.date.season.production_modifier();

    // 1. Compute production per province per good.
    let production = compute_production(state, season_mod);

    // 2. Simple automatic market flow: goods flow to highest-price destination.
    let flows = resolve_trade_flows(state, &production);

    // 3. Update market prices based on supply/demand.
    update_prices(state, &production, &flows);

    // 4. Compute state revenues from taxes and customs.
    let reports = compute_revenues(state, &flows);

    // 5. Apply revenues and expenditures.
    apply_finances(state, &reports);

    // 6. Store flows for display.
    state.market.last_tick_flows = flows;

    result.economic_reports = reports;
    result.log(format!("  Trade tick complete. {} goods produced.", production.len()));
}

// ── Production ────────────────────────────────────────────────────────────────

type ProductionMap = BTreeMap<ProvinceId, BTreeMap<TradeGood, f32>>;

fn compute_production(state: &GameState, season_mod: f32) -> ProductionMap {
    let mut map = ProductionMap::new();
    for (id, province) in &state.provinces {
        if province.state.controller.is_none() {
            continue; // Frontier — no organised production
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

// ── Trade flow resolution ─────────────────────────────────────────────────────

fn resolve_trade_flows(state: &GameState, production: &ProductionMap) -> Vec<TradeFlow> {
    let mut flows = Vec::new();

    for (origin_id, goods) in production {
        for (&good, &volume) in goods {
            // Find the best destination: highest price, not embargoed.
            // Simplified: goods "flow" to any connected market, price is uniform.
            let price = state.market.price_of(good);
            let value = volume * price;

            // Check if smuggling applies (tariffs > 25% trigger smuggling)
            let is_smuggled = {
                let owner = state.provinces.get(origin_id).and_then(|p| p.state.controller.as_ref());
                owner.and_then(|fid| state.factions.get(fid)).map_or(false, |f| {
                    f.trade_policies
                        .get(&good)
                        .map_or(false, |pol| pol.import_tariff > 0.25)
                })
            };

            flows.push(TradeFlow {
                good,
                origin: origin_id.0.clone(),
                destination: "world_market".to_string(),
                volume,
                value,
                is_smuggled,
            });

            // Enslaved people trade: apply grievance to origin province
            if good == TradeGood::EnslavedPeople {
                if let Some(p) = state.provinces.get(origin_id) {
                    let _ = p; // grievance applied in colonial tick
                }
            }
        }
    }

    flows
}

// ── Price updates ─────────────────────────────────────────────────────────────

fn update_prices(state: &mut GameState, production: &ProductionMap, _flows: &[TradeFlow]) {
    // Aggregate supply per good
    let mut supply: BTreeMap<TradeGood, f32> = BTreeMap::new();
    for goods in production.values() {
        for (&good, &vol) in goods {
            *supply.entry(good).or_insert(0.0) += vol;
        }
    }

    for (&good, price_entry) in state.market.prices.iter_mut() {
        let s = supply.get(&good).copied().unwrap_or(0.01);
        // Simple supply shock: high supply depresses price, low supply inflates it
        let equilibrium = price_entry.base_price;
        let supply_factor = (1.0 / s.sqrt()).clamp(0.5, 2.0);
        let target = equilibrium * supply_factor;
        // Smooth price movement: only move 10% toward target per tick
        price_entry.price += (target - price_entry.price) * 0.1;
        price_entry.price = price_entry.price.clamp(price_entry.base_price * 0.3, price_entry.base_price * 5.0);
    }
}

// ── Revenue ───────────────────────────────────────────────────────────────────

fn compute_revenues(state: &GameState, flows: &[TradeFlow]) -> Vec<FinancialReport> {
    let mut reports: BTreeMap<FactionId, FinancialReport> = BTreeMap::new();

    // Tax revenue from provinces
    for province in state.provinces.values() {
        if let Some(owner) = &province.state.controller {
            let report = reports.entry(owner.clone()).or_default();
            report.tax_revenue += province.base_tax();
        }
    }

    // Customs from trade flows
    for flow in flows {
        if flow.is_smuggled { continue; }
        // Find which faction owns the origin province
        if let Some(province) = state.provinces.iter().find(|(id, _)| id.0 == flow.origin) {
            if let Some(owner) = &province.1.state.controller {
                let tariff = state
                    .factions
                    .get(owner)
                    .and_then(|f| f.trade_policies.get(&flow.good))
                    .map(|p| p.import_tariff)
                    .unwrap_or(0.05);
                let report = reports.entry(owner.clone()).or_default();
                report.customs_revenue += flow.value * tariff;
            }
        }
    }

    // Military and admin expenditure (simplified: 1.5 gold per regiment per tick)
    for army in &state.armies {
        let report = reports.entry(army.owner.clone()).or_default();
        report.military_expenditure += army.regiments.len() as f32 * 1.5;
    }

    reports.into_values().collect()
}

fn apply_finances(state: &mut GameState, reports: &[FinancialReport]) {
    // Reports are in the same order as the faction iteration (both use BTreeMap so sorted)
    let faction_ids: Vec<_> = state.factions.keys().cloned().collect();
    for (i, fid) in faction_ids.iter().enumerate() {
        if let Some(report) = reports.get(i) {
            if let Some(faction) = state.factions.get_mut(fid) {
                faction.treasury += report.net_income();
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
    }
}
