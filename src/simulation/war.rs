use crate::data::adjacency::SubregionAdjacency;
use crate::model::diplomacy::{CasusBelli, DiplomacyState, RelationStatus, War};
use crate::model::faction::{Faction, FactionId};
use crate::model::province::Province;
use crate::model::sea_zone::SeaZoneId;
use rand::rngs::SmallRng;
use rand::Rng;
use std::collections::BTreeMap;

// ── War motivation ────────────────────────────────────────────────────────────

/// What drove a war declaration — used in log messages.
pub struct WarMotivation {
    pub casus_belli: CasusBelli,
    pub reason: &'static str,
}

// ── War declaration ───────────────────────────────────────────────────────────

/// Consider whether `attacker` should declare war on any faction this tick.
/// Returns (attacker_id, defender_id, motivation) if a war is declared.
pub fn consider_declaring_war(
    attacker_id: &FactionId,
    factions: &BTreeMap<FactionId, Faction>,
    diplomacy: &DiplomacyState,
    provinces: &BTreeMap<crate::model::province::ProvinceId, Province>,
    adjacency: &SubregionAdjacency,
    rng: &mut SmallRng,
) -> Option<(FactionId, FactionId, WarMotivation)> {
    let attacker = factions.get(attacker_id)?;

    // Preconditions: must be stable and solvent with enough treasury to wage war
    if attacker.is_bankrupt || attacker.stability < 0.55 || attacker.treasury < 500.0 {
        return None;
    }

    // Don't go to war if already fighting 2+ wars
    let active_wars = diplomacy
        .wars
        .values()
        .filter(|w| w.attackers.contains(attacker_id) || w.defenders.contains(attacker_id))
        .count();
    if active_wars >= 2 {
        return None;
    }

    // Score each potential target and pick the highest-probability one
    let mut best: Option<(FactionId, f32, WarMotivation)> = None;

    for (target_id, target) in factions {
        if target_id == attacker_id
            || diplomacy.are_at_war(attacker_id, target_id)
            || diplomacy.are_allied(attacker_id, target_id)
        {
            continue;
        }

        // Target must be in a plausible power range: 15–85% of attacker's treasury
        if target.treasury < attacker.treasury * 0.15
            || target.treasury > attacker.treasury * 0.85
            || target.treasury < 200.0
            || target.is_bankrupt
        {
            continue;
        }

        // Geographic filter: only fight neighbours (land adjacency or shared sea zone)
        if !are_geographic_neighbors(attacker_id, target_id, provinces, adjacency) {
            continue;
        }

        let (prob, motivation) = war_probability(attacker, attacker_id, target, target_id, diplomacy);

        if best.as_ref().map(|(_, p, _)| prob > *p).unwrap_or(true) {
            best = Some((target_id.clone(), prob, motivation));
        }
    }

    let (target_id, prob, motivation) = best?;

    if rng.gen::<f32>() > prob {
        return None;
    }

    Some((attacker_id.clone(), target_id, motivation))
}

// ── Geographic adjacency ──────────────────────────────────────────────────────

/// Returns true if `a` and `b` are geographic neighbours — either:
/// - any of a's provinces shares a subregion (or a land-adjacent subregion)
///   with any of b's provinces, OR
/// - any of a's port provinces shares a sea zone with any of b's port provinces.
///
/// This prevents wars between factions with no plausible way to fight each other
/// (e.g. Poland vs. Cherokee).
fn are_geographic_neighbors(
    a_id: &FactionId,
    b_id: &FactionId,
    provinces: &BTreeMap<crate::model::province::ProvinceId, Province>,
    adjacency: &SubregionAdjacency,
) -> bool {
    let a_provs: Vec<&Province> = provinces
        .values()
        .filter(|p| p.state.controller.as_ref() == Some(a_id))
        .collect();
    let b_provs: Vec<&Province> = provinces
        .values()
        .filter(|p| p.state.controller.as_ref() == Some(b_id))
        .collect();

    // Collect sea zones for each side (only ports matter for naval reach)
    let a_sea: Vec<&SeaZoneId> = a_provs
        .iter()
        .flat_map(|p| p.sea_zone_access.iter())
        .collect();
    let b_sea: Vec<&SeaZoneId> = b_provs
        .iter()
        .flat_map(|p| p.sea_zone_access.iter())
        .collect();

    // Sea adjacency: share any sea zone
    for az in &a_sea {
        if b_sea.contains(az) {
            return true;
        }
    }

    // Land adjacency: any province pair in adjacent subregions
    for ap in &a_provs {
        for bp in &b_provs {
            if adjacency.are_adjacent(&ap.subregion, &bp.subregion) {
                return true;
            }
        }
    }

    false
}

