use crate::model::province::{GovernanceType, Province, ProvinceId};
use crate::simulation::turn::TickResult;
use crate::GameState;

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

    // Report notable colonial situations
    let notable: Vec<(String, f32, String)> = state
        .provinces
        .iter()
        .filter(|(_, p)| p.is_colonial() && p.independence_risk() > 0.4)
        .map(|(_, p)| {
            let nation = p.emerging_nations.first().map(|n| n.name.clone()).unwrap_or_default();
            (p.name.clone(), p.independence_risk(), nation)
        })
        .collect();

    for (name, risk, nation) in notable {
        if risk > 0.75 {
            result.log(format!(
                "  [CRISIS] {} — independence risk {:.0}% (potential: {})",
                name,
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
