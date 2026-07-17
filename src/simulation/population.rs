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
    // Population per region.
    let mut population: BTreeMap<&str, f32> = BTreeMap::new();
    for p in state.provinces.values() {
        *population.entry(p.subregion.as_str()).or_insert(0.0) += p.state.population.as_f32();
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

pub fn tick(state: &mut GameState, result: &mut TickResult, rng: &mut SmallRng) {
    let mut grow: Vec<ProvinceId> = Vec::new();
    let mut famine: Vec<ProvinceId> = Vec::new();
    let mut unrest: Vec<(ProvinceId, f32)> = Vec::new();
    let mut towns: Vec<ProvinceId> = Vec::new();

    for (pid, p) in &state.provinces {
        if p.state.controller.is_none() || p.state.occupier.is_some() {
            continue;
        }
        let security = state
            .market
            .regions
            .get(&p.subregion)
            .map(|m| m.food_security)
            .unwrap_or(1.0);

        if security > 1.15 && p.state.population.0 < 5 {
            // Abundance draws settlers and fills cradles — slowly.
            let chance = (security - 1.15) * 0.004;
            if rng.gen::<f32>() < chance {
                grow.push(pid.clone());
            }
        } else if security < 0.75 {
            unrest.push((pid.clone(), 0.75 - security));
            if security < 0.55 && p.state.population.0 > 1 && rng.gen::<f32>() < 0.005 {
                famine.push(pid.clone());
            }
        }

        // Towns: a fed, populous province with an undeveloped town and
        // population to spare may bring it into production, its trade
        // chosen by the market.
        if security >= 1.0
            && p.state.population.0 >= 2
            && p.developed_town_count() < p.state.population.0 as usize
            && p.undeveloped_town_index().is_some()
            && rng.gen::<f32>() < 0.001
        {
            towns.push(pid.clone());
        }
    }

    for pid in grow {
        if let Some(p) = state.provinces.get_mut(&pid) {
            p.state.population = Tier::new((p.state.population.0 + 1).min(5));
            result.log(format!(
                "  [GROWTH] {} swells with people (population tier {}).",
                p.name, p.state.population.0
            ));
        }
    }
    for (pid, severity) in unrest {
        if let Some(p) = state.provinces.get_mut(&pid) {
            p.state.grievance = (p.state.grievance + severity * 0.05).min(1.0);
            p.state.loyalty = (p.state.loyalty - severity * 0.025).max(0.0);
        }
    }
    for pid in famine {
        if let Some(p) = state.provinces.get_mut(&pid) {
            p.state.population = Tier::new((p.state.population.0 - 1).max(1));
            p.state.grievance = (p.state.grievance + 0.15).min(1.0);
            result.log(format!(
                "  [FAMINE] Hunger empties {} (population tier {}).",
                p.name, p.state.population.0
            ));
        }
    }
    for pid in towns {
        // The market picks the town's trade: the most valuable suitable good
        // the province doesn't already produce.
        let choice = best_town_good(&pid, state);
        if let Some(good) = choice {
            found_town_internal(&pid, good, state, result);
        }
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

// ── Founding towns ────────────────────────────────────────────────────────────

fn found_town_internal(
    pid: &ProvinceId,
    good: TradeGood,
    state: &mut GameState,
    result: &mut TickResult,
) {
    use crate::model::province::ResourceProduction;
    if let Some(p) = state.provinces.get_mut(pid) {
        let Some(idx) = p.undeveloped_town_index() else { return };
        p.towns[idx].production = Some(ResourceProduction { good, output: Tier::new(1) });
        result.log(format!(
            "  [TOWN] {} in {} develops, trading in {}.",
            p.towns[idx].name,
            p.name,
            good.display_name()
        ));
    }
}

/// Deliberately found a town with a chosen output (player command or AI).
/// Checks slots, suitability, duplicates, and treasury. Returns an error
/// message on failure so the CLI can explain itself.
pub fn found_town(
    fid: &FactionId,
    pid: &ProvinceId,
    good: TradeGood,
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
    if p.undeveloped_town_index().is_none() {
        return Err(format!("Every town in {} is already developed.", p.name));
    }
    let slots = p.state.population.0 as usize;
    if p.developed_town_count() >= slots {
        return Err(format!(
            "{} lacks the population to work another town (tier {} supports {}).",
            p.name, p.state.population.0, slots
        ));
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
    let faction = state
        .factions
        .get_mut(fid)
        .ok_or_else(|| "No such faction.".to_string())?;
    if faction.treasury < FOUND_TOWN_COST {
        return Err(format!(
            "Founding a town costs {:.0}g (treasury {:.0}g).",
            FOUND_TOWN_COST, faction.treasury
        ));
    }
    faction.treasury -= FOUND_TOWN_COST;

    found_town_internal(pid, good, state, result);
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
