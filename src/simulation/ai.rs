use crate::model::faction::FactionId;
use crate::simulation::turn::TickResult;
use crate::GameState;
use rand::rngs::SmallRng;
use rand::Rng;

/// High-level AI decision-making for all non-player factions each tick.
pub fn decide(state: &mut GameState, result: &mut TickResult, rng: &mut SmallRng) {
    let faction_ids: Vec<FactionId> = state.factions.keys().cloned().collect();

    for fid in &faction_ids {
        decide_for_faction(state, fid, result, rng);
    }
}

fn decide_for_faction(
    state: &mut GameState,
    fid: &FactionId,
    result: &mut TickResult,
    rng: &mut SmallRng,
) {
    let faction = match state.factions.get(fid) {
        Some(f) => f.clone(),
        None => return,
    };

    // 1. Economic: if treasury is low, try to raise it (increase tariffs)
    if faction.treasury < 50.0 && !faction.is_bankrupt {
        ai_raise_funds(state, fid, result);
    }

    // 2. Colonial: if a province is near independence, send garrison
    ai_reinforce_restless_colonies(state, fid, result);

    // 3. Diplomatic: form alliances if threatened (basic balance-of-power logic)
    // TODO: full diplomatic AI in a later phase

    // 4. Military: move armies toward contested provinces
    // TODO: full strategic AI in a later phase
}

fn ai_raise_funds(state: &mut GameState, fid: &FactionId, result: &mut TickResult) {
    if let Some(faction) = state.factions.get_mut(fid) {
        // Raise average tariff slightly
        for policy in faction.trade_policies.values_mut() {
            if policy.import_tariff < 0.4 {
                policy.import_tariff = (policy.import_tariff + 0.02).min(0.4);
            }
        }
        result.log(format!("  AI: {} raising tariffs to address treasury shortfall.", faction.name));
    }
}

fn ai_reinforce_restless_colonies(
    state: &mut GameState,
    fid: &FactionId,
    result: &mut TickResult,
) {
    use crate::model::province::ProvinceId;

    let restless: Vec<(ProvinceId, f32)> = state
        .provinces
        .iter()
        .filter(|(_, p)| {
            p.state.controller.as_ref() == Some(fid)
                && p.is_colonial()
                && p.independence_risk() > 0.5
                && p.state.garrison < 2
        })
        .map(|(id, p)| (id.clone(), p.independence_risk()))
        .collect();

    for (province_id, risk) in restless {
        if let Some(province) = state.provinces.get_mut(&province_id) {
            province.state.garrison += 1;
            province.state.loyalty = (province.state.loyalty + 0.02).min(1.0);
            result.log(format!(
                "  AI: {} garrisoning {} (risk: {:.0}%)",
                fid, province_id, risk * 100.0
            ));
        }
    }
}
