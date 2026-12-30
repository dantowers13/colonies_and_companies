//! Player-initiated diplomacy: propose alliances, offer protection,
//! renounce pacts. Acceptance is deterministic and explained — the AI
//! weighs the same considerations its own alliance-seeking uses.

use crate::model::diplomacy::{Relation, RelationStatus, Treaty, TreatyType};
use crate::model::faction::FactionId;
use crate::GameState;

fn relation_key(a: &FactionId, b: &FactionId) -> (FactionId, FactionId) {
    if a <= b { (a.clone(), b.clone()) } else { (b.clone(), a.clone()) }
}

fn set_status(state: &mut GameState, a: &FactionId, b: &FactionId, status: RelationStatus, opinion_delta: i32) {
    let rel: &mut Relation = state.diplomacy.relations.entry(relation_key(a, b)).or_default();
    rel.status = status;
    rel.opinion = (rel.opinion + opinion_delta).clamp(-100, 100);
}

/// Propose a defensive alliance. The other court weighs it exactly as it
/// would its own approaches: no rivals, no enemies, room among its
/// commitments, and a reason — proximity, a shared enemy, or warm relations.
pub fn propose_alliance(
    actor: &FactionId,
    target: &FactionId,
    state: &mut GameState,
) -> Result<String, String> {
    let target_faction = state
        .factions
        .get(target)
        .ok_or_else(|| format!("No such faction '{}'.", target.0))?;
    let target_name = target_faction.name.clone();

    if actor == target {
        return Err("You cannot ally with yourself.".into());
    }
    if state.diplomacy.are_allied(actor, target) {
        return Err(format!("You are already allied with {}.", target_name));
    }
    if state.diplomacy.are_at_war(actor, target) {
        return Err(format!("You are at war with {} — sue for peace first.", target_name));
    }
    if target_faction.rivals.contains(actor) {
        return Err(format!("{} counts you among its rivals; the envoy is turned away.", target_name));
    }
    if !state.diplomacy.has_room_for_alliance(target) {
        return Err(format!("{} has no more promises to give (four alliances already).", target_name));
    }
    if !state.diplomacy.has_room_for_alliance(actor) {
        return Err("Your court has no more promises to give (four alliances already).".into());
    }

    let opinion = state.diplomacy.relation(actor, target).opinion;
    if opinion < -10 {
        return Err(format!(
            "{} is too hostile to consider it (opinion {}). Improve relations first.",
            target_name, opinion
        ));
    }
    let reachable = crate::simulation::war::are_geographic_neighbors(
        actor,
        target,
        &state.provinces,
        &state.adjacency,
    );
    let coalition = state.diplomacy.share_an_enemy(actor, target);
    if !reachable && !coalition && opinion < 40 {
        return Err(format!(
            "{} sees no way your armies could ever aid one another, and no common cause.",
            target_name
        ));
    }

    // Accepted.
    let treaty_id = state.diplomacy.next_treaty_id();
    let tick = state.date.absolute_tick();
    state.diplomacy.treaties.insert(
        treaty_id.clone(),
        Treaty {
            id: treaty_id,
            treaty_type: TreatyType::DefensiveAlliance,
            parties: vec![actor.clone(), target.clone()],
            signed_turn: tick,
            expires_turn: None,
            annual_subsidy: 0.0,
        },
    );
    set_status(state, actor, target, RelationStatus::Allied, 30);
    Ok(format!("{} accepts: a defensive alliance is signed.", target_name))
}

