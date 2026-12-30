use super::{Decision, DecisionContext};
use crate::model::diplomacy::WarId;
use crate::model::faction::FactionId;
use crate::model::province::ProvinceId;
use crate::simulation::military;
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
        war::end_war_status_quo(
            &self.war_id,
            &mut state.diplomacy,
            &mut state.provinces,
            state.date.absolute_tick(),
            &mut result.log,
        );
    }

    fn label(&self) -> String {
        format!("sues for peace in {}", self.war_name)
    }
}

// ── Raise army ────────────────────────────────────────────────────────────────

struct RaiseArmy {
    faction: FactionId,
    location: ProvinceId,
}

impl Decision for RaiseArmy {
    fn score(&self, ctx: &DecisionContext) -> f32 {
        if ctx.actor_war_count > 0 {
            // At war: urgency grows when outmatched in the field
            let own = ctx.army_power_of(ctx.actor_id);
            let enemy = ctx.enemy_army_power();
            let outmatched = if own < enemy { 0.4 } else { 0.0 };
            0.5 + outmatched
        } else {
            // Peacetime standing army for wealthy, assertive powers
            0.12 * ctx.actor.aggression.max(0.3)
        }
    }

    fn execute(
        self: Box<Self>,
        state: &mut GameState,
        result: &mut TickResult,
        _rng: &mut SmallRng,
    ) {
        military::raise_army(&self.faction, self.location, state, result);
    }

    fn label(&self) -> String {
        format!("raises an army at {}", self.location)
    }
}

// ── Build fleet ───────────────────────────────────────────────────────────────

struct BuildFleet {
    faction: FactionId,
    shipyard_province: ProvinceId,
}

impl Decision for BuildFleet {
    fn score(&self, ctx: &DecisionContext) -> f32 {
        let own_fleets = ctx.fleets.iter().filter(|f| &f.owner == ctx.actor_id).count();
        if ctx.actor_war_count > 0 {
            // At war: naval power decides blockades and invasion lanes
            let enemy_fleet_power: f32 = ctx
                .diplomacy
                .enemies_of(ctx.actor_id)
                .iter()
                .flat_map(|e| ctx.fleets.iter().filter(move |f| &f.owner == e))
                .map(|f| f.total_power())
                .sum();
            let own_power: f32 = ctx
                .fleets
                .iter()
                .filter(|f| &f.owner == ctx.actor_id)
                .map(|f| f.total_power())
                .sum();
            if own_fleets < 3 || own_power < enemy_fleet_power {
                0.55
            } else {
                0.1
            }
        } else if own_fleets == 0 {
            // Peacetime standing squadron for maritime powers
            0.15
        } else {
            0.0
        }
    }

    fn execute(
        self: Box<Self>,
        state: &mut GameState,
        result: &mut TickResult,
        _rng: &mut SmallRng,
    ) {
        crate::simulation::navy::build_fleet(&self.faction, &self.shipyard_province, state, result);
    }

    fn label(&self) -> String {
        format!("lays down a fleet at {}", self.shipyard_province)
    }
}

// ── Demobilise ────────────────────────────────────────────────────────────────

struct Demobilise {
    faction: FactionId,
}

impl Decision for Demobilise {
    fn score(&self, ctx: &DecisionContext) -> f32 {
        if ctx.actor_war_count > 0 {
            return 0.0; // never demobilise mid-war
        }
        let mut score = 0.0;
        if ctx.actor.is_bankrupt {
            score += 0.7;
        }
        if ctx.actor.treasury < 300.0 {
            score += 0.35;
        }
        // Peacetime army beyond a single standing force is expensive vanity
        if ctx.army_count_of(ctx.actor_id) > 1 {
            score += 0.3;
        }
        score
    }

    fn execute(
        self: Box<Self>,
        state: &mut GameState,
        result: &mut TickResult,
        _rng: &mut SmallRng,
    ) {
        military::demobilise_weakest(&self.faction, state, result);
    }

    fn label(&self) -> String {
        "demobilises an army".to_string()
    }
}

// ── Lay up the fleet ──────────────────────────────────────────────────────────

struct DecommissionFleet {
    faction: FactionId,
}

