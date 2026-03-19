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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::adjacency::SubregionAdjacency;
    use crate::model::diplomacy::DiplomacyState;
    use crate::model::faction::{DomesticFactions, GovernmentType};
    use crate::model::province::ProvinceId;
    use crate::model::religion::Faith;
    use std::collections::BTreeMap;

    fn make_faction(id: &str, aggression: f32, is_bankrupt: bool, stability: f32) -> crate::model::faction::Faction {
        crate::model::faction::Faction {
            id: FactionId(id.into()),
            name: id.into(),
            adjective: id.into(),
            government_type: GovernmentType::AbsoluteMonarchy,
            capital: ProvinceId("cap".into()),
            treasury: 500.0,
            debt: 0.0,
            stability,
            prestige: 0.5,
            domestic_factions: DomesticFactions::default(),
            trade_policies: BTreeMap::new(),
            manpower: 1000,
            naval_manpower: 0,
            is_bankrupt,
            bankruptcy_ticks: 0,
            reputation: 0.5,
            aggression,
            primary_faith: Faith::Catholic,
            rivals: Vec::new(),
        }
    }

    #[test]
    fn declare_war_score_scales_with_aggression() {
        let fid = FactionId("attacker".into());
        let faction = make_faction("attacker", 0.7, false, 0.8);
        let mut factions = BTreeMap::new();
        factions.insert(fid.clone(), faction.clone());
        let diplomacy = DiplomacyState::default();
        let provinces = BTreeMap::new();
        let adjacency = SubregionAdjacency::default();
        let ctx = DecisionContext {
            actor_id: &fid, actor: &faction, provinces: &provinces,
            factions: &factions, diplomacy: &diplomacy, adjacency: &adjacency,
            tick: 0, actor_provinces: Vec::new(), actor_war_count: 0,
        };
        use crate::model::diplomacy::CasusBelli;
        let motivation = WarMotivation { casus_belli: CasusBelli::ColonialRivalry, reason: "test" };
        let decision = DeclareWar { attacker: fid.clone(), defender: FactionId("defender".into()), motivation };
        let score = decision.score(&ctx);
        assert!((score - 0.7).abs() < 0.001, "score should equal aggression when no wars ongoing");
    }

    #[test]
    fn declare_war_score_penalised_per_ongoing_war() {
        let fid = FactionId("attacker".into());
        let faction = make_faction("attacker", 0.5, false, 0.8);
        let mut factions = BTreeMap::new();
        factions.insert(fid.clone(), faction.clone());
        let diplomacy = DiplomacyState::default();
        let provinces = BTreeMap::new();
        let adjacency = SubregionAdjacency::default();
        // Two ongoing wars: penalty = 2 * 0.3 = 0.6 → score = max(0.5 - 0.6, 0) = 0
        let ctx = DecisionContext {
            actor_id: &fid, actor: &faction, provinces: &provinces,
            factions: &factions, diplomacy: &diplomacy, adjacency: &adjacency,
            tick: 0, actor_provinces: Vec::new(), actor_war_count: 2,
        };
        use crate::model::diplomacy::CasusBelli;
        let motivation = WarMotivation { casus_belli: CasusBelli::ColonialRivalry, reason: "test" };
        let decision = DeclareWar { attacker: fid.clone(), defender: FactionId("defender".into()), motivation };
        assert_eq!(decision.score(&ctx), 0.0, "overextended faction should not declare war");
    }

    #[test]
    fn sue_for_peace_score_high_when_bankrupt() {
        let fid = FactionId("broke".into());
        let faction = make_faction("broke", 0.5, true, 0.4);
        let mut factions = BTreeMap::new();
        factions.insert(fid.clone(), faction.clone());
        let diplomacy = DiplomacyState::default();
        let provinces = BTreeMap::new();
        let adjacency = SubregionAdjacency::default();
        let ctx = DecisionContext {
            actor_id: &fid, actor: &faction, provinces: &provinces,
            factions: &factions, diplomacy: &diplomacy, adjacency: &adjacency,
            tick: 0, actor_provinces: Vec::new(), actor_war_count: 1,
        };
        let decision = SueForPeace {
            war_id: crate::model::diplomacy::WarId(1),
            war_name: "Test War".into(),
        };
        let score = decision.score(&ctx);
        assert!(score >= 0.6, "bankrupt faction should urgently seek peace (score={})", score);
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