/// Offer protection over a micro-state (1–2 provinces). The protected owes
/// nothing; you pledge to defend them.
pub fn offer_protection(
    actor: &FactionId,
    target: &FactionId,
    state: &mut GameState,
) -> Result<String, String> {
    let target_faction = state
        .factions
        .get(target)
        .ok_or_else(|| format!("No such faction '{}'.", target.0))?;
    let target_name = target_faction.name.clone();

    if actor == target {
        return Err("You cannot protect yourself.".into());
    }
    if state.diplomacy.are_at_war(actor, target) {
        return Err(format!("You are at war with {}.", target_name));
    }
    let target_provinces = state.province_count(target);
    if target_provinces > 2 {
        return Err(format!(
            "{} is no protectorate material — it holds {} provinces and its own destiny.",
            target_name, target_provinces
        ));
    }
    let already_protected = state.diplomacy.treaties.values().any(|t| {
        t.treaty_type == TreatyType::Guarantee && t.parties.get(1) == Some(target)
    });
    if already_protected {
        return Err(format!("{} already stands under another power's guarantee.", target_name));
    }
    if state.diplomacy.relation(actor, target).opinion < -20 {
        return Err(format!("{} distrusts you too deeply to accept your shield.", target_name));
    }

    let treaty_id = state.diplomacy.next_treaty_id();
    let tick = state.date.absolute_tick();
    state.diplomacy.treaties.insert(
        treaty_id.clone(),
        Treaty {
            id: treaty_id,
            treaty_type: TreatyType::Guarantee,
            parties: vec![actor.clone(), target.clone()],
            signed_turn: tick,
            expires_turn: None,
            annual_subsidy: 0.0,
        },
    );
    set_status(state, actor, target, RelationStatus::Protectorate, 20);
    if let Some(f) = state.factions.get_mut(actor) {
        f.prestige = (f.prestige + 0.03).min(1.0);
    }
    Ok(format!("{} accepts your protection.", target_name))
}

