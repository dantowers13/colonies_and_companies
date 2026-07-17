//! Food security, population growth, and town founding — the ETW loop:
//! a region must feed itself; fed regions grow; grown regions sprout new
//! towns whose output the owner (AI or player) directs.
//!
//! Food comes from the grain market: what a region's own farms deliver plus
//! what it imports, on top of an untracked subsistence baseline (gardens,
//! livestock, fisheries). Well-fed regions slowly gain population tiers —
//! which feed back into production, manpower, tax, and demand — while
//! starving regions seethe and, in real famine, shrink.

use crate::model::economy::TradeGood;
use crate::model::faction::FactionId;
use crate::model::province::{Climate, GovernanceType, ProvinceId, Terrain, Tier};
use crate::simulation::turn::TickResult;
use crate::GameState;
use rand::rngs::SmallRng;
use rand::Rng;
use std::collections::BTreeMap;

/// Grain units one population tier point needs per season from the market.
const FOOD_PER_POP: f32 = 0.35;
/// Share of food need every region covers outside the grain market.
const SUBSISTENCE_FOOD: f32 = 0.6;
/// Treasury cost for a player/AI to deliberately found a town.
pub const FOUND_TOWN_COST: f32 = 200.0;

// ── Food security ─────────────────────────────────────────────────────────────

/// Recompute each region's food security from this tick's grain deliveries.
/// Called from the trade tick, where the delivered map lives.
pub fn update_food_security(
    state: &mut GameState,
    delivered: &BTreeMap<String, BTreeMap<TradeGood, f32>>,
) {
    // Population per region (index scale — matches production magnitudes).
    let mut population: BTreeMap<&str, f32> = BTreeMap::new();
    for p in state.provinces.values() {
        *population.entry(p.subregion.as_str()).or_insert(0.0) += p.population_index();
    }

    for (region, pop) in population {
        let need = (pop * FOOD_PER_POP).max(0.01);
        let grain = delivered
            .get(region)
            .and_then(|d| d.get(&TradeGood::Grain))
            .copied()
            .unwrap_or(0.0);
        let security = (grain + need * SUBSISTENCE_FOOD) / need;
        state
            .market
            .regions
            .entry(region.to_string())
            .or_default()
            .food_security = security;
    }
}

// ── Population & towns tick ───────────────────────────────────────────────────

/// How many towns a province's population can work (1–10).
pub fn workable_towns(p: &crate::model::province::Province) -> usize {
    (p.population_index().round() as usize).clamp(1, 10)
}

pub fn tick(state: &mut GameState, result: &mut TickResult, rng: &mut SmallRng) {
    // Snapshot food security per region (read-only borrow of the market).
    let security_by_region: BTreeMap<String, f32> = state
        .market
        .regions
        .iter()
        .map(|(r, m)| (r.clone(), m.food_security))
        .collect();

    let mut famines: Vec<String> = Vec::new();
    let mut towns: Vec<ProvinceId> = Vec::new();

    for p in state.provinces.values_mut() {
        if p.state.controller.is_none() || p.state.occupier.is_some() {
            continue;
        }
        let security = security_by_region.get(&p.subregion).copied().unwrap_or(1.0);

        if security > 1.05 {
            // Abundance draws settlers and fills cradles: up to ~0.3%/season.
            let rate = ((security - 1.05) * 0.006).min(0.003);
            let grown = (p.state.population as f32 * (1.0 + rate)).round() as u32;
            p.state.population = grown.max(p.state.population + 1).min(30_000); // 30M cap
        } else if security < 0.75 {
            let severity = 0.75 - security;
            p.state.grievance = (p.state.grievance + severity * 0.05).min(1.0);
            p.state.loyalty = (p.state.loyalty - severity * 0.025).max(0.0);
            if security < 0.55 && p.state.population > 50 && rng.gen::<f32>() < 0.005 {
                // A mortal famine year: 7% of the province perishes or flees.
                p.state.population = (p.state.population as f32 * 0.93) as u32;
                p.state.grievance = (p.state.grievance + 0.15).min(1.0);
                famines.push(format!(
                    "  [FAMINE] Hunger empties {} ({} souls remain).",
                    p.name,
                    format_population(p.state.population)
                ));
            }
        }

        // Towns: a fed province with an undeveloped town and population to
        // spare may bring it into production.
        if security >= 1.0
            && p.state.population >= 200
            && p.developed_town_count() < workable_towns(p)
            && p.undeveloped_town_index().is_some()
            && rng.gen::<f32>() < 0.0015
        {
            towns.push(p.id.clone());
        }
    }
    for line in famines {
        result.log(line);
    }

    for pid in towns {
        let choice = choose_development(&pid, state, rng);
        if let Some(plan) = choice {
            develop_town_internal(&pid, plan, state, result);
        }
    }
}

