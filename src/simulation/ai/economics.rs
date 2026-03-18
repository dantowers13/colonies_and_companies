use super::{Decision, DecisionContext};
use crate::model::faction::FactionId;
use crate::simulation::turn::TickResult;
use crate::GameState;
use rand::rngs::SmallRng;

// ── Raise tariffs ─────────────────────────────────────────────────────────────

struct RaiseTariffs {
    actor: FactionId,
}

impl Decision for RaiseTariffs {
    fn score(&self, ctx: &DecisionContext) -> f32 {
        if ctx.actor.is_bankrupt {
            return 0.0; // No credit left — tariffs won't save them
        }
        let threshold = 80.0 * ctx.actor_provinces.len().max(1) as f32;
        // Urgency proportional to how far below the threshold treasury has fallen
        let shortfall = (threshold - ctx.actor.treasury) / threshold;
        shortfall.max(0.0)
    }

    fn execute(
        self: Box<Self>,
        state: &mut GameState,
        result: &mut TickResult,
        _rng: &mut SmallRng,
    ) {
        if let Some(f) = state.factions.get_mut(&self.actor) {
            for policy in f.trade_policies.values_mut() {
                if policy.import_tariff < 0.35 {
                    policy.import_tariff = (policy.import_tariff + 0.02).min(0.35);
                }
            }
        }
        // Only surface log entry for multi-province factions worth watching
        if ctx_province_count(state, &self.actor) >= 2 {
            let name = state.factions.get(&self.actor).map(|f| f.name.as_str()).unwrap_or("?");
            let treasury = state.factions.get(&self.actor).map(|f| f.treasury).unwrap_or(0.0);
            result.log(format!("  [ECON] {} raises tariffs (treasury {:.0}g)", name, treasury));
        }
    }

    fn label(&self) -> String {
        "raises import tariffs".into()
    }
}

// ── Lower tariffs ─────────────────────────────────────────────────────────────

struct LowerTariffs {
    actor: FactionId,
}

impl Decision for LowerTariffs {
    fn score(&self, ctx: &DecisionContext) -> f32 {
        let threshold = 80.0 * ctx.actor_provinces.len().max(1) as f32;
        // Lower tariffs when flush with cash (stimulates trade volume long-term)
        let surplus = (ctx.actor.treasury - threshold * 2.0) / threshold;
        surplus.max(0.0) * 0.3 // Lower priority than raising when poor
    }

    fn execute(
        self: Box<Self>,
        state: &mut GameState,
        _result: &mut TickResult,
        _rng: &mut SmallRng,
    ) {
        if let Some(f) = state.factions.get_mut(&self.actor) {
            for policy in f.trade_policies.values_mut() {
                if policy.import_tariff > 0.05 {
                    policy.import_tariff = (policy.import_tariff - 0.01).max(0.05);
                }
            }
        }
    }

    fn label(&self) -> String {
        "lowers import tariffs (surplus)".into()
    }
}

// ── Invest in province ────────────────────────────────────────────────────────

struct InvestInProvince {
    actor: FactionId,
}

impl Decision for InvestInProvince {
    fn score(&self, ctx: &DecisionContext) -> f32 {
        // Only invest when genuinely cash-rich relative to empire size, and
        // only once every 8 ticks (seasonal investment rhythm, not every tick).
        let threshold = 800.0 + ctx.actor_provinces.len() as f32 * 200.0;
        let flush = ctx.actor.treasury > threshold;
        let right_season = ctx.tick % 8 == 0;
        let has_underdeveloped = ctx
            .actor_provinces
            .iter()
            .any(|p| p.state.development.0 < 3);
        if flush && right_season && has_underdeveloped { 0.4 } else { 0.0 }
    }

    fn execute(
        self: Box<Self>,
        state: &mut GameState,
        result: &mut TickResult,
        _rng: &mut SmallRng,
    ) {
        use crate::model::province::Tier;

        // Pick the lowest-development province and invest there
        let target = state
            .provinces
            .iter()
            .filter(|(_, p)| p.state.controller.as_ref() == Some(&self.actor))
            .min_by_key(|(_, p)| p.state.development.0 as u32)
            .map(|(id, p)| (id.clone(), p.name.clone(), p.state.development.0));

        if let Some((pid, name, dev)) = target {
            if dev < 5 {
                let cost = 200.0 + dev as f32 * 100.0;
                if let Some(f) = state.factions.get_mut(&self.actor) {
                    if f.treasury >= cost {
                        f.treasury -= cost;
                        let fname = f.name.clone();
                        if let Some(p) = state.provinces.get_mut(&pid) {
                            p.state.development = Tier::new((dev + 1).min(5));
                            result.log(format!(
                                "  [ECON] {} invests in {} (dev {} → {})",
                                fname, name, dev, dev + 1
                            ));
                        }
                    }
                }
            }
        }
    }

    fn label(&self) -> String {
        "invests in province development".into()
    }
}

// ── Helpers ───────────────────────────────────────────────────────────────────

fn ctx_province_count(state: &GameState, actor: &FactionId) -> usize {
    state.provinces.values().filter(|p| p.state.controller.as_ref() == Some(actor)).count()
}

// ── Candidate generation ──────────────────────────────────────────────────────

pub fn candidates(ctx: &DecisionContext) -> Vec<Box<dyn Decision>> {
    vec![
        Box::new(RaiseTariffs { actor: ctx.actor_id.clone() }),
        Box::new(LowerTariffs { actor: ctx.actor_id.clone() }),
        Box::new(InvestInProvince { actor: ctx.actor_id.clone() }),
    ]
}
