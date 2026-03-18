use super::{Decision, DecisionContext};
use crate::model::diplomacy::{RelationStatus, Treaty, TreatyType};
use crate::model::faction::FactionId;
use crate::simulation::turn::TickResult;
use crate::GameState;
use rand::rngs::SmallRng;

// ── Seek defensive alliance ───────────────────────────────────────────────────

struct SeekAlliance {
    actor: FactionId,
    partner: FactionId,
}

impl Decision for SeekAlliance {
    fn score(&self, ctx: &DecisionContext) -> f32 {
        let partner = match ctx.factions.get(&self.partner) {
            Some(f) => f,
            None => return 0.0,
        };

        // Never ally with a declared rival or current enemy
        if ctx.actor.rivals.contains(&self.partner)
            || ctx.diplomacy.are_at_war(ctx.actor_id, &self.partner)
            || ctx.diplomacy.are_allied(ctx.actor_id, &self.partner)
        {
            return 0.0;
        }

        // Only seek allies when genuinely threatened: active wars, low stability,
        // or a mutual rival (someone who threatens both of us)
        let has_mutual_threat = ctx.actor.rivals.iter().any(|rival| {
            partner.rivals.contains(rival)
                || ctx.diplomacy.are_at_war(rival, &self.partner)
        });
        let under_pressure =
            ctx.actor_war_count > 0 || ctx.actor.stability < 0.55 || has_mutual_threat;
        if !under_pressure {
            return 0.0;
        }

        // Partner must be solvent and stable — a bankrupt ally is a liability
        if partner.is_bankrupt || partner.stability < 0.50 {
            return 0.0;
        }

        // Urgency scales with number of shared rivals
        let shared_rivals = ctx
            .actor
            .rivals
            .iter()
            .filter(|r| partner.rivals.contains(r))
            .count() as f32;

        0.3 + shared_rivals * 0.2
    }

    fn execute(
        self: Box<Self>,
        state: &mut GameState,
        result: &mut TickResult,
        _rng: &mut SmallRng,
    ) {
        let treaty_id = state.diplomacy.next_treaty_id();
        let treaty = Treaty {
            id: treaty_id.clone(),
            treaty_type: TreatyType::DefensiveAlliance,
            parties: vec![self.actor.clone(), self.partner.clone()],
            signed_turn: state.date.absolute_tick(),
            expires_turn: None,
            annual_subsidy: 0.0,
        };
        state.diplomacy.treaties.insert(treaty_id, treaty);

        // Update bilateral relation
        let key = if self.actor <= self.partner {
            (self.actor.clone(), self.partner.clone())
        } else {
            (self.partner.clone(), self.actor.clone())
        };
        let rel = state.diplomacy.relations.entry(key).or_default();
        rel.status = RelationStatus::Allied;
        rel.opinion = rel.opinion.saturating_add(30).min(100);

        let actor_name = state.factions.get(&self.actor).map(|f| f.name.as_str()).unwrap_or("?");
        let partner_name = state.factions.get(&self.partner).map(|f| f.name.as_str()).unwrap_or("?");
        result.log(format!(
            "  [DIPLO] {} and {} form a defensive alliance.",
            actor_name, partner_name
        ));
    }

    fn label(&self) -> String {
        format!("seeks defensive alliance with {}", self.partner)
    }
}

// ── Improve relations ─────────────────────────────────────────────────────────

struct ImproveRelations {
    actor: FactionId,
    target: FactionId,
}

impl Decision for ImproveRelations {
    fn score(&self, ctx: &DecisionContext) -> f32 {
        let rel = ctx.diplomacy.relation(ctx.actor_id, &self.target);
        // Only worthwhile if relations are hostile or we want to build toward ally
        match rel.status {
            RelationStatus::HostileNeutral if rel.opinion < -20 => 0.25,
            RelationStatus::Neutral if ctx.actor.rivals.contains(&self.target) => 0.0, // don't appease rivals
            RelationStatus::FriendlyNeutral => 0.1, // nudge toward alliance
            _ => 0.0,
        }
    }

    fn execute(
        self: Box<Self>,
        state: &mut GameState,
        _result: &mut TickResult,
        _rng: &mut SmallRng,
    ) {
        let key = if self.actor <= self.target {
            (self.actor.clone(), self.target.clone())
        } else {
            (self.target.clone(), self.actor.clone())
        };
        let rel = state.diplomacy.relations.entry(key).or_default();
        rel.opinion = (rel.opinion + 5).min(100);
        // Upgrade status if opinion crosses thresholds
        rel.status = opinion_to_status(rel.opinion);
    }

    fn label(&self) -> String {
        format!("improves relations with {}", self.target)
    }
}

fn opinion_to_status(opinion: i32) -> RelationStatus {
    match opinion {
        60.. => RelationStatus::Allied,
        20..=59 => RelationStatus::FriendlyNeutral,
        -19..=19 => RelationStatus::Neutral,
        -59..=-20 => RelationStatus::HostileNeutral,
        _ => RelationStatus::AtWar,
    }
}

// ── Candidate generation ──────────────────────────────────────────────────────

pub fn candidates(ctx: &DecisionContext) -> Vec<Box<dyn Decision>> {
    // Diplomacy is evaluated only every 4 ticks per faction to avoid O(n²)
    // candidate explosion and noisy alliance spam every season.
    if ctx.tick % 4 != (ctx.actor_id.0.len() % 4) as u32 {
        return Vec::new();
    }

    let mut out: Vec<Box<dyn Decision>> = Vec::new();

    for (fid, _faction) in ctx.factions {
        if fid == ctx.actor_id {
            continue;
        }
        if ctx.diplomacy.are_at_war(ctx.actor_id, fid) {
            continue;
        }

        out.push(Box::new(SeekAlliance {
            actor: ctx.actor_id.clone(),
            partner: fid.clone(),
        }));
        out.push(Box::new(ImproveRelations {
            actor: ctx.actor_id.clone(),
            target: fid.clone(),
        }));
    }

    out
}
