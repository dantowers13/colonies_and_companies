use super::{Decision, DecisionContext};
use crate::model::diplomacy::WarId;
use crate::model::faction::FactionId;
use crate::simulation::turn::TickResult;
use crate::simulation::war::{self, WarMotivation};
use crate::GameState;
use rand::rngs::SmallRng;

// ── Declare war ───────────────────────────────────────────────────────────────

struct DeclareWar {
    attacker: FactionId,
    defender: FactionId,
    motivation: WarMotivation,
}

impl Decision for DeclareWar {
    fn score(&self, ctx: &DecisionContext) -> f32 {
        // Urgency scales with aggression, penalised for each ongoing war
        let war_penalty = ctx.actor_war_count as f32 * 0.3;
        (ctx.actor.aggression - war_penalty).max(0.0)
    }

    fn execute(
        self: Box<Self>,
        state: &mut GameState,
        result: &mut TickResult,
        _rng: &mut SmallRng,
    ) {
        war::declare_war(
            self.attacker,
            self.defender,
            self.motivation,
            &mut state.diplomacy,
            &state.factions,
            &mut result.log,
            state.date.absolute_tick(),
        );
    }

    fn label(&self) -> String {
        format!("declares war on {}", self.defender)
    }
}

// ── Sue for peace ─────────────────────────────────────────────────────────────

struct SueForPeace {
    war_id: WarId,
    war_name: String,
}

impl Decision for SueForPeace {
    fn score(&self, ctx: &DecisionContext) -> f32 {
        // Urgency: overextension (multiple wars), bankruptcy, low stability
        let overextension = (ctx.actor_war_count as f32 - 1.0).max(0.0) * 0.25;
        let bankruptcy_bonus = if ctx.actor.is_bankrupt { 0.6 } else { 0.0 };
        let low_stability = (0.5 - ctx.actor.stability).max(0.0);
        overextension + bankruptcy_bonus + low_stability
    }

    fn execute(
        self: Box<Self>,
        state: &mut GameState,
        result: &mut TickResult,
        _rng: &mut SmallRng,
    ) {
        war::end_war_status_quo(&self.war_id, &mut state.diplomacy, &mut result.log);
    }

    fn label(&self) -> String {
        format!("sues for peace in {}", self.war_name)
    }
}

// ── Candidate generation ──────────────────────────────────────────────────────

pub fn candidates(ctx: &DecisionContext, rng: &mut SmallRng) -> Vec<Box<dyn Decision>> {
    let mut out: Vec<Box<dyn Decision>> = Vec::new();

    // War declaration — precondition checks delegated to the war module
    if let Some((atk, def, motivation)) = war::consider_declaring_war(
        ctx.actor_id,
        ctx.factions,
        ctx.diplomacy,
        ctx.provinces,
        ctx.adjacency,
        rng,
    ) {
        out.push(Box::new(DeclareWar { attacker: atk, defender: def, motivation }));
    }

    // Sue for peace on wars the actor is losing badly
    for (war_id, war) in &ctx.diplomacy.wars {
        let on_losing_side = (war.attackers.contains(ctx.actor_id) && war.war_score < -60)
            || (war.defenders.contains(ctx.actor_id) && war.war_score > 60);
        if on_losing_side {
            out.push(Box::new(SueForPeace {
                war_id: war_id.clone(),
                war_name: war.name.clone(),
            }));
        }
    }

    out
}
