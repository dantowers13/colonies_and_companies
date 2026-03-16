use crate::model::faction::FactionId;
use crate::model::province::ProvinceId;
use crate::simulation::turn::TickResult;
use crate::simulation::war;
use crate::GameState;
use rand::rngs::SmallRng;

/// High-level AI decision-making for all factions each tick.
pub fn decide(state: &mut GameState, result: &mut TickResult, rng: &mut SmallRng) {
    let faction_ids: Vec<FactionId> = state.factions.keys().cloned().collect();

    for fid in &faction_ids {
        // War consideration
        if let Some((atk, def, motivation)) = war::consider_declaring_war(
            fid,
            &state.factions,
            &state.diplomacy,
            &state.provinces,
            &state.adjacency,
            rng,
        ) {
            let tick = state.date.absolute_tick();
            war::declare_war(atk, def, motivation, &mut state.diplomacy, &state.factions, &mut result.log, tick);
        }

        decide_economics(state, fid, result);
        decide_colonial(state, fid, result);
    }

    // Advance all active wars
    war::tick_wars(
        &mut state.diplomacy,
        &mut state.factions,
        &mut state.provinces,
        &state.adjacency,
        &mut result.log,
        rng,
        state.date.absolute_tick(),
    );
}

// ── Economics ─────────────────────────────────────────────────────────────────

fn decide_economics(state: &mut GameState, fid: &FactionId, result: &mut TickResult) {
    let faction = match state.factions.get(fid) {
        Some(f) => f.clone(),
        None => return,
    };

    // Count provinces to scale the treasury threshold sensibly.
    // A one-province micro-state needs far less cash than England.
    let province_count = state
        .provinces
        .values()
        .filter(|p| p.state.controller.as_ref() == Some(fid))
        .count()
        .max(1);

    let threshold = 80.0 * province_count as f32;

    if faction.treasury < threshold && !faction.is_bankrupt {
        if let Some(f) = state.factions.get_mut(fid) {
            for policy in f.trade_policies.values_mut() {
                if policy.import_tariff < 0.35 {
                    policy.import_tariff = (policy.import_tariff + 0.02).min(0.35);
                }
            }
            // Only log for factions with meaningful economies
            if faction.treasury < threshold * 0.5 && province_count >= 2 {
                result.log(format!(
                    "  AI: {} raises tariffs (treasury {:.0}g)",
                    faction.name, faction.treasury
                ));
            }
        }
    }
}

// ── Colonial ─────────────────────────────────────────────────────────────────

fn decide_colonial(state: &mut GameState, fid: &FactionId, result: &mut TickResult) {
    let restless: Vec<(ProvinceId, f32)> = state
        .provinces
        .iter()
        .filter(|(_, p)| {
            p.state.controller.as_ref() == Some(fid)
                && p.is_colonial()
                && p.independence_risk() > 0.5
                && p.state.garrison < 3
        })
        .map(|(id, p)| (id.clone(), p.independence_risk()))
        .collect();

    for (province_id, risk) in restless {
        let faction_name = state.factions.get(fid).map(|f| f.name.as_str()).unwrap_or("?");

        if let Some(province) = state.provinces.get_mut(&province_id) {
            province.state.garrison += 1;
            province.state.loyalty = (province.state.loyalty + 0.015).min(1.0);

            if risk > 0.65 {
                result.log(format!(
                    "  AI: {} rushes garrison to {} (independence risk {:.0}%)",
                    faction_name,
                    province.name,
                    risk * 100.0
                ));
            }
        }
    }
}
