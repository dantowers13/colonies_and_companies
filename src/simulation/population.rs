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
/// Fastest a well-fed province can grow, per season (~1.2% a year).
const MAX_SEASONAL_GROWTH: f32 = 0.003;
/// No province outgrows this, in thousands.
const POPULATION_CAP: u32 = 30_000;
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

// ── Growth ────────────────────────────────────────────────────────────────────

/// One season's growth at `rate`. Population is held in whole thousands, so a
/// small province earns only a fraction of a unit each season; that fraction
/// becomes the *chance* of gaining a whole one (`roll` is uniform in [0, 1)).
/// Growth is then proportional on average at every size — rounding up instead
/// would grow Andorra by a quarter of itself in a season.
fn grown_population(population: u32, rate: f32, roll: f32) -> u32 {
    let gain = population as f32 * rate;
    let whole = gain.floor();
    let extra = u32::from(roll < gain - whole);
    (population + whole as u32 + extra).min(POPULATION_CAP)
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
            let rate = ((security - 1.05) * 0.006).min(MAX_SEASONAL_GROWTH);
            p.state.population = grown_population(p.state.population, rate, rng.gen::<f32>());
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
    use crate::test_support::*;
    use rand::SeedableRng;

    /// Grow a population for `seasons` at a fixed rate.
    fn grow_for(start: u32, rate: f32, seasons: u32, seed: u64) -> u32 {
        let mut rng = SmallRng::seed_from_u64(seed);
        (0..seasons).fold(start, |pop, _| grown_population(pop, rate, rng.gen()))
    }

    #[test]
    fn fractional_growth_is_a_chance_not_a_guarantee() {
        // 4k at 0.3% earns 0.012 of a unit: only a low roll delivers it.
        assert_eq!(grown_population(4, 0.003, 0.5), 4);
        assert_eq!(grown_population(4, 0.003, 0.001), 5);
        // 1,500k earns 4.5: four for certain, the fifth on the roll.
        assert_eq!(grown_population(1_500, 0.003, 0.9), 1_504);
        assert_eq!(grown_population(1_500, 0.003, 0.1), 1_505);
    }

    #[test]
    fn growth_edge_cases() {
        assert_eq!(grown_population(0, 0.003, 0.0), 0, "nobody begets nobody");
        assert_eq!(grown_population(500, 0.0, 0.0), 500, "no surplus, no growth");
        assert_eq!(grown_population(POPULATION_CAP, 0.003, 0.0), POPULATION_CAP);
        assert_eq!(grown_population(POPULATION_CAP - 1, 0.003, 0.0), POPULATION_CAP);
    }

    #[test]
    fn small_and_large_provinces_grow_at_the_same_rate() {
        // Averaged over many microstates, 140 fat years multiply them by what
        // they multiply an empire's heartland by.
        let ideal = 1.003_f64.powi(560);
        let small: u32 = (0..400).map(|seed| grow_for(4, 0.003, 560, seed)).sum();
        let small_factor = small as f64 / (400.0 * 4.0);
        let large_factor = grow_for(2_000, 0.003, 560, 1) as f64 / 2_000.0;
        assert!((small_factor / ideal - 1.0).abs() < 0.15, "small grew {small_factor:.2}x, ideal {ideal:.2}x");
        assert!((large_factor / ideal - 1.0).abs() < 0.05, "large grew {large_factor:.2}x, ideal {ideal:.2}x");
    }

    /// Run only the population tick, with every region's food fixed.
    fn seasons_at_food_security(security: f32, seasons: u32) -> (GameState, GameState) {
        let start = GameState::new_campaign(std::path::Path::new("data"), 11).expect("loads");
        let mut state = GameState::new_campaign(std::path::Path::new("data"), 11).expect("loads");
        let regions: Vec<String> = state.provinces.values().map(|p| p.subregion.clone()).collect();
        for region in regions {
            state.market.regions.entry(region).or_default().food_security = security;
        }
        let mut rng = SmallRng::seed_from_u64(11);
        for _ in 0..seasons {
            tick(&mut state, &mut TickResult::default(), &mut rng);
        }
        (start, state)
    }

    #[test]
    fn plenty_grows_balance_holds_and_famine_shrinks() {
        let total = |s: &GameState| s.provinces.values().map(|p| p.state.population as u64).sum::<u64>();

        let (start, fed) = seasons_at_food_security(2.0, 40);
        assert!(total(&fed) > total(&start), "plenty must grow the world");

        let (start, level) = seasons_at_food_security(1.0, 40);
        assert_eq!(total(&level), total(&start), "bare sufficiency neither grows nor starves");

        let (start, starved) = seasons_at_food_security(0.3, 40);
        assert!(total(&starved) < total(&start), "famine must bite");
    }

    #[test]
    fn ungoverned_and_occupied_land_does_not_grow() {
        let mut state = GameState::new_campaign(std::path::Path::new("data"), 3).expect("loads");
        let occupied = ProvinceId("holland".into());
        state.provinces.get_mut(&occupied).unwrap().state.occupier = Some(FactionId("france".into()));
        for m in state.market.regions.values_mut() {
            m.food_security = 2.0;
        }
        let region = state.provinces[&occupied].subregion.clone();
        state.market.regions.entry(region).or_default().food_security = 2.0;
        let before: BTreeMap<_, _> = state
            .provinces
            .iter()
            .filter(|(id, p)| p.state.controller.is_none() || **id == occupied)
            .map(|(id, p)| (id.clone(), p.state.population))
            .collect();
        assert!(before.len() > 1, "1680 has frontier provinces to check");
        let mut rng = SmallRng::seed_from_u64(3);
        for _ in 0..20 {
            tick(&mut state, &mut TickResult::default(), &mut rng);
        }
        for (id, population) in before {
            assert_eq!(state.provinces[&id].state.population, population, "{id} should not grow");
        }
    }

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

    /// Try one development on a French province with money to spare.
    fn develop(province: &str, plan: TownPlan, edit: impl FnOnce(&mut GameState)) -> (Result<(), String>, GameState) {
        let mut state = world_1680();
        state.factions.get_mut(&fid("france")).unwrap().treasury = 1000.0;
        edit(&mut state);
        let done = found_town(&fid("france"), &pid(province), plan, &mut state, &mut TickResult::default());
        (done, state)
    }

    #[test]
    fn developing_a_port_as_a_shipyard_costs_gold_and_builds_one() {
        let yards = |s: &GameState| s.provinces[&pid("brittany")].shipyard_count();
        let before = yards(&world_1680());
        let (done, state) = develop("brittany", TownPlan::Shipyard, |_| {});
        done.unwrap();
        assert_eq!(yards(&state), before + 1);
        assert_eq!(state.factions[&fid("france")].treasury, 1000.0 - FOUND_TOWN_COST);
    }

    #[test]
    fn every_refusal_says_why_and_costs_nothing() {
        use TownPlan::*;
        let sugar = Trade(TradeGood::Sugar);
        for (province, plan, reason) in [
            ("atlantis", Fishery, "Unknown province"),
            ("bavaria", Fishery, "don't control"),
            ("auvergne", Fishery, "no undeveloped port"),
            ("brittany", sugar, "cannot support"),
            ("ile_de_france", Trade(TradeGood::Grain), "already produces"),
        ] {
            let (done, state) = develop(province, plan, |_| {});
            let refusal = done.expect_err(province);
            assert!(refusal.contains(reason), "{province}: {refusal}");
            assert_eq!(state.factions[&fid("france")].treasury, 1000.0);
        }
        let (done, _) = develop("brittany", Fishery, |s| s.factions.get_mut(&fid("france")).unwrap().treasury = 199.0);
        assert!(done.unwrap_err().contains("costs 200g"));
        let (done, _) = develop("brittany", Fishery, |s| s.provinces.get_mut(&pid("brittany")).unwrap().state.population = 1);
        assert!(done.unwrap_err().contains("lacks the population"));
    }

    #[test]
    fn a_hungry_region_builds_fisheries_first() {
        let plan = |security| {
            let mut state = world_1680();
            let region = state.provinces[&pid("brittany")].subregion.clone();
            state.market.regions.entry(region).or_default().food_security = security;
            choose_development(&pid("brittany"), &state, &mut seeded(1))
        };
        assert_eq!(plan(0.8), Some(TownPlan::Fishery));
        assert_ne!(plan(1.5), Some(TownPlan::Fishery));
    }

    #[test]
    fn food_security_is_deliveries_over_need() {
        let mut state = world_1680();
        let security = |state: &mut GameState, grain: f32| {
            let delivered = BTreeMap::from([("France".to_string(), BTreeMap::from([(TradeGood::Grain, grain)]))]);
            update_food_security(state, &delivered);
            state.market.regions["France"].food_security
        };
        assert!((security(&mut state, 0.0) - SUBSISTENCE_FOOD).abs() < 1e-6, "gardens and livestock");
        let (some, more) = (security(&mut state, 5.0), security(&mut state, 10.0));
        assert!((more - SUBSISTENCE_FOOD - 2.0 * (some - SUBSISTENCE_FOOD)).abs() < 1e-4);
    }

    #[test]
    fn populations_read_naturally() {
        assert_eq!(format_population(5), "5k");
        assert_eq!(format_population(999), "999k");
        assert_eq!(format_population(1000), "1.0M");
        assert_eq!(format_population(13_700), "13.7M");
    }

    #[test]
    fn a_province_works_between_one_and_ten_towns() {
        let mut p = a_province("x", "r", None);
        p.state.population = 0;
        assert_eq!(workable_towns(&p), 1);
        p.state.population = 30_000;
        assert_eq!(workable_towns(&p), 10);
    }
}
