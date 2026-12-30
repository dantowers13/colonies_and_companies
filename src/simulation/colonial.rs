use crate::model::faction::FactionId;
use crate::model::province::{GovernanceType, Province, ProvinceId};
use crate::simulation::turn::TickResult;
use crate::GameState;

/// Treasury cost to settle a frontier province (plus 50g per population tier —
/// absorbing an inhabited land is harder than planting a flag on an empty one).
pub const SETTLE_BASE_COST: f32 = 150.0;
/// Settlers drawn from the manpower pool.
pub const SETTLE_MANPOWER: u32 = 100;

/// Settle an ungoverned (frontier) province for `fid`. It becomes core
/// territory if the faction already holds land in the same subregion —
/// natural expansion of the homeland — or a crown colony otherwise.
/// Returns false if the province is not frontier or the faction can't pay.
pub fn settle_frontier(
    fid: &FactionId,
    pid: &ProvinceId,
    state: &mut GameState,
    result: &mut TickResult,
) -> bool {
    let Some(province) = state.provinces.get(pid) else { return false };
    if province.state.controller.is_some() {
        return false;
    }
    // An ungovernable state cannot organise new settlements — this is what
    // stops a zero-stability empire from hoovering up every revolted
    // province the moment it goes frontier.
    if state.factions.get(fid).is_none_or(|f| f.stability < 0.4) {
        return false;
    }
    // Imperial overhead: each additional holding makes the next settlement
    // dearer to administer.
    let held = state.province_count(fid) as f32;
    let overhead = 1.0 + held / 12.0;
    let cost = (SETTLE_BASE_COST + province.population_index() * 50.0) * overhead;
    let subregion = province.subregion.clone();

    let same_region_homeland = state
        .provinces
        .values()
        .any(|q| q.is_controlled_by(fid) && q.subregion == subregion);

    let Some(faction) = state.factions.get_mut(fid) else { return false };
    if faction.treasury < cost || faction.manpower < SETTLE_MANPOWER {
        return false;
    }
    faction.treasury -= cost;
    faction.manpower -= SETTLE_MANPOWER;
    let faction_name = faction.name.clone();

    let Some(province) = state.provinces.get_mut(pid) else { return false };
    province.state.controller = Some(fid.clone());
    province.state.governance = if same_region_homeland {
        GovernanceType::CoreTerritory
    } else {
        GovernanceType::CrownColony
    };
    province.state.loyalty = 0.6;
    province.state.grievance = 0.1;
    province.state.garrison = 1;

    result.log(format!(
        "  [SETTLE] {} settles {} ({}).",
        faction_name,
        province.name,
        if same_region_homeland { "new core territory" } else { "crown colony" }
    ));
    true
}

/// Accumulate colonial loyalty and grievance each tick.
pub fn tick(state: &mut GameState, result: &mut TickResult) {
    for province in state.provinces.values_mut() {
        if !province.is_colonial() && province.state.governance != GovernanceType::VassalTributary {
            continue;
        }

        let grievance_delta = compute_grievance_delta(province);
        let loyalty_delta = compute_loyalty_delta(province);

        province.state.grievance = (province.state.grievance + grievance_delta).clamp(0.0, 1.0);
        province.state.loyalty = (province.state.loyalty + loyalty_delta).clamp(0.0, 1.0);
    }

    // Report critical colonial situations (risk > 75%)
    for p in state.provinces.values() {
        let risk = p.independence_risk();
        if p.is_colonial() && risk > 0.75 {
            let nation = p.emerging_nations.first().map(|n| n.name.as_str()).unwrap_or("unknown");
            result.log(format!(
                "  [CRISIS] {} — independence risk {:.0}% (potential: {})",
                p.name,
                risk * 100.0,
                nation
            ));
        }
    }
}

fn compute_grievance_delta(province: &Province) -> f32 {
    let mut delta = 0.0f32;

    match province.state.governance {
        GovernanceType::CrownColony => delta += 0.004,
        GovernanceType::CharterColony => delta += 0.002,
        GovernanceType::CompanyTerritory => delta += 0.007,
        GovernanceType::VassalTributary => delta += 0.001,
        _ => {}
    }

    // Enlightenment radicalises the population
    delta += province.state.enlightenment * 0.003;

    // Higher development = more organised dissent (colonies only — vassals have
    // their own internal governance so development doesn't directly fuel revolt)
    if province.state.governance != GovernanceType::VassalTributary {
        delta += (province.state.development.as_f32() - 1.0) * 0.0015;
    }

    // Garrison suppresses grievance growth
    let suppression = (province.state.garrison as f32 * 0.001).min(0.003);
    delta -= suppression;

    // Low loyalty amplifies grievance accumulation
    delta *= 1.0 + (1.0 - province.state.loyalty) * 0.5;

    delta.max(0.0)
}