/// Format thousands as a human number: 850 → "850k", 4200 → "4.2M".
pub fn format_population(thousands: u32) -> String {
    if thousands >= 1000 {
        format!("{:.1}M", thousands as f32 / 1000.0)
    } else {
        format!("{}k", thousands)
    }
}

// ── Suitability ───────────────────────────────────────────────────────────────

/// Can this good plausibly be produced in a province of this terrain,
/// climate, and development? Keeps sugar out of Siberia and shipyards out
/// of villages.
pub fn good_suits_province(
    good: TradeGood,
    terrain: Terrain,
    climate: Climate,
    development: u8,
) -> bool {
    use Climate::*;
    use TradeGood::*;
    match good {
        Sugar => matches!(climate, Tropical),
        Coffee => matches!(climate, Tropical | Monsoon | Arid),
        Tea => matches!(climate, Tropical | Monsoon),
        Tobacco => matches!(climate, Tropical | Temperate | Mediterranean),
        Cotton => matches!(climate, Tropical | Arid | Mediterranean | Monsoon),
        Silk => matches!(climate, Temperate | Monsoon | Mediterranean),
        // The fine-spice belt is the monsoon East Indies — not every warm coast.
        Spices => matches!(climate, Monsoon),
        Grain => !matches!(climate, Arctic) && !matches!(terrain, Terrain::Desert),
        TimberAndNavalStores => {
            matches!(terrain, Terrain::Forest)
                || matches!(climate, Subarctic | Continental | Temperate)
        }
        Furs => matches!(climate, Subarctic | Continental | Arctic),
        PreciousMetals => matches!(terrain, Terrain::Mountains | Terrain::Hills),
        Textiles | IronAndArmaments | PorcelainAndLuxuryGoods => development >= 3,
        // The slave trade is not a town a governor founds — it exists only
        // where the data places it.
        EnslavedPeople => false,
    }
}

/// The most valuable suitable good the province doesn't already produce,
/// judged by current regional price relative to base.
fn best_town_good(pid: &ProvinceId, state: &GameState) -> Option<TradeGood> {
    let p = state.provinces.get(pid)?;
    TradeGood::all()
        .iter()
        .copied()
        .filter(|&g| good_suits_province(g, p.terrain, p.climate, p.state.development.0))
        .filter(|&g| !p.produces(g))
        .max_by(|&a, &b| {
            let ra = state.market.regional_price(&p.subregion, a) / state.market.base_price_of(a);
            let rb = state.market.regional_price(&p.subregion, b) / state.market.base_price_of(b);
            ra.partial_cmp(&rb).unwrap_or(std::cmp::Ordering::Equal)
        })
}

// ── Development plans ─────────────────────────────────────────────────────────

/// What to make of an undeveloped town — the ETW development choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TownPlan {
    /// A working land town or trading port, with the chosen good.
    Trade(TradeGood),
    /// A fishing port (port towns only): produces food into the market.
    Fishery,
    /// A naval shipyard (port towns only): naval manpower and, later, fleets.
    Shipyard,
}

/// The AI's development choice: a hungry region builds a fishery, a power
/// without shipyards lays one down, otherwise trade follows the best price.
fn choose_development(pid: &ProvinceId, state: &GameState, rng: &mut SmallRng) -> Option<TownPlan> {
    let p = state.provinces.get(pid)?;
    if p.undeveloped_port_index().is_some() {
        let security = state
            .market
            .regions
            .get(&p.subregion)
            .map(|m| m.food_security)
            .unwrap_or(1.0);
        if security < 1.0 {
            return Some(TownPlan::Fishery);
        }
        // Does the owner have any shipyard at all?
        let owner = p.state.controller.as_ref()?;
        let has_shipyard = state
            .provinces
            .values()
            .any(|q| q.is_controlled_by(owner) && q.shipyard_count() > 0);
        if !has_shipyard || rng.gen::<f32>() < 0.2 {
            return Some(TownPlan::Shipyard);
        }
    }
    best_town_good(pid, state).map(TownPlan::Trade)
}

// ── Founding towns ────────────────────────────────────────────────────────────