/// Renounce an alliance or protectorate. Costs reputation — treaties are
/// meant to be kept.
pub fn renounce(
    actor: &FactionId,
    target: &FactionId,
    state: &mut GameState,
) -> Result<String, String> {
    let target_name = state
        .factions
        .get(target)
        .map(|f| f.name.clone())
        .ok_or_else(|| format!("No such faction '{}'.", target.0))?;

    let before = state.diplomacy.treaties.len();
    state.diplomacy.treaties.retain(|_, t| {
        !(matches!(t.treaty_type, TreatyType::DefensiveAlliance | TreatyType::Guarantee)
            && t.parties.contains(actor)
            && t.parties.contains(target))
    });
    if state.diplomacy.treaties.len() == before {
        return Err(format!("You have no alliance or guarantee with {}.", target_name));
    }

    set_status(state, actor, target, RelationStatus::HostileNeutral, -30);
    if let Some(f) = state.factions.get_mut(actor) {
        f.reputation = (f.reputation - 0.1).max(-1.0);
    }
    Ok(format!(
        "Your pact with {} is renounced. The courts of the world take note.",
        target_name
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;
    use std::path::Path;

    fn campaign() -> GameState {
        GameState::new_campaign(Path::new("data"), 5).expect("campaign loads")
    }

    #[test]
    fn alliance_needs_a_reason_and_acceptance_works() {
        let mut state = campaign();
        let england = FactionId("england".into());
        let qing = FactionId("qing".into());
        let portugal = FactionId("portugal".into());

        // England ↔ Qing: no reach, no shared enemy, cold opinion → refused.
        assert!(propose_alliance(&england, &qing, &mut state).is_err());

        // England ↔ Portugal: naval neighbours → accepted.
        let msg = propose_alliance(&england, &portugal, &mut state).expect("accepted");
        assert!(msg.contains("accepts"));
        assert!(state.diplomacy.are_allied(&england, &portugal));

        // Renouncing works and costs reputation.
        let rep_before = state.factions[&england].reputation;
        renounce(&england, &portugal, &mut state).expect("renounced");
        assert!(!state.diplomacy.are_allied(&england, &portugal));
        assert!(state.factions[&england].reputation < rep_before);
    }

    #[test]
    fn a_full_court_refuses_the_player_from_either_side() {
        use crate::model::diplomacy::MAX_ALLIANCES;
        let england = FactionId("england".into());
        let portugal = FactionId("portugal".into());
        for full in [&england, &portugal] {
            let mut state = campaign();
            for i in 0..MAX_ALLIANCES {
                let ally = FactionId(format!("ally_{i}"));
                set_status(&mut state, full, &ally, RelationStatus::Allied, 0);
            }
            let refusal = propose_alliance(&england, &portugal, &mut state).expect_err("no room");
            assert!(refusal.contains("no more promises"), "{refusal}");
            assert!(!state.diplomacy.are_allied(&england, &portugal));
        }
    }

    #[test]
    fn protection_is_for_micro_states_only() {
        let mut state = campaign();
        let france = FactionId("france".into());
        let spain = FactionId("spain".into());
        let monaco = FactionId("monaco".into());

        assert!(
            offer_protection(&france, &spain, &mut state).is_err(),
            "Spain is nobody's protectorate"
        );
        let msg = offer_protection(&france, &monaco, &mut state).expect("accepted");
        assert!(msg.contains("accepts"));
        // A second protector is refused.
        assert!(offer_protection(&spain, &monaco, &mut state).is_err());
    }

    #[test]
    fn nobody_allies_with_themselves_a_stranger_or_an_enemy() {
        let mut state = campaign();
        start_war(&mut state.diplomacy, "england", "portugal");
        for (target, reason) in [("england", "yourself"), ("narnia", "No such faction"), ("portugal", "at war")] {
            let refusal = propose_alliance(&fid("england"), &fid(target), &mut state).expect_err(target);
            assert!(refusal.contains(reason), "{refusal}");
        }
    }

    #[test]
    fn a_rival_turns_the_envoy_away() {
        let mut state = campaign();
        state.factions.get_mut(&fid("portugal")).unwrap().rivals = vec![fid("england")];
        let refusal = propose_alliance(&fid("england"), &fid("portugal"), &mut state).unwrap_err();
        assert!(refusal.contains("rivals"), "{refusal}");
    }

    #[test]
    fn bad_blood_blocks_an_alliance_and_warmth_spans_the_world() {
        let mut state = campaign();
        set_status(&mut state, &fid("england"), &fid("portugal"), RelationStatus::HostileNeutral, -50);
        assert!(propose_alliance(&fid("england"), &fid("portugal"), &mut state).unwrap_err().contains("hostile"));
        set_status(&mut state, &fid("england"), &fid("qing"), RelationStatus::FriendlyNeutral, 40);
        assert!(propose_alliance(&fid("england"), &fid("qing"), &mut state).is_ok());
    }

    #[test]
    fn a_shared_enemy_makes_allies_of_strangers() {
        let mut state = campaign();
        assert!(propose_alliance(&fid("england"), &fid("qing"), &mut state).is_err());
        start_war(&mut state.diplomacy, "russia", "qing");
        start_war(&mut state.diplomacy, "england", "russia");
        assert!(propose_alliance(&fid("england"), &fid("qing"), &mut state).is_ok());
    }

    #[test]
    fn the_same_alliance_is_not_signed_twice() {
        let mut state = campaign();
        propose_alliance(&fid("england"), &fid("portugal"), &mut state).unwrap();
        let again = propose_alliance(&fid("portugal"), &fid("england"), &mut state).unwrap_err();
        assert!(again.contains("already allied"), "{again}");
        assert_eq!(state.diplomacy.treaties.len(), 1);
    }

    #[test]
    fn there_is_nothing_to_renounce_without_a_pact() {
        let mut state = campaign();
        let reputation = state.factions[&fid("england")].reputation;
        assert!(renounce(&fid("england"), &fid("portugal"), &mut state).is_err());
        assert_eq!(state.factions[&fid("england")].reputation, reputation, "and no shame in asking");
    }

    #[test]
    fn a_protector_can_walk_away() {
        let mut state = campaign();
        offer_protection(&fid("france"), &fid("monaco"), &mut state).unwrap();
        renounce(&fid("france"), &fid("monaco"), &mut state).unwrap();
        assert!(state.diplomacy.treaties.is_empty());
        assert!(offer_protection(&fid("spain"), &fid("monaco"), &mut state).is_ok(), "free to choose again");
    }
}
