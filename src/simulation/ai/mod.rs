//! Utility AI framework.
//!
//! The AI pipeline is intentionally problem-agnostic:
//!
//! 1. A `DecisionContext` is built from a read-only snapshot of the world state
//!    for a single actor.
//! 2. Each module (`military`, `diplomacy`, `economics`, `colonial`) produces a
//!    `Vec<Box<dyn Decision>>` of candidates for that actor.
//! 3. The framework scores every candidate, selects the highest-scoring ones, then
//!    releases the read borrow and executes them in a separate mutable pass.
//!
//! Adding new behaviour means adding a new `Decision` impl — nothing else changes.

pub mod colonial;
pub mod diplomacy;
pub mod economics;
pub mod military;

use crate::data::adjacency::SubregionAdjacency;
use crate::model::diplomacy::DiplomacyState;
use crate::model::faction::{Faction, FactionId};
use crate::model::military::Army;
use crate::model::province::{Province, ProvinceId};
use crate::simulation::turn::TickResult;
use crate::GameState;
use rand::rngs::SmallRng;
use std::collections::BTreeMap;

// ── Decision trait ─────────────────────────────────────────────────────────────

/// A candidate action for an AI actor.
///
/// Scoring is pure and read-only; execution owns the decision and may mutate
/// game state.  The two-phase design lets us collect and rank all options before
/// committing to any of them.
pub trait Decision {
    /// How desirable is this action right now?  0.0 = never; higher = more urgent.
    /// Values are relative — they are only compared against each other.
    fn score(&self, ctx: &DecisionContext) -> f32;

    /// Carry out the decision.  Called with the state fully unlocked for mutation.
    fn execute(
        self: Box<Self>,
        state: &mut GameState,
        result: &mut TickResult,
        rng: &mut SmallRng,
    );

    /// Short human-readable label used in log messages.
    fn label(&self) -> String;
}

// ── Decision context ──────────────────────────────────────────────────────────

/// Read-only snapshot of the world from one actor's perspective.
/// Pre-computes a few commonly needed derived values so individual `Decision`
/// implementations don't repeat the same filtering work.
pub struct DecisionContext<'a> {
    pub actor_id: &'a FactionId,
    pub actor: &'a Faction,
    pub provinces: &'a BTreeMap<ProvinceId, Province>,
    pub factions: &'a BTreeMap<FactionId, Faction>,
    pub diplomacy: &'a DiplomacyState,
    pub adjacency: &'a SubregionAdjacency,
    /// All standing armies in the world.
    pub armies: &'a [Army],
    /// All fleets at sea.
    pub fleets: &'a [crate::model::military::Fleet],
    pub tick: u32,
    /// Provinces this actor currently controls (pre-filtered for convenience).
    pub actor_provinces: Vec<&'a Province>,
    /// Number of wars the actor is currently involved in.
    pub actor_war_count: usize,
}

impl<'a> DecisionContext<'a> {
    /// Build a context for `actor_id`.  Returns `None` if the faction no longer
    /// exists (e.g. was just destroyed).
    pub fn new(actor_id: &'a FactionId, state: &'a GameState) -> Option<Self> {
        let actor = state.factions.get(actor_id)?;
        let actor_provinces: Vec<&Province> = state
            .provinces
            .values()
            .filter(|p| p.is_controlled_by(actor_id))
            .collect();
        let actor_war_count = state
            .diplomacy
            .wars
            .values()
            .filter(|w| {
                w.attackers.contains(actor_id) || w.defenders.contains(actor_id)
            })
            .count();
        Some(Self {
            actor_id,
            actor,
            provinces: &state.provinces,
            factions: &state.factions,
            diplomacy: &state.diplomacy,
            adjacency: &state.adjacency,
            armies: &state.armies,
            fleets: &state.fleets,
            tick: state.date.absolute_tick(),
            actor_provinces,
            actor_war_count,
        })
    }

    /// Total field-army power of a faction.
    pub fn army_power_of(&self, fid: &FactionId) -> f32 {
        self.armies
            .iter()
            .filter(|a| &a.owner == fid)
            .map(|a| a.total_power())
            .sum()
    }

    /// Number of standing armies a faction has.
    pub fn army_count_of(&self, fid: &FactionId) -> usize {
        self.armies.iter().filter(|a| &a.owner == fid).count()
    }

    /// Combined field-army power of all factions currently at war with the actor.
    pub fn enemy_army_power(&self) -> f32 {
        let mut enemies = std::collections::BTreeSet::new();
        for w in self.diplomacy.wars.values() {
            if w.attackers.contains(self.actor_id) {
                enemies.extend(w.defenders.iter());
            } else if w.defenders.contains(self.actor_id) {
                enemies.extend(w.attackers.iter());
            }
        }
        enemies.into_iter().map(|fid| self.army_power_of(fid)).sum()
    }
}

