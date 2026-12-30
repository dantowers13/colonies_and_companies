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

// ── Settle frontier ───────────────────────────────────────────────────────────

/// Expand into an adjacent ungoverned province — how the Comanche spread
/// across the plains and how colonial powers plant new colonies.
struct SettleFrontier {
    actor: FactionId,
    province_id: ProvinceId,
    /// Population tier of the target (richer frontier = more attractive).
    population: f32,
}

impl Decision for SettleFrontier {
    fn score(&self, ctx: &DecisionContext) -> f32 {
        // An unstable realm consolidates before it expands.
        if ctx.actor.stability < 0.4 {
            return 0.0;
        }
        let cost = crate::simulation::colonial::SETTLE_BASE_COST + self.population * 50.0;
        if ctx.actor.treasury < cost * 2.0 {
            return 0.0; // keep a reserve — settlement is discretionary
        }
        // Peacetime expansion; wars come first
        let war_damper = if ctx.actor_war_count > 0 { 0.3 } else { 1.0 };
        (0.25 + self.population * 0.04) * war_damper
    }

    fn execute(
        self: Box<Self>,
        state: &mut GameState,
        result: &mut TickResult,
        _rng: &mut SmallRng,
    ) {
        crate::simulation::colonial::settle_frontier(&self.actor, &self.province_id, state, result);
    }

    fn label(&self) -> String {
        format!("settles frontier province {}", self.province_id)
    }
}

// ── Candidate generation ──────────────────────────────────────────────────────

pub fn candidates(ctx: &DecisionContext) -> Vec<Box<dyn Decision>> {
    let mut out: Vec<Box<dyn Decision>> = Vec::new();

    // Haven micro-states sell neutrality, and annexing a neighbour's lost
    // province would end it. They stay the size they are.
    let actor_is_haven =
        crate::model::faction::haven_states(ctx.provinces).contains(ctx.actor_id);

    // Frontier settlement: ungoverned provinces in reach (same subregion,
    // land-adjacent subregion, or shared sea zone with a held port).
    let mut settle_targets = 0;
    for province in ctx.provinces.values() {
        if actor_is_haven || province.state.controller.is_some() || settle_targets >= 3 {
            continue;
        }
        let in_reach = ctx.actor_provinces.iter().any(|own| {
            own.subregion == province.subregion
                || ctx.adjacency.are_adjacent(&own.subregion, &province.subregion)
                || own
                    .sea_zone_access
                    .iter()
                    .any(|z| province.sea_zone_access.contains(z))
        });
        if !in_reach {
            continue;
        }
        settle_targets += 1;
        out.push(Box::new(SettleFrontier {
            actor: ctx.actor_id.clone(),
            province_id: province.id.clone(),
            population: province.population_index(),
        }));
    }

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;

    /// Leave Catalonia ungoverned and ask who would settle it.
    fn would_settle_catalonia(actor: &str) -> bool {
        let mut state = GameState::new_campaign(std::path::Path::new("data"), 5).expect("loads");
        let catalonia = ProvinceId("catalonia".into());
        state.provinces.get_mut(&catalonia).expect("exists").state.controller = None;
        let actor = FactionId(actor.into());
        state.factions.get_mut(&actor).expect("exists").treasury = 50_000.0;
        let ctx = DecisionContext::new(&actor, &state).expect("alive");
        let label = format!("settles frontier province {catalonia}");
        candidates(&ctx).iter().any(|d| d.label() == label)
    }

    #[test]
    fn havens_do_not_settle_frontier_however_rich() {
        assert!(!would_settle_catalonia("andorra"));
    }

    #[test]
    fn ordinary_states_still_settle_frontier() {
        assert!(would_settle_catalonia("spain"));
    }

    fn restless_jamaica(treasury: f32, garrison: u32) -> GameState {
        let mut state = world_1680();
        let jamaica = &mut state.provinces.get_mut(&pid("jamaica")).unwrap().state;
        (jamaica.loyalty, jamaica.grievance, jamaica.enlightenment, jamaica.garrison) = (0.0, 1.0, 0.5, garrison);
        state.factions.get_mut(&fid("england")).unwrap().treasury = treasury;
        state
    }

    fn english_plans(state: &GameState) -> Vec<String> {
        let england = fid("england");
        let ctx = DecisionContext::new(&england, state).unwrap();
        candidates(&ctx).iter().filter(|d| d.score(&ctx) > 0.0).map(|d| d.label()).collect()
    }

    #[test]
    fn a_restless_colony_is_garrisoned_and_bought_off() {
        let plans = english_plans(&restless_jamaica(1000.0, 0));
        assert!(plans.contains(&"garrisons colony jamaica".to_string()));
        assert!(plans.contains(&"appeases colony jamaica".to_string()));
    }

    #[test]
    fn a_poor_crown_cannot_buy_peace_and_a_full_garrison_is_enough() {
        let plans = english_plans(&restless_jamaica(100.0, 3));
        assert!(!plans.iter().any(|p| p.ends_with("colony jamaica")), "{plans:?}");
    }

    #[test]
    fn a_quiet_empire_needs_neither() {
        let state = world_1680();
        assert!(!english_plans(&state).iter().any(|p| p.contains("colony")));
    }

    #[test]
    fn appeasement_costs_gold_and_calms() {
        let mut state = restless_jamaica(1000.0, 0);
        Box::new(AppeaseColony { actor: fid("england"), province_id: pid("jamaica"), risk: 0.8 }).execute(
            &mut state,
            &mut TickResult::default(),
            &mut seeded(1),
        );
        let jamaica = &state.provinces[&pid("jamaica")].state;
        assert!(jamaica.grievance < 1.0 && jamaica.loyalty > 0.0);
        assert_eq!(state.factions[&fid("england")].treasury, 870.0);
    }

    #[test]
    fn unstable_or_poor_states_do_not_expand() {
        let score = |stability: f32, treasury: f32, war: bool| {
            let mut state = world_1680();
            let johor = state.factions.get_mut(&fid("johor")).unwrap();
            (johor.stability, johor.treasury) = (stability, treasury);
            if war {
                start_war(&mut state.diplomacy, "johor", "voc");
            }
            let johor = fid("johor");
            let ctx = DecisionContext::new(&johor, &state).unwrap();
            SettleFrontier { actor: johor.clone(), province_id: pid("borneo"), population: 2.0 }.score(&ctx)
        };
        assert!(score(0.7, 5000.0, false) > 0.0);
        assert_eq!(score(0.39, 5000.0, false), 0.0);
        assert_eq!(score(0.7, 499.0, false), 0.0, "it keeps a reserve");
        assert!(score(0.7, 5000.0, true) < score(0.7, 5000.0, false), "wars come first");
    }
}