impl Decision for DecommissionFleet {
    fn score(&self, ctx: &DecisionContext) -> f32 {
        if ctx.actor_war_count > 0 {
            return 0.0; // the fleet is needed
        }
        let fleet_count = ctx.fleets.iter().filter(|f| &f.owner == ctx.actor_id).count();
        if fleet_count == 0 {
            return 0.0;
        }
        // A navy the treasury cannot carry rots at anchor anyway — lay it up
        // before it drags the crown into bankruptcy (looking at you, Sweden).
        let mut score = 0.0;
        if ctx.actor.is_bankrupt {
            score += 0.8;
        }
        if ctx.actor.treasury < 250.0 {
            score += 0.4;
        }
        if fleet_count > 1 && ctx.actor.treasury < 600.0 {
            score += 0.25;
        }
        score
    }

    fn execute(
        self: Box<Self>,
        state: &mut GameState,
        result: &mut TickResult,
        _rng: &mut SmallRng,
    ) {
        crate::simulation::navy::decommission_weakest(&self.faction, state, result);
    }

    fn label(&self) -> String {
        "lays up a fleet".to_string()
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
            military_culture: crate::model::military::MilitaryCulture::WesternEuropean,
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
            armies: &[], fleets: &[], tick: 0, actor_provinces: Vec::new(), actor_war_count: 0,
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
            armies: &[], fleets: &[], tick: 0, actor_provinces: Vec::new(), actor_war_count: 2,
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
            armies: &[], fleets: &[], tick: 0, actor_provinces: Vec::new(), actor_war_count: 1,
        };
        let decision = SueForPeace {
            war_id: crate::model::diplomacy::WarId(1),
            war_name: "Test War".into(),
        };
        let score = decision.score(&ctx);
        assert!(score >= 0.6, "bankrupt faction should urgently seek peace (score={})", score);
    }

    /// What the AI of `actor` is willing to do, best first.
    fn agenda(state: &GameState, actor: &str) -> Vec<(String, f32)> {
        let actor = fid(actor);
        let ctx = DecisionContext::new(&actor, state).unwrap();
        let mut out: Vec<(String, f32)> = candidates(&ctx, &mut seeded(1))
            .iter()
            .map(|d| (d.label(), d.score(&ctx)))
            .filter(|(_, s)| *s > 0.0)
            .collect();
        out.sort_by(|a, b| b.1.total_cmp(&a.1));
        out
    }

    fn score_of(state: &GameState, actor: &str, label: &str) -> f32 {
        agenda(state, actor).iter().find(|(l, _)| l.starts_with(label)).map_or(0.0, |(_, s)| *s)
    }

    fn rich_france() -> GameState {
        let mut state = world_1680();
        let france = state.factions.get_mut(&fid("france")).unwrap();
        (france.treasury, france.manpower, france.naval_manpower) = (10_000.0, 100_000, 50_000);
        state
    }

    #[test]
    fn war_makes_raising_an_army_urgent_and_being_outmatched_more_so() {
        let mut state = rich_france();
        let peace = score_of(&state, "france", "raises an army");
        start_war(&mut state.diplomacy, "spain", "france");
        let war = score_of(&state, "france", "raises an army");
        state.armies = vec![an_army(1, "spain", "aragon", 5, 1.0)];
        let outmatched = score_of(&state, "france", "raises an army");
        assert!(0.0 < peace && peace < war && war < outmatched);
    }

    #[test]
    fn armies_muster_at_the_capital_or_wherever_is_left() {
        let mut state = rich_france();
        assert!(score_of(&state, "france", "raises an army at ile_de_france") > 0.0);
        state.provinces.get_mut(&pid("ile_de_france")).unwrap().state.controller = Some(fid("spain"));
        assert_eq!(score_of(&state, "france", "raises an army at ile_de_france"), 0.0);
        assert!(score_of(&state, "france", "raises an army") > 0.0);
    }

    #[test]
    fn a_peacetime_state_keeps_one_army_and_a_great_one_more_in_war() {
        let mut state = rich_france();
        state.armies = vec![an_army(1, "france", "ile_de_france", 5, 1.0)];
        assert_eq!(score_of(&state, "france", "raises an army"), 0.0);
        start_war(&mut state.diplomacy, "spain", "france");
        assert!(score_of(&state, "france", "raises an army") > 0.0);
    }

    #[test]
    fn the_army_shrinks_in_peace_never_in_war() {
        let mut state = rich_france();
        state.armies = vec![an_army(1, "france", "alsace", 5, 1.0), an_army(2, "france", "alsace", 5, 1.0)];
        assert!(score_of(&state, "france", "demobilises") > 0.0);
        start_war(&mut state.diplomacy, "spain", "france");
        assert_eq!(score_of(&state, "france", "demobilises"), 0.0);
    }

    #[test]
    fn a_single_army_is_kept_until_the_money_runs_out() {
        let mut state = rich_france();
        state.armies = vec![an_army(1, "france", "alsace", 5, 1.0)];
        assert_eq!(score_of(&state, "france", "demobilises"), 0.0);
        state.factions.get_mut(&fid("france")).unwrap().treasury = 100.0;
        let broke = score_of(&state, "france", "demobilises");
        state.factions.get_mut(&fid("france")).unwrap().is_bankrupt = true;
        assert!(0.0 < broke && broke < score_of(&state, "france", "demobilises"));
    }

    #[test]
    fn an_unaffordable_navy_is_laid_up_in_peacetime() {
        let mut state = rich_france();
        state.fleets = vec![a_fleet(1, "france", "bay_of_biscay", 6, 1.0)];
        assert_eq!(score_of(&state, "france", "lays up"), 0.0);
        state.factions.get_mut(&fid("france")).unwrap().treasury = 100.0;
        assert!(score_of(&state, "france", "lays up") > 0.0);
        start_war(&mut state.diplomacy, "spain", "france");
        assert_eq!(score_of(&state, "france", "lays up"), 0.0);
    }

    #[test]
    fn fleets_are_laid_down_for_war_or_when_there_are_none() {
        let mut state = rich_france();
        let first = score_of(&state, "france", "lays down a fleet");
        state.fleets = vec![a_fleet(1, "france", "bay_of_biscay", 6, 1.0)];
        assert!(first > 0.0);
        assert_eq!(score_of(&state, "france", "lays down a fleet"), 0.0, "one is enough in peace");
        start_war(&mut state.diplomacy, "england", "france");
        assert!(score_of(&state, "france", "lays down a fleet") > first);
        assert_eq!(score_of(&state, "tibet", "lays down a fleet"), 0.0, "Tibet has no shipyard");
    }

    #[test]
    fn only_the_losing_side_sues_for_peace() {
        let mut state = rich_france();
        let war = start_war(&mut state.diplomacy, "france", "spain");
        for faction in ["france", "spain"] {
            state.factions.get_mut(&fid(faction)).unwrap().is_bankrupt = true;
        }
        state.diplomacy.wars.get_mut(&war).unwrap().war_score = 70;
        assert!(score_of(&state, "spain", "sues for peace") > 0.0);
        assert_eq!(score_of(&state, "france", "sues for peace"), 0.0);
        state.diplomacy.wars.get_mut(&war).unwrap().war_score = 10;
        assert_eq!(score_of(&state, "spain", "sues for peace"), 0.0, "not while it is close");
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
        ctx.tick,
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

    // Raise an army — needs somewhere to muster, funds, and headroom under
    // the army cap (wartime: scales with realm size; peacetime: one standing army)
    if !ctx.actor_provinces.is_empty() && ctx.actor.treasury >= crate::simulation::military::GOLD_PER_REGIMENT * 4.0 && !ctx.actor.is_bankrupt {
        let army_count = ctx.army_count_of(ctx.actor_id);
        let cap = if ctx.actor_war_count > 0 {
            (ctx.actor_provinces.len() / 6 + 1).clamp(1, 5)
        } else {
            1
        };
        if army_count < cap {
            // Muster at the capital if held, otherwise any owned province
            let location = ctx
                .actor_provinces
                .iter()
                .find(|p| p.id == ctx.actor.capital)
                .or_else(|| ctx.actor_provinces.first())
                .map(|p| p.id.clone());
            if let Some(location) = location {
                out.push(Box::new(RaiseArmy { faction: ctx.actor_id.clone(), location }));
            }
        }
    }

    // Demobilise in peacetime when broke or oversized
    if ctx.army_count_of(ctx.actor_id) > 0 {
        out.push(Box::new(Demobilise { faction: ctx.actor_id.clone() }));
    }

    // Lay up fleets the treasury cannot carry
    if ctx.fleets.iter().any(|f| &f.owner == ctx.actor_id) {
        out.push(Box::new(DecommissionFleet { faction: ctx.actor_id.clone() }));
    }

    // Lay down a fleet at a shipyard, funds and crews permitting
    if ctx.actor.treasury >= 300.0 && ctx.actor.naval_manpower >= 200 && !ctx.actor.is_bankrupt {
        if let Some(yard) = ctx
            .actor_provinces
            .iter()
            .find(|p| p.shipyard_count() > 0 && !p.sea_zone_access.is_empty())
        {
            out.push(Box::new(BuildFleet {
                faction: ctx.actor_id.clone(),
                shipyard_province: yard.id.clone(),
            }));
        }
    }

    out
}