fn compute_loyalty_delta(province: &Province) -> f32 {
    let mut delta = 0.0f32;

    // Higher development means population has more to gain from autonomy (colonies only)
    if province.state.governance != GovernanceType::VassalTributary {
        delta -= (province.state.development.as_f32() - 1.0) * 0.002;
    }

    // Garrison stabilises
    delta += (province.state.garrison as f32 * 0.006).min(0.015);

    // Grievance steadily erodes loyalty
    delta -= province.state.grievance * 0.006;

    // Slow mean-reversion — keeps loyalty from drifting to extremes.
    // Vassals revert to a higher baseline (more autonomous, less exploited).
    let loyalty_target = match province.state.governance {
        GovernanceType::VassalTributary => 0.65,
        _ => 0.55,
    };
    delta += (loyalty_target - province.state.loyalty) * 0.002;

    delta
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;

    fn settle(edit: impl FnOnce(&mut GameState)) -> (bool, GameState) {
        let mut state = world_1680();
        let johor = state.factions.get_mut(&fid("johor")).unwrap();
        johor.treasury = 10_000.0;
        johor.manpower = 1000;
        johor.stability = 0.7;
        edit(&mut state);
        let done = settle_frontier(&fid("johor"), &pid("borneo"), &mut state, &mut TickResult::default());
        (done, state)
    }

    #[test]
    fn settling_is_paid_for_in_gold_and_men() {
        let (done, state) = settle(|_| {});
        assert!(done);
        let johor = &state.factions[&fid("johor")];
        assert!(johor.treasury < 10_000.0 - SETTLE_BASE_COST);
        assert_eq!(johor.manpower, 1000 - SETTLE_MANPOWER);
        assert_eq!(state.provinces[&pid("borneo")].state.garrison, 1);
    }

    #[test]
    fn a_refused_settlement_costs_nothing() {
        for edit in [
            (|f| f.treasury = 100.0) as fn(&mut crate::model::faction::Faction),
            |f| f.manpower = SETTLE_MANPOWER - 1,
            |f| f.stability = 0.39,
        ] {
            let mut before = None;
            let (done, state) = settle(|s| {
                let johor = s.factions.get_mut(&fid("johor")).unwrap();
                edit(johor);
                before = Some((johor.treasury, johor.manpower));
            });
            let johor = &state.factions[&fid("johor")];
            assert!(!done);
            assert_eq!(before, Some((johor.treasury, johor.manpower)));
            assert_eq!(state.provinces[&pid("borneo")].state.controller, None);
        }
    }

    #[test]
    fn each_new_province_costs_a_larger_empire_more() {
        let cost = |extra: usize| {
            let (done, state) = settle(|s| {
                for p in s.provinces.values_mut().filter(|p| p.state.controller == Some(fid("qing"))).take(extra) {
                    p.state.controller = Some(fid("johor"));
                }
            });
            assert!(done);
            10_000.0 - state.factions[&fid("johor")].treasury
        };
        assert!(cost(12) > 1.5 * cost(0), "that is what stops the snowball");
    }

    #[test]
    fn land_far_from_home_becomes_a_colony() {
        let mut state = world_1680();
        let france = state.factions.get_mut(&fid("france")).unwrap();
        france.treasury = 10_000.0;
        france.manpower = 1000;
        assert!(settle_frontier(&fid("france"), &pid("borneo"), &mut state, &mut TickResult::default()));
        assert_eq!(state.provinces[&pid("borneo")].state.governance, GovernanceType::CrownColony);
    }

    #[test]
    fn unknown_factions_and_places_settle_nothing() {
        let mut state = world_1680();
        let mut result = TickResult::default();
        assert!(!settle_frontier(&fid("narnia"), &pid("borneo"), &mut state, &mut result));
        assert!(!settle_frontier(&fid("france"), &pid("atlantis"), &mut state, &mut result));
    }

    fn colony(governance: GovernanceType) -> Province {
        let mut p = a_province("virginia", "america", Some("england"));
        p.state.governance = governance;
        p.state.loyalty = 0.5;
        p
    }

    #[test]
    fn company_rule_grates_most_and_vassalage_least() {
        use GovernanceType::*;
        let delta = |g| compute_grievance_delta(&colony(g));
        assert!(delta(CompanyTerritory) > delta(CrownColony));
        assert!(delta(CrownColony) > delta(CharterColony));
        assert!(delta(CharterColony) > delta(VassalTributary));
    }

    #[test]
    fn enlightenment_and_disloyalty_feed_grievance_and_garrisons_starve_it() {
        let base = compute_grievance_delta(&colony(GovernanceType::CrownColony));
        let with = |edit: fn(&mut Province)| {
            let mut p = colony(GovernanceType::CrownColony);
            edit(&mut p);
            compute_grievance_delta(&p)
        };
        assert!(with(|p| p.state.enlightenment = 1.0) > base);
        assert!(with(|p| p.state.loyalty = 0.0) > base);
        assert!(with(|p| p.state.garrison = 3) < base);
        assert_eq!(with(|p| p.state.garrison = 3), with(|p| p.state.garrison = 300), "a cap");
        assert!(with(|p| p.state.garrison = 300) >= 0.0);
    }

    #[test]
    fn grievance_erodes_loyalty_and_garrisons_hold_it() {
        let mut p = colony(GovernanceType::CrownColony);
        p.state.development = crate::model::province::Tier::new(1);
        let calm = compute_loyalty_delta(&p);
        p.state.grievance = 1.0;
        let aggrieved = compute_loyalty_delta(&p);
        p.state.garrison = 2;
        assert!(aggrieved < calm);
        assert!(compute_loyalty_delta(&p) > aggrieved);
    }

    #[test]
    fn the_colonial_tick_leaves_the_homeland_alone() {
        let mut state = world_1680();
        let before = state.provinces.clone();
        tick(&mut state, &mut TickResult::default());
        let moved = |id: &str| state.provinces[&pid(id)].state.grievance != before[&pid(id)].state.grievance;
        assert!(moved("jamaica"));
        assert!(!moved("ile_de_france"));
    }

    #[test]
    fn a_colony_on_the_brink_is_reported() {
        let mut state = world_1680();
        let mut result = TickResult::default();
        tick(&mut state, &mut result);
        assert!(result.log.is_empty(), "1680 is quiet: {:?}", result.log);

        let jamaica = &mut state.provinces.get_mut(&pid("jamaica")).unwrap().state;
        (jamaica.loyalty, jamaica.grievance, jamaica.enlightenment) = (0.0, 1.0, 1.0);
        tick(&mut state, &mut result);
        assert!(result.log.iter().any(|l| l.contains("[CRISIS] Jamaica")), "{:?}", result.log);
    }
}
