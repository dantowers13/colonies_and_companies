use crate::model::faction::FactionId;
use crate::model::province::{GovernanceType, Province, ProvinceId};
use crate::simulation::turn::TickResult;
use crate::GameState;

/// Accumulate colonial loyalty and grievance each tick.
pub fn tick(state: &mut GameState, result: &mut TickResult) {
    let independence_risks: Vec<(ProvinceId, f32, String)> = state
        .provinces
        .iter()
        .filter(|(_, p)| p.is_colonial())
        .map(|(id, p)| {
            let risk = p.independence_risk();
            let name = p.name.clone();
            (id.clone(), risk, name)
        })
        .collect();

    for (id, risk, name) in &independence_risks {
        if *risk > 0.7 {
            result.independence_crises.push(format!(
                "{} ({}): independence risk {:.0}%",
                name, id, risk * 100.0
            ));
        }
    }

    // Update grievance and loyalty
    for province in state.provinces.values_mut() {
        if !province.is_colonial() && province.state.governance != GovernanceType::VassalTributary {
            continue;
        }

        let grievance_delta = compute_grievance_delta(province);
        let loyalty_delta = compute_loyalty_delta(province);

        province.state.grievance =
            (province.state.grievance + grievance_delta).clamp(0.0, 1.0);
        province.state.loyalty =
            (province.state.loyalty + loyalty_delta).clamp(0.0, 1.0);
    }

    // Fire independence events for critical provinces
    for (id, risk, name) in independence_risks {
        if risk > 0.9 {
            if let Some(province) = state.provinces.get(&id) {
                if let Some(emerging) = province.emerging_nations.first() {
                    result.log(format!(
                        "  CRISIS: {} is on the brink of independence as the {}!",
                        name, emerging.name
                    ));
                }
            }
        }
    }
}

fn compute_grievance_delta(province: &Province) -> f32 {
    let mut delta = 0.0f32;

    // Colonial governance always generates some grievance
    match province.state.governance {
        GovernanceType::CrownColony => delta += 0.002,
        GovernanceType::CharterColony => delta += 0.001,
        GovernanceType::CompanyTerritory => delta += 0.004, // Company rule is harsh
        GovernanceType::VassalTributary => delta += 0.003,
        _ => {}
    }

    // Enlightenment increases grievance as ideas spread
    delta += province.state.enlightenment * 0.002;

    // High development = more organised resistance
    delta += (province.state.development.as_f32() - 1.0) * 0.001;

    // Low loyalty amplifies grievance growth
    delta *= 1.0 + (1.0 - province.state.loyalty) * 0.5;

    delta
}

fn compute_loyalty_delta(province: &Province) -> f32 {
    let mut delta = 0.0f32;

    // High development provinces are harder to keep loyal
    delta -= (province.state.development.as_f32() - 1.0) * 0.001;

    // Garrison provides stability
    let garrison_effect = (province.state.garrison as f32 * 0.005).min(0.01);
    delta += garrison_effect;

    // Grievance erodes loyalty
    delta -= province.state.grievance * 0.005;

    // Natural mean reversion toward moderate loyalty (0.6)
    let loyalty_target = 0.6f32;
    delta += (loyalty_target - province.state.loyalty) * 0.002;

    delta
}
