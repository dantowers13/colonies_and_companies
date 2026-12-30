use super::{Decision, DecisionContext};
use crate::model::faction::FactionId;
use crate::simulation::turn::TickResult;
use crate::GameState;
use rand::rngs::SmallRng;

// ── Raise tariffs ─────────────────────────────────────────────────────────────

struct RaiseTariffs {
    actor: FactionId,
    /// Province count at decision-creation time — avoids rescanning in execute().
    province_count: usize,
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
        if self.province_count >= 2 {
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
        let right_season = ctx.tick.is_multiple_of(8);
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
            .filter(|(_, p)| p.is_controlled_by(&self.actor))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;
    use crate::data::adjacency::SubregionAdjacency;
    use crate::model::diplomacy::DiplomacyState;
    use crate::model::faction::{DomesticFactions, GovernmentType};
    use crate::model::province::ProvinceId;
    use crate::model::religion::Faith;
    use std::collections::BTreeMap;

    fn make_faction(id: &str, treasury: f32, is_bankrupt: bool) -> crate::model::faction::Faction {
        crate::model::faction::Faction {
            id: FactionId(id.into()),
            name: id.into(),
            adjective: id.into(),
            government_type: GovernmentType::AbsoluteMonarchy,
            capital: ProvinceId("cap".into()),
            treasury,
            debt: 0.0,
            stability: 0.7,
            prestige: 0.5,
            domestic_factions: DomesticFactions::default(),
            trade_policies: BTreeMap::new(),
            manpower: 1000,
            naval_manpower: 0,
            is_bankrupt,
            bankruptcy_ticks: 0,
            reputation: 0.5,
            aggression: 0.3,
            primary_faith: Faith::Catholic,
            rivals: Vec::new(),
            military_culture: crate::model::military::MilitaryCulture::WesternEuropean,
        }
    }

    #[test]
    fn raise_tariffs_urgency_when_poor() {
        let fid = FactionId("poor_nation".into());
        let faction = make_faction("poor_nation", 10.0, false);
        let mut factions = BTreeMap::new();
        factions.insert(fid.clone(), faction.clone());
        let diplomacy = DiplomacyState::default();
        let provinces = BTreeMap::new();
        let adjacency = SubregionAdjacency::default();
        let ctx = DecisionContext {
            actor_id: &fid, actor: &faction, provinces: &provinces,
            factions: &factions, diplomacy: &diplomacy, adjacency: &adjacency,
            armies: &[], fleets: &[], tick: 0, actor_provinces: Vec::new(), actor_war_count: 0,
        };
        let decision = RaiseTariffs { actor: fid.clone(), province_count: 1 };
        let score = decision.score(&ctx);
        assert!(score > 0.5, "poor faction should urgently raise tariffs (score={})", score);
    }

    #[test]
    fn raise_tariffs_zero_when_bankrupt() {
        let fid = FactionId("broke".into());
        let faction = make_faction("broke", 10.0, true);
        let mut factions = BTreeMap::new();
        factions.insert(fid.clone(), faction.clone());
        let diplomacy = DiplomacyState::default();
        let provinces = BTreeMap::new();
        let adjacency = SubregionAdjacency::default();
        let ctx = DecisionContext {
            actor_id: &fid, actor: &faction, provinces: &provinces,
            factions: &factions, diplomacy: &diplomacy, adjacency: &adjacency,
            armies: &[], fleets: &[], tick: 0, actor_provinces: Vec::new(), actor_war_count: 0,
        };
        let decision = RaiseTariffs { actor: fid.clone(), province_count: 1 };
        assert_eq!(decision.score(&ctx), 0.0, "bankrupt faction cannot raise tariffs");
    }

    use crate::model::economy::{TradeGood, TradePolicy};
    use crate::model::province::Tier;

    fn france_with(treasury: f32, tariff: f32) -> GameState {
        let mut state = world_1680();
        let france = state.factions.get_mut(&fid("france")).unwrap();
        france.treasury = treasury;
        france.trade_policies.insert(
            TradeGood::Sugar,
            TradePolicy { import_tariff: tariff, ..TradePolicy::default() },
        );
        state
    }

    fn score(state: &GameState, label: &str) -> f32 {
        let france = fid("france");
        let ctx = DecisionContext::new(&france, state).unwrap();
        let found = candidates(&ctx);
        let decision = found.iter().find(|d| d.label().starts_with(label)).unwrap();
        decision.score(&ctx)
    }

    fn sugar_tariff_after(decision: fn() -> Box<dyn Decision>, start: f32, times: usize) -> f32 {
        let mut state = france_with(0.0, start);
        for _ in 0..times {
            decision().execute(&mut state, &mut TickResult::default(), &mut seeded(1));
        }
        state.factions[&fid("france")].trade_policies[&TradeGood::Sugar].import_tariff
    }

    #[test]
    fn tariffs_go_up_when_poor_and_down_when_rich() {
        let (poor, rich) = (france_with(10.0, 0.1), france_with(100_000.0, 0.1));
        assert!(score(&poor, "raises") > 0.0 && score(&poor, "lowers") == 0.0);
        assert!(score(&rich, "raises") == 0.0 && score(&rich, "lowers") > 0.0);
    }

    #[test]
    fn tariff_changes_are_gradual_and_bounded() {
        let raise = || Box::new(RaiseTariffs { actor: fid("france"), province_count: 22 }) as Box<dyn Decision>;
        let lower = || Box::new(LowerTariffs { actor: fid("france") }) as Box<dyn Decision>;
        assert!((sugar_tariff_after(raise, 0.10, 1) - 0.12).abs() < 1e-6);
        assert!((sugar_tariff_after(raise, 0.10, 100) - 0.35).abs() < 1e-6);
        assert!((sugar_tariff_after(lower, 0.10, 1) - 0.09).abs() < 1e-6);
        assert!((sugar_tariff_after(lower, 0.10, 100) - 0.05).abs() < 1e-6);
        assert!((sugar_tariff_after(raise, 0.60, 1) - 0.60).abs() < 1e-6, "a player's higher rate stands");
    }

    #[test]
    fn investment_goes_to_the_least_developed_province() {
        let mut state = france_with(10_000.0, 0.1);
        state.provinces.get_mut(&pid("auvergne")).unwrap().state.development = Tier::new(1);
        for p in state.provinces.values_mut().filter(|p| p.id != pid("auvergne")) {
            p.state.development = Tier::new(4);
        }
        Box::new(InvestInProvince { actor: fid("france") }).execute(
            &mut state,
            &mut TickResult::default(),
            &mut seeded(1),
        );
        assert_eq!(state.provinces[&pid("auvergne")].state.development, Tier::new(2));
        assert_eq!(state.factions[&fid("france")].treasury, 9_700.0);
    }

    #[test]
    fn investment_needs_money_and_somewhere_to_spend_it() {
        let mut state = france_with(100_000.0, 0.1);
        assert!(score(&state, "invests") > 0.0);
        state.date.advance();
        assert_eq!(score(&state, "invests"), 0.0, "not every season");
        let mut state = france_with(100.0, 0.1);
        assert_eq!(score(&state, "invests"), 0.0);
        state = france_with(100_000.0, 0.1);
        for p in state.provinces.values_mut() {
            p.state.development = Tier::new(3);
        }
        assert_eq!(score(&state, "invests"), 0.0);
    }
}

// ── Candidate generation ──────────────────────────────────────────────────────

pub fn candidates(ctx: &DecisionContext) -> Vec<Box<dyn Decision>> {
    let province_count = ctx.actor_provinces.len();
    vec![
        Box::new(RaiseTariffs { actor: ctx.actor_id.clone(), province_count }),
        Box::new(LowerTariffs { actor: ctx.actor_id.clone() }),
        Box::new(InvestInProvince { actor: ctx.actor_id.clone() }),
    ]
}
