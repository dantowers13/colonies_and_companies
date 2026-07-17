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
    if state.factions.get(fid).map_or(true, |f| f.stability < 0.4) {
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