// ── Main entry point ──────────────────────────────────────────────────────────

/// Run the AI decision pipeline for all factions, then advance all active wars.
pub fn decide(state: &mut GameState, result: &mut TickResult, rng: &mut SmallRng) {
    let faction_ids: Vec<FactionId> = state.factions.keys().cloned().collect();

    for fid in &faction_ids {
        decide_for(fid, state, result, rng);
    }

    // Advance all active wars (separate from per-faction decisions)
    let armies = std::mem::take(&mut state.armies);
    crate::simulation::war::tick_wars(
        &mut state.diplomacy,
        &mut state.factions,
        &mut state.provinces,
        &armies,
        &state.adjacency,
        &mut result.log,
        rng,
        state.date.absolute_tick(),
    );
    state.armies = armies;
}

/// Run the full scoring → selection → execution pipeline for one actor.
fn decide_for(
    actor_id: &FactionId,
    state: &mut GameState,
    result: &mut TickResult,
    rng: &mut SmallRng,
) {
    // ── Phase 1: score candidates (read-only borrow of state) ─────────────────
    let chosen: Vec<(Box<dyn Decision>, f32)> = {
        let ctx = match DecisionContext::new(actor_id, state) {
            Some(c) => c,
            None => return,
        };

        let mut candidates: Vec<Box<dyn Decision>> = Vec::new();
        candidates.extend(military::candidates(&ctx, rng));
        candidates.extend(diplomacy::candidates(&ctx));
        candidates.extend(economics::candidates(&ctx));
        candidates.extend(colonial::candidates(&ctx));

        let mut scored: Vec<(Box<dyn Decision>, f32)> = candidates
            .into_iter()
            .map(|d| {
                let s = d.score(&ctx);
                (d, s)
            })
            .filter(|(_, s)| *s > 0.0)
            .collect();

        // Best decisions first; cap at 3 per faction per tick to avoid runaway AI
        scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        scored.truncate(3);
        scored
        // ctx dropped here — read borrow on state released
    };

    // ── Phase 2: execute (mutable borrow of state) ────────────────────────────
    for (decision, _score) in chosen {
        decision.execute(state, result, rng);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;

    #[test]
    fn a_context_knows_its_own_lands_and_wars() {
        let mut state = world_1680();
        let count = |s: &GameState| DecisionContext::new(&fid("france"), s).unwrap().actor_war_count;
        assert_eq!(count(&state), 0);
        start_war(&mut state.diplomacy, "france", "spain");
        start_war(&mut state.diplomacy, "england", "france");
        start_war(&mut state.diplomacy, "russia", "ottoman");
        assert_eq!(count(&state), 2);
        let france = fid("france");
        let ctx = DecisionContext::new(&france, &state).unwrap();
        assert_eq!(ctx.actor_provinces.len(), state.province_count(&fid("france")));
    }

    #[test]
    fn the_dead_make_no_decisions() {
        assert!(DecisionContext::new(&fid("narnia"), &world_1680()).is_none());
    }

    #[test]
    fn army_power_is_totalled_by_owner_and_by_enmity() {
        let mut state = world_1680();
        start_war(&mut state.diplomacy, "france", "spain");
        start_war(&mut state.diplomacy, "england", "france");
        state.armies = vec![
            an_army(1, "france", "ile_de_france", 3, 1.0),
            an_army(2, "france", "ile_de_france", 2, 1.0),
            an_army(3, "spain", "aragon", 4, 1.0),
            an_army(4, "england", "wales", 6, 1.0),
            an_army(5, "russia", "muscovy", 50, 1.0),
        ];
        let france = fid("france");
        let ctx = DecisionContext::new(&france, &state).unwrap();
        assert_eq!(ctx.army_power_of(&fid("france")), 5.0);
        assert_eq!(ctx.army_count_of(&fid("france")), 2);
        assert_eq!(ctx.enemy_army_power(), 10.0, "Spain and England, not Russia");
    }

    #[test]
    fn a_state_takes_at_most_three_decisions_a_season() {
        let mut state = world_1680();
        let mut rng = seeded(1);
        for id in state.factions.keys().cloned().collect::<Vec<_>>() {
            let mut result = TickResult::default();
            decide_for(&id, &mut state, &mut result, &mut rng);
            let headlines = result.log.iter().filter(|l| l.starts_with("  [") || l.starts_with("  ***")).count();
            assert!(headlines <= 3, "{id}: {:?}", result.log);
        }
    }
}