fn develop_town_internal(
    pid: &ProvinceId,
    plan: TownPlan,
    state: &mut GameState,
    result: &mut TickResult,
) {
    use crate::model::province::{PortKind, ResourceProduction};
    let Some(p) = state.provinces.get_mut(pid) else { return };

    // Fisheries and shipyards need a port slot; trade takes any slot
    // (a port developed for trade becomes a trading harbour).
    let idx = match plan {
        TownPlan::Fishery | TownPlan::Shipyard => p.undeveloped_port_index(),
        TownPlan::Trade(_) => p.undeveloped_town_index(),
    };
    let Some(idx) = idx else { return };

    let (description, production, port_kind) = match plan {
        TownPlan::Trade(good) => (
            format!("trading in {}", good.display_name()),
            Some(ResourceProduction { good, output: Tier::new(1) }),
            p.towns[idx].is_port.then_some(PortKind::Trading),
        ),
        TownPlan::Fishery => (
            "as a fishing port".to_string(),
            Some(ResourceProduction { good: TradeGood::Grain, output: Tier::new(1) }),
            Some(PortKind::Fishery),
        ),
        TownPlan::Shipyard => ("as a naval shipyard".to_string(), None, Some(PortKind::Shipyard)),
    };

    p.towns[idx].production = production;
    p.towns[idx].port_kind = port_kind;
    result.log(format!(
        "  [TOWN] {} in {} develops {}.",
        p.towns[idx].name, p.name, description
    ));
}

/// Deliberately develop a town with a chosen plan (player command or AI).
/// Checks slots, suitability, duplicates, and treasury. Returns an error
/// message on failure so the CLI can explain itself.
pub fn found_town(
    fid: &FactionId,
    pid: &ProvinceId,
    plan: TownPlan,
    state: &mut GameState,
    result: &mut TickResult,
) -> Result<(), String> {
    let p = state
        .provinces
        .get(pid)
        .ok_or_else(|| format!("Unknown province '{}'.", pid.0))?;
    if !p.is_controlled_by(fid) {
        return Err(format!("You don't control {}.", p.name));
    }
    if p.state.governance == GovernanceType::Frontier {
        return Err("Settle the frontier first.".to_string());
    }
    let slots = workable_towns(p);
    if p.developed_town_count() >= slots {
        return Err(format!(
            "{} lacks the population to work another town ({} supports {}).",
            p.name,
            format_population(p.state.population),
            slots
        ));
    }
    match plan {
        TownPlan::Trade(good) => {
            if p.undeveloped_town_index().is_none() {
                return Err(format!("Every town in {} is already developed.", p.name));
            }
            if p.produces(good) {
                return Err(format!("{} already produces {}.", p.name, good.display_name()));
            }
            if !good_suits_province(good, p.terrain, p.climate, p.state.development.0) {
                return Err(format!(
                    "{} cannot support {} (terrain {:?}, climate {:?}, development {}).",
                    p.name,
                    good.display_name(),
                    p.terrain,
                    p.climate,
                    p.state.development.0
                ));
            }
        }
        TownPlan::Fishery | TownPlan::Shipyard => {
            if p.undeveloped_port_index().is_none() {
                return Err(format!(
                    "{} has no undeveloped port town for that.",
                    p.name
                ));
            }
        }
    }
    let faction = state
        .factions
        .get_mut(fid)
        .ok_or_else(|| "No such faction.".to_string())?;
    if faction.treasury < FOUND_TOWN_COST {
        return Err(format!(
            "Developing a town costs {:.0}g (treasury {:.0}g).",
            FOUND_TOWN_COST, faction.treasury
        ));
    }
    faction.treasury -= FOUND_TOWN_COST;

    develop_town_internal(pid, plan, state, result);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suitability_keeps_sugar_out_of_siberia() {
        assert!(!good_suits_province(TradeGood::Sugar, Terrain::Plains, Climate::Subarctic, 3));
        assert!(good_suits_province(TradeGood::Sugar, Terrain::Coast, Climate::Tropical, 1));
        assert!(good_suits_province(TradeGood::Furs, Terrain::Forest, Climate::Subarctic, 1));
        assert!(!good_suits_province(TradeGood::Furs, Terrain::Coast, Climate::Tropical, 3));
    }

    #[test]
    fn mining_needs_mountains_manufacturing_needs_development() {
        assert!(good_suits_province(TradeGood::PreciousMetals, Terrain::Mountains, Climate::Arid, 1));
        assert!(!good_suits_province(TradeGood::PreciousMetals, Terrain::Plains, Climate::Arid, 5));
        assert!(good_suits_province(TradeGood::Textiles, Terrain::Plains, Climate::Temperate, 3));
        assert!(!good_suits_province(TradeGood::Textiles, Terrain::Plains, Climate::Temperate, 2));
    }

    #[test]
    fn no_founding_slave_trade_towns() {
        assert!(!good_suits_province(
            TradeGood::EnslavedPeople,
            Terrain::Coast,
            Climate::Tropical,
            5
        ));
    }
}