/// Compute the per-tick probability of `attacker` declaring war on `target`,
/// along with the primary motivation.
fn war_probability(
    attacker: &Faction,
    attacker_id: &FactionId,
    target: &Faction,
    target_id: &FactionId,
    diplomacy: &DiplomacyState,
) -> (f32, WarMotivation) {
    // Base: aggression × government militarism
    // An average faction (aggression 0.5, AbsoluteMonarchy = 1.3) gets ~0.39%/tick
    // A very aggressive rival scenario can reach ~3–4%/tick (roughly once every 1–2 years)
    let base = 0.006 * attacker.aggression * attacker.government_type.war_aggression_modifier();

    // Rival bonus: declared historical enmity triples the probability
    let is_rival = attacker.rivals.contains(target_id);
    let rival_mult = if is_rival { 3.0 } else { 1.0 };

    // Faith tension: cross-tradition wars (Christian vs Muslim, etc.) are more likely
    let faith_mult = attacker.primary_faith.war_tension(target.primary_faith);

    // Government ideology: autocracies vs republics have more tension; republics vs republics less
    let gov_mult = attacker.government_type.ideological_tension(target.government_type);

    // Opinion: hostile opinion directly increases war chance
    let opinion = diplomacy.relation(attacker_id, target_id).opinion;
    let opinion_mult = 1.0 + (-opinion).max(0) as f32 / 100.0;

    let prob = base * rival_mult * faith_mult * gov_mult * opinion_mult;

    // Primary casus belli (determines the narrative)
    let (casus_belli, reason) = if is_rival {
        (CasusBelli::BalanceOfPower, "citing longstanding rivalry")
    } else if faith_mult >= 1.6 {
        (CasusBelli::BalanceOfPower, "citing religious differences")
    } else if opinion < -30 {
        (CasusBelli::BalanceOfPower, "citing hostile relations")
    } else {
        (CasusBelli::BalanceOfPower, "citing territorial ambition")
    };

    (prob, WarMotivation { casus_belli, reason })
}

/// Actually declare war between attacker and defender.
pub fn declare_war(
    attacker_id: FactionId,
    defender_id: FactionId,
    motivation: WarMotivation,
    diplomacy: &mut DiplomacyState,
    factions: &BTreeMap<FactionId, Faction>,
    log: &mut Vec<String>,
    current_tick: u32,
) {
    let attacker_name = factions
        .get(&attacker_id)
        .map(|f| f.name.as_str())
        .unwrap_or("Unknown");
    let defender_name = factions
        .get(&defender_id)
        .map(|f| f.name.as_str())
        .unwrap_or("Unknown");

    log.push(format!(
        "  *** WAR: {} declares war on {} — {}! ***",
        attacker_name, defender_name, motivation.reason
    ));

    let war_id = diplomacy.next_war_id();
    let war = War {
        id: war_id.clone(),
        name: format!("{} vs. {} War", attacker_name, defender_name),
        attackers: vec![attacker_id.clone()],
        defenders: vec![defender_id.clone()],
        started_turn: current_tick,
        casus_belli: motivation.casus_belli,
        war_score: 0,
    };

    // Update bilateral relation
    let key = if attacker_id <= defender_id {
        (attacker_id.clone(), defender_id.clone())
    } else {
        (defender_id.clone(), attacker_id.clone())
    };
    let rel = diplomacy.relations.entry(key).or_default();
    rel.status = RelationStatus::AtWar;
    rel.opinion -= 50;

    diplomacy.wars.insert(war_id, war);
}

// ── War tick ──────────────────────────────────────────────────────────────────

/// Advance all active wars: update war scores and check for peace.
pub fn tick_wars(
    diplomacy: &mut DiplomacyState,
    factions: &mut BTreeMap<FactionId, Faction>,
    log: &mut Vec<String>,
    rng: &mut SmallRng,
    current_tick: u32,
) {
    let war_ids: Vec<_> = diplomacy.wars.keys().cloned().collect();

    for war_id in war_ids {
        let war = match diplomacy.wars.get_mut(&war_id) {
            Some(w) => w,
            None => continue,
        };

        // Simplified war progression: drift war score based on relative strength
        let attacker_strength: f32 = war
            .attackers
            .iter()
            .filter_map(|id| factions.get(id))
            .map(|f| f.manpower as f32 * f.stability)
            .sum();

        let defender_strength: f32 = war
            .defenders
            .iter()
            .filter_map(|id| factions.get(id))
            .map(|f| f.manpower as f32 * f.stability)
            .sum();

        let total = (attacker_strength + defender_strength).max(1.0);
        let balance = (attacker_strength - defender_strength) / total; // -1 to +1

        // War score drifts +/- based on strength balance, with randomness
        let drift = balance * 3.0 + rng.gen_range(-2.0_f32..2.0);
        war.war_score = (war.war_score as f32 + drift).clamp(-100.0, 100.0) as i32;

        // War exhaustion cost
        for fid in war.attackers.iter().chain(war.defenders.iter()) {
            if let Some(f) = factions.get_mut(fid) {
                f.treasury -= f.manpower as f32 * 0.001; // small war drain
                f.stability = (f.stability - 0.0005).max(if f.is_bankrupt { 0.0 } else { 0.1 });
            }
        }

        // Check for peace
        let duration = current_tick.saturating_sub(war.started_turn);
        let attacker_wins = war.war_score >= 60;
        let defender_wins = war.war_score <= -60;
        let exhaustion_peace = duration >= 60; // 15 years max

        if attacker_wins || defender_wins || exhaustion_peace {
            let outcome = if attacker_wins {
                "attacker victory"
            } else if defender_wins {
                "defender victory"
            } else {
                "exhaustion peace"
            };

            let war_name = war.name.clone();
            log.push(format!("  [PEACE] {} ends — {}.", war_name, outcome));

            // Normalise relations
            for a in &war.attackers.clone() {
                for d in &war.defenders.clone() {
                    let key = if a <= d { (a.clone(), d.clone()) } else { (d.clone(), a.clone()) };
                    let rel = diplomacy.relations.entry(key).or_default();
                    rel.status = RelationStatus::HostileNeutral;
                    rel.opinion = -30;
                }
            }

            diplomacy.wars.remove(&war_id);
        }
    }
}
