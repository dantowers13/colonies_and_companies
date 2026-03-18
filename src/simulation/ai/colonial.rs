use super::{Decision, DecisionContext};
use crate::model::faction::FactionId;
use crate::model::province::ProvinceId;
use crate::simulation::turn::TickResult;
use crate::GameState;
use rand::rngs::SmallRng;

// ── Garrison restless colony ──────────────────────────────────────────────────

struct GarrisonColony {
    actor: FactionId,
    province_id: ProvinceId,
    risk: f32,
}

impl Decision for GarrisonColony {
    fn score(&self, _ctx: &DecisionContext) -> f32 {
        // Urgency proportional to independence risk; don't bother below 50%
        (self.risk - 0.5).max(0.0) * 2.0
    }

    fn execute(
        self: Box<Self>,
        state: &mut GameState,
        result: &mut TickResult,
        _rng: &mut SmallRng,
    ) {
        if let Some(p) = state.provinces.get_mut(&self.province_id) {
            p.state.garrison += 1;
            p.state.loyalty = (p.state.loyalty + 0.015).min(1.0);

            if self.risk > 0.65 {
                let name = state
                    .factions
                    .get(&self.actor)
                    .map(|f| f.name.as_str())
                    .unwrap_or("?");
                result.log(format!(
                    "  [COL] {} garrisons {} (independence risk {:.0}%)",
                    name,
                    p.name,
                    self.risk * 100.0
                ));
            }
        }
    }

    fn label(&self) -> String {
        format!("garrisons colony {}", self.province_id)
    }
}

// ── Appease colony ────────────────────────────────────────────────────────────

/// Spend treasury to reduce grievance in a colony heading toward crisis.
struct AppeaseColony {
    actor: FactionId,
    province_id: ProvinceId,
    risk: f32,
}

impl Decision for AppeaseColony {
    fn score(&self, ctx: &DecisionContext) -> f32 {
        // Only appease when we can afford it and the province is truly restless
        let affordable = ctx.actor.treasury > 150.0;
        let risk_score = (self.risk - 0.4).max(0.0) * 1.5;
        if affordable { risk_score } else { 0.0 }
    }

    fn execute(
        self: Box<Self>,
        state: &mut GameState,
        result: &mut TickResult,
        _rng: &mut SmallRng,
    ) {
        let cost = 50.0 + self.risk * 100.0;
        if let Some(f) = state.factions.get_mut(&self.actor) {
            if f.treasury < cost {
                return;
            }
            f.treasury -= cost;
        }
        if let Some(p) = state.provinces.get_mut(&self.province_id) {
            p.state.grievance = (p.state.grievance - 0.08).max(0.0);
            p.state.loyalty = (p.state.loyalty + 0.05).min(1.0);
            let fname = state.factions.get(&self.actor).map(|f| f.name.as_str()).unwrap_or("?");
            result.log(format!(
                "  [COL] {} appeases {} (grievance reduced, cost {:.0}g)",
                fname, p.name, cost
            ));
        }
    }

    fn label(&self) -> String {
        format!("appeases colony {}", self.province_id)
    }
}

// ── Candidate generation ──────────────────────────────────────────────────────

pub fn candidates(ctx: &DecisionContext) -> Vec<Box<dyn Decision>> {
    let mut out: Vec<Box<dyn Decision>> = Vec::new();

    for province in &ctx.actor_provinces {
        if !province.is_colonial() {
            continue;
        }
        let risk = province.independence_risk();
        if risk <= 0.4 {
            continue;
        }

        let pid = province.id.clone();

        // Both responses available — scoring will pick the better one
        if province.state.garrison < 3 {
            out.push(Box::new(GarrisonColony {
                actor: ctx.actor_id.clone(),
                province_id: pid.clone(),
                risk,
            }));
        }
        out.push(Box::new(AppeaseColony {
            actor: ctx.actor_id.clone(),
            province_id: pid,
            risk,
        }));
    }

    out
}
