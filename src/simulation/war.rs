use crate::data::adjacency::SubregionAdjacency;
use crate::model::diplomacy::{CasusBelli, DiplomacyState, RelationStatus, War};
use crate::model::faction::{Faction, FactionId};
use crate::model::province::{GovernanceType, Province, ProvinceId};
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

/// Length of the truce imposed between belligerents when a war ends:
/// 40 seasonal ticks = 10 years. Stops rivals from re-declaring the moment
/// the ink dries and grinding a weaker power down war after war.
pub const TRUCE_TICKS: u32 = 40;

// ── War declaration ───────────────────────────────────────────────────────────

/// Consider whether `attacker` should declare war on any faction this tick.
/// Returns (attacker_id, defender_id, motivation) if a war is declared.
pub fn consider_declaring_war(
    attacker_id: &FactionId,
    factions: &BTreeMap<FactionId, Faction>,
    diplomacy: &DiplomacyState,
    provinces: &BTreeMap<crate::model::province::ProvinceId, Province>,
    adjacency: &SubregionAdjacency,
    current_tick: u32,
    rng: &mut SmallRng,
) -> Option<(FactionId, FactionId, WarMotivation)> {
    let attacker = factions.get(attacker_id)?;

    // Preconditions: must be stable and solvent with enough treasury to wage war
    if attacker.is_bankrupt || attacker.stability < 0.55 || attacker.treasury < 500.0 {
        return None;
    }

    // Haven micro-states sit outside great-power warfare entirely: they
    // neither declare wars nor get declared on — their neutrality is the
    // service everyone is buying.
    let havens = crate::model::faction::haven_states(provinces);
    if havens.contains(attacker_id) {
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

    // Attacker's reach, computed once: subregions held and sea zones touched.
    let attacker_reach: Vec<(&str, &[crate::model::sea_zone::SeaZoneId])> = provinces
        .values()
        .filter(|p| p.is_controlled_by(attacker_id))
        .map(|p| (p.subregion.as_str(), p.sea_zone_access.as_slice()))
        .collect();

    // Score each potential target and pick the highest-probability one
    let mut best: Option<(FactionId, f32, WarMotivation)> = None;

    for (target_id, target) in factions {
        if target_id == attacker_id
            || havens.contains(target_id)
            || diplomacy.are_at_war(attacker_id, target_id)
            || diplomacy.are_allied(attacker_id, target_id)
            || diplomacy.under_truce(attacker_id, target_id, current_tick)
            || diplomacy.relation(attacker_id, target_id).status == RelationStatus::Protectorate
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

        let (mut prob, motivation) = war_probability(attacker, attacker_id, target, target_id, diplomacy);

        // Wars are fought for what can actually be taken: a target whose
        // reachable holdings are peripheral colonies and trading posts is far
        // more tempting than a fortress heartland. This is what sends Britain
        // after Spain's colonies rather than into mainland France.
        let loot = reachable_loot(&attacker_reach, target_id, &target.capital, provinces, adjacency);
        prob *= (0.4 + 0.25 * loot).clamp(0.4, 1.8);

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

/// Weight of the territory a war against `target_id` could actually win:
/// reachable peripheral holdings (colonies, trading posts, company land)
/// count fully, core territory much less, the capital nothing at all.
fn reachable_loot(
    attacker_reach: &[(&str, &[crate::model::sea_zone::SeaZoneId])],
    target_id: &FactionId,
    target_capital: &ProvinceId,
    provinces: &BTreeMap<ProvinceId, Province>,
    adjacency: &SubregionAdjacency,
) -> f32 {
    let mut loot = 0.0;
    for p in provinces.values() {
        if !p.is_controlled_by(target_id) || p.id == *target_capital {
            continue;
        }
        let reachable = attacker_reach.iter().any(|(subr, zones)| {
            adjacency.are_adjacent(subr, &p.subregion)
                || zones.iter().any(|z| p.sea_zone_access.contains(z))
        });
        if !reachable {
            continue;
        }
        loot += match p.state.governance {
            GovernanceType::TradingPost
            | GovernanceType::CompanyTerritory
            | GovernanceType::CharterColony
            | GovernanceType::CrownColony => 1.0,
            GovernanceType::VassalTributary => 0.6,
            GovernanceType::CoreTerritory => 0.3,
            GovernanceType::Frontier => 0.0,
        };
    }
    loot
}

// ── Peace helpers ─────────────────────────────────────────────────────────────

use crate::model::diplomacy::WarId;

/// Force a status-quo peace for the given war (no territory changes).
/// Used when an AI faction sues for peace before the war resolves naturally.
pub fn end_war_status_quo(
    war_id: &WarId,
    diplomacy: &mut DiplomacyState,
    provinces: &mut BTreeMap<ProvinceId, Province>,
    current_tick: u32,
    log: &mut Vec<String>,
) {
    if let Some(war) = diplomacy.wars.remove(war_id) {
        for a in &war.attackers {
            for d in &war.defenders {
                let key = if a <= d {
                    (a.clone(), d.clone())
                } else {
                    (d.clone(), a.clone())
                };
                let rel = diplomacy.relations.entry(key).or_default();
                rel.status = RelationStatus::HostileNeutral;
                rel.opinion = -20;
                crate::simulation::military::clear_occupations_between(a, d, provinces);
                diplomacy.set_truce(a, d, current_tick + TRUCE_TICKS);
            }
        }
        log.push(format!("  [PEACE] {} ends — status quo (AI sue for peace).", war.name));
    }
}

// ── Geographic adjacency ──────────────────────────────────────────────────────

/// Returns true if `a` and `b` are geographic neighbours — either:
/// - any of a's provinces shares a subregion (or a land-adjacent subregion)
///   with any of b's provinces, OR
/// - any of a's port provinces shares a sea zone with any of b's port provinces.
///
/// This prevents wars between factions with no plausible way to fight each
/// other (e.g. Poland vs. Cherokee) — and, used from the diplomacy AI,
/// alliances between powers that could never assist one another.
pub(crate) fn are_geographic_neighbors(
    a_id: &FactionId,
    b_id: &FactionId,
    provinces: &BTreeMap<crate::model::province::ProvinceId, Province>,
    adjacency: &SubregionAdjacency,
) -> bool {
    let a_provs: Vec<&Province> = provinces
        .values()
        .filter(|p| p.is_controlled_by(a_id))
        .collect();
    let b_provs: Vec<&Province> = provinces
        .values()
        .filter(|p| p.is_controlled_by(b_id))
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

    // Defensive allies honour their treaties — unless they are also allied
    // to the attacker (conflicted loyalties keep them neutral).
    let mut defenders = vec![defender_id.clone()];
    for ally in diplomacy.allies_of(&defender_id) {
        if ally == attacker_id || diplomacy.are_allied(&ally, &attacker_id) {
            continue;
        }
        let ally_name = factions.get(&ally).map(|f| f.name.as_str()).unwrap_or("?");
        log.push(format!(
            "      {} honours its alliance with {} and joins the war.",
            ally_name, defender_name
        ));
        defenders.push(ally);
    }

    // Protectors answer for their charges: a Guarantee treaty obliges the
    // guarantor (parties[0]) to defend the protected state (parties[1]).
    for treaty in diplomacy.treaties.values() {
        if treaty.treaty_type != crate::model::diplomacy::TreatyType::Guarantee {
            continue;
        }
        let (Some(protector), Some(protected)) = (treaty.parties.first(), treaty.parties.get(1))
        else {
            continue;
        };
        if protected != &defender_id
            || protector == &attacker_id
            || defenders.contains(protector)
            || diplomacy.are_allied(protector, &attacker_id)
        {
            continue;
        }
        let protector_name = factions.get(protector).map(|f| f.name.as_str()).unwrap_or("?");
        log.push(format!(
            "      {} answers for its protectorate {} and joins the war.",
            protector_name, defender_name
        ));
        defenders.push(protector.clone());
    }

    let war_id = diplomacy.next_war_id();
    let war = War {
        id: war_id.clone(),
        name: format!("{} vs. {} War", attacker_name, defender_name),
        attackers: vec![attacker_id.clone()],
        defenders,
        started_turn: current_tick,
        casus_belli: motivation.casus_belli,
        war_score: 0,
    };

    // Update bilateral relations between the attacker and every defender
    for def in &war.defenders {
        let key = if attacker_id <= *def {
            (attacker_id.clone(), def.clone())
        } else {
            (def.clone(), attacker_id.clone())
        };
        let rel = diplomacy.relations.entry(key).or_default();
        rel.status = RelationStatus::AtWar;
        rel.opinion -= 50;
    }

    diplomacy.wars.insert(war_id, war);
}

// ── War tick ──────────────────────────────────────────────────────────────────

/// Advance all active wars: update war scores and check for peace.
/// When a war ends in victory, the winner may annex provinces from the loser.
pub fn tick_wars(
    diplomacy: &mut DiplomacyState,
    factions: &mut BTreeMap<FactionId, Faction>,
    provinces: &mut BTreeMap<ProvinceId, Province>,
    armies: &[crate::model::military::Army],
    adjacency: &SubregionAdjacency,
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

        // Background drift: raiding, skirmishes, naval pressure. Battles and
        // occupations (resolved in the military tick) dominate the war score;
        // this term only breaks stalemates between mismatched powers.
        //
        // Quality over mass: fielded army power (drill, doctrine, guns)
        // weighs far more than the raw manpower pool — three thousand
        // Company regulars really could beat fifty thousand at Plassey.
        let side_strength = |side: &[FactionId]| -> f32 {
            let base: f32 = side
                .iter()
                .filter_map(|id| factions.get(id))
                .map(|f| f.manpower as f32 * f.stability * 0.3)
                .sum();
            let field: f32 = armies
                .iter()
                .filter(|a| side.contains(&a.owner))
                .map(|a| a.total_power())
                .sum();
            base + field * 250.0
        };
        let attacker_strength = side_strength(&war.attackers);
        let defender_strength = side_strength(&war.defenders);

        let total = (attacker_strength + defender_strength).max(1.0);
        let balance = (attacker_strength - defender_strength) / total; // -1 to +1

        // Occupation pressure: each province one side holds of the other's
        // territory pulls the score its way.
        let mut occupation: f32 = 0.0;
        for p in provinces.values() {
            let (Some(occ), Some(ctrl)) = (&p.state.occupier, &p.state.controller) else {
                continue;
            };
            if war.attackers.contains(occ) && war.defenders.contains(ctrl) {
                occupation += 1.2;
            } else if war.defenders.contains(occ) && war.attackers.contains(ctrl) {
                occupation -= 1.2;
            }
        }
        occupation = occupation.clamp(-6.0, 6.0);

        let drift = balance * 1.0 + occupation + rng.gen_range(-1.5_f32..1.5);
        war.war_score = (war.war_score as f32 + drift).clamp(-100.0, 100.0) as i32;

        // War exhaustion cost
        for fid in war.attackers.iter().chain(war.defenders.iter()) {
            if let Some(f) = factions.get_mut(fid) {
                f.treasury -= f.manpower as f32 * 0.001;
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

            // Territory transfer on decisive victories
            let attackers = war.attackers.clone();
            let defenders = war.defenders.clone();
            let score = war.war_score;

            // Territory changes hands only between the principal belligerents —
            // allies who joined to honour a treaty neither gain nor lose land.
            if attacker_wins {
                // How many provinces to transfer: 1 normally, 2 if dominant
                let transfers = if score >= 90 { 2 } else { 1 };
                if let (Some(attacker_id), Some(defender_id)) =
                    (attackers.first(), defenders.first())
                {
                    transfer_provinces(
                        attacker_id, defender_id, transfers,
                        provinces, adjacency, factions, log,
                    );
                }
            } else if defender_wins {
                // Defender may recover a concession on crushing victory
                if score <= -85 {
                    if let (Some(defender_id), Some(attacker_id)) =
                        (defenders.first(), attackers.first())
                    {
                        transfer_provinces(
                            defender_id, attacker_id, 1,
                            provinces, adjacency, factions, log,
                        );
                    }
                }
            }
            // Exhaustion peace: status quo — no transfer

            // Normalise relations, lift occupations, and impose a truce:
            // ten years must pass before these powers may fight again.
            for a in &attackers {
                for d in &defenders {
                    let key = if a <= d { (a.clone(), d.clone()) } else { (d.clone(), a.clone()) };
                    let rel = diplomacy.relations.entry(key).or_default();
                    rel.status = RelationStatus::HostileNeutral;
                    rel.opinion = -30;
                    crate::simulation::military::clear_occupations_between(a, d, provinces);
                    diplomacy.set_truce(a, d, current_tick + TRUCE_TICKS);
                }
            }

            diplomacy.wars.remove(&war_id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;
    use crate::model::faction::{DomesticFactions, GovernmentType as Gov};
    use crate::model::province::{Climate, ProvinceState, Terrain, Tier};
    use crate::model::religion::Faith;
    use rand::SeedableRng;

    fn faction(id: &str, capital: &str) -> Faction {
        Faction {
            id: FactionId(id.into()),
            name: id.into(),
            adjective: id.into(),
            government_type: Gov::AbsoluteMonarchy,
            capital: ProvinceId(capital.into()),
            treasury: 1000.0,
            debt: 0.0,
            stability: 0.7,
            prestige: 0.5,
            domestic_factions: DomesticFactions::default(),
            trade_policies: BTreeMap::new(),
            manpower: 5000,
            naval_manpower: 0,
            is_bankrupt: false,
            bankruptcy_ticks: 0,
            reputation: 0.5,
            aggression: 0.5,
            primary_faith: Faith::Catholic,
            rivals: Vec::new(),
            military_culture: crate::model::military::MilitaryCulture::WesternEuropean,
        }
    }

    fn province(id: &str, subregion: &str, controller: &str) -> Province {
        Province {
            id: ProvinceId(id.into()),
            name: id.into(),
            subregion: subregion.into(),
            terrain: Terrain::Plains,
            climate: Climate::Temperate,
            towns: vec![],
            has_coastline: false,
            has_port: false,
            sea_zone_access: vec![],
            emerging_nations: vec![],
            state: ProvinceState {
                controller: Some(FactionId(controller.into())),
                occupier: None,
                governance: GovernanceType::CoreTerritory,
                population: 1000,
                development: Tier::new(3),
                loyalty: 0.8,
                grievance: 0.1,
                enlightenment: 0.0,
                garrison: 0,
                fortification_level: 0,
                dominant_faith: Faith::Catholic,
                religious_tension: 0.0,
            },
        }
    }

    /// End a war (score pinned at attacker victory) and return the world after.
    fn run_victorious_peace(
        provinces: &mut BTreeMap<ProvinceId, Province>,
        factions: &mut BTreeMap<FactionId, Faction>,
        adjacency: &SubregionAdjacency,
    ) -> Vec<String> {
        let mut diplomacy = DiplomacyState::default();
        let war_id = diplomacy.next_war_id();
        diplomacy.wars.insert(
            war_id.clone(),
            War {
                id: war_id,
                name: "Test War".into(),
                attackers: vec![FactionId("winner".into())],
                defenders: vec![FactionId("loser".into())],
                started_turn: 0,
                casus_belli: CasusBelli::BalanceOfPower,
                war_score: 95,
            },
        );
        let mut log = Vec::new();
        let mut rng = rand::rngs::SmallRng::seed_from_u64(1);
        tick_wars(&mut diplomacy, factions, provinces, &[], adjacency, &mut log, &mut rng, 10);
        log
    }

    #[test]
    fn capital_never_falls_while_other_land_is_reachable() {
        let adjacency = SubregionAdjacency::from_pairs([("W".into(), "L".into())]);
        let mut provinces = BTreeMap::new();
        provinces.insert(ProvinceId("w1".into()), province("w1", "W", "winner"));
        provinces.insert(ProvinceId("cap".into()), province("cap", "L", "loser"));
        provinces.insert(ProvinceId("border".into()), province("border", "L", "loser"));
        let mut factions = BTreeMap::new();
        factions.insert(FactionId("winner".into()), faction("winner", "w1"));
        factions.insert(FactionId("loser".into()), faction("loser", "cap"));

        run_victorious_peace(&mut provinces, &mut factions, &adjacency);

        assert!(
            provinces[&ProvinceId("cap".into())].is_controlled_by(&FactionId("loser".into())),
            "capital must not transfer while the loser holds other provinces"
        );
        assert!(
            provinces[&ProvinceId("border".into())].is_controlled_by(&FactionId("winner".into())),
            "the reachable border province is what changes hands"
        );
    }

    #[test]
    fn unreachable_hinterland_means_indemnity_not_decapitation() {
        // Loser's capital borders the winner; its other province is beyond
        // reach (no adjacency). The winner must settle for reparations.
        let adjacency = SubregionAdjacency::from_pairs([("W".into(), "L".into())]);
        let mut provinces = BTreeMap::new();
        provinces.insert(ProvinceId("w1".into()), province("w1", "W", "winner"));
        provinces.insert(ProvinceId("cap".into()), province("cap", "L", "loser"));
        provinces.insert(ProvinceId("far".into()), province("far", "FAR", "loser"));
        let mut factions = BTreeMap::new();
        factions.insert(FactionId("winner".into()), faction("winner", "w1"));
        factions.insert(FactionId("loser".into()), faction("loser", "cap"));

        // Make the capital the only reachable province: 'far' shares no
        // border with anything.
        let log = run_victorious_peace(&mut provinces, &mut factions, &adjacency);

        assert!(
            provinces[&ProvinceId("cap".into())].is_controlled_by(&FactionId("loser".into())),
            "capital survives — the hinterland exists even if unreachable"
        );
        assert!(
            factions[&FactionId("winner".into())].treasury > 1000.0,
            "winner takes an indemnity instead"
        );
        assert!(
            log.iter().any(|l| l.contains("INDEMNITY")),
            "indemnity should be logged: {log:?}"
        );
    }

    #[test]
    fn war_end_imposes_truce() {
        let adjacency = SubregionAdjacency::from_pairs([("W".into(), "L".into())]);
        let mut provinces = BTreeMap::new();
        provinces.insert(ProvinceId("w1".into()), province("w1", "W", "winner"));
        provinces.insert(ProvinceId("cap".into()), province("cap", "L", "loser"));
        provinces.insert(ProvinceId("border".into()), province("border", "L", "loser"));
        let mut factions = BTreeMap::new();
        factions.insert(FactionId("winner".into()), faction("winner", "w1"));
        factions.insert(FactionId("loser".into()), faction("loser", "cap"));

        let mut diplomacy = DiplomacyState::default();
        let war_id = diplomacy.next_war_id();
        diplomacy.wars.insert(
            war_id.clone(),
            War {
                id: war_id,
                name: "Test War".into(),
                attackers: vec![FactionId("winner".into())],
                defenders: vec![FactionId("loser".into())],
                started_turn: 0,
                casus_belli: CasusBelli::BalanceOfPower,
                war_score: 95,
            },
        );
        let mut log = Vec::new();
        let mut rng = rand::rngs::SmallRng::seed_from_u64(1);
        tick_wars(&mut diplomacy, &mut factions, &mut provinces, &[], &adjacency, &mut log, &mut rng, 10);

        let w = FactionId("winner".into());
        let l = FactionId("loser".into());
        assert!(diplomacy.wars.is_empty(), "war should have ended");
        assert!(diplomacy.under_truce(&w, &l, 11), "truce in force just after peace");
        assert!(diplomacy.under_truce(&l, &w, 10 + TRUCE_TICKS - 1), "symmetric, lasts full term");
        assert!(!diplomacy.under_truce(&w, &l, 10 + TRUCE_TICKS), "truce expires on schedule");
    }

    #[test]
    fn defensive_ally_joins_the_war() {
        let mut factions = BTreeMap::new();
        factions.insert(FactionId("bully".into()), faction("bully", "b1"));
        factions.insert(FactionId("victim".into()), faction("victim", "v1"));
        factions.insert(FactionId("friend".into()), faction("friend", "f1"));

        let mut diplomacy = DiplomacyState::default();
        // victim ↔ friend alliance
        let key = (FactionId("friend".into()), FactionId("victim".into()));
        diplomacy.relations.insert(
            key,
            crate::model::diplomacy::Relation {
                opinion: 60,
                status: RelationStatus::Allied,
                active_treaties: Vec::new(),
            },
        );

        let mut log = Vec::new();
        declare_war(
            FactionId("bully".into()),
            FactionId("victim".into()),
            WarMotivation { casus_belli: CasusBelli::BalanceOfPower, reason: "test" },
            &mut diplomacy,
            &factions,
            &mut log,
            0,
        );

        let war = diplomacy.wars.values().next().expect("war exists");
        assert!(
            war.defenders.contains(&FactionId("friend".into())),
            "ally must honour the defensive pact: {:?}",
            war.defenders
        );
        assert!(
            diplomacy.are_at_war(&FactionId("bully".into()), &FactionId("friend".into())),
            "ally and aggressor are now at war"
        );
    }

    #[test]
    fn protector_joins_when_protectorate_attacked() {
        let mut factions = BTreeMap::new();
        factions.insert(FactionId("bully".into()), faction("bully", "b1"));
        factions.insert(FactionId("courland".into()), faction("courland", "c1"));
        factions.insert(FactionId("poland".into()), faction("poland", "p1"));

        let mut diplomacy = DiplomacyState::default();
        let tid = diplomacy.next_treaty_id();
        diplomacy.treaties.insert(
            tid.clone(),
            crate::model::diplomacy::Treaty {
                id: tid,
                treaty_type: crate::model::diplomacy::TreatyType::Guarantee,
                parties: vec![FactionId("poland".into()), FactionId("courland".into())],
                signed_turn: 0,
                expires_turn: None,
                annual_subsidy: 0.0,
            },
        );

        let mut log = Vec::new();
        declare_war(
            FactionId("bully".into()),
            FactionId("courland".into()),
            WarMotivation { casus_belli: CasusBelli::BalanceOfPower, reason: "test" },
            &mut diplomacy,
            &factions,
            &mut log,
            0,
        );

        let war = diplomacy.wars.values().next().expect("war exists");
        assert!(
            war.defenders.contains(&FactionId("poland".into())),
            "the guarantor must defend its protectorate: {:?}",
            war.defenders
        );
        // Direction matters: Poland attacking someone does NOT drag Courland in.
        assert_eq!(war.defenders.len(), 2);
    }

    #[test]
    fn guarantee_is_directional_protected_does_not_defend_protector() {
        let mut factions = BTreeMap::new();
        factions.insert(FactionId("bully".into()), faction("bully", "b1"));
        factions.insert(FactionId("courland".into()), faction("courland", "c1"));
        factions.insert(FactionId("poland".into()), faction("poland", "p1"));

        let mut diplomacy = DiplomacyState::default();
        let tid = diplomacy.next_treaty_id();
        diplomacy.treaties.insert(
            tid.clone(),
            crate::model::diplomacy::Treaty {
                id: tid,
                treaty_type: crate::model::diplomacy::TreatyType::Guarantee,
                parties: vec![FactionId("poland".into()), FactionId("courland".into())],
                signed_turn: 0,
                expires_turn: None,
                annual_subsidy: 0.0,
            },
        );

        let mut log = Vec::new();
        // Attack the PROTECTOR — the tiny protectorate owes no defence.
        declare_war(
            FactionId("bully".into()),
            FactionId("poland".into()),
            WarMotivation { casus_belli: CasusBelli::BalanceOfPower, reason: "test" },
            &mut diplomacy,
            &factions,
            &mut log,
            0,
        );

        let war = diplomacy.wars.values().next().expect("war exists");
        assert!(
            !war.defenders.contains(&FactionId("courland".into())),
            "a guarantee obliges the protector, not the protected"
        );
    }

    #[test]
    fn loot_prefers_reachable_colonies_over_heartland() {
        let adjacency = SubregionAdjacency::from_pairs([
            ("Home".into(), "TheirCore".into()),
            ("Home".into(), "TheirColonies".into()),
        ]);
        let mut provinces = BTreeMap::new();
        provinces.insert(ProvinceId("mine".into()), province("mine", "Home", "me"));

        // Colonial target: two crown colonies in reach.
        for id in ["col1", "col2"] {
            let mut p = province(id, "TheirColonies", "colonial_power");
            p.state.governance = GovernanceType::CrownColony;
            provinces.insert(ProvinceId(id.into()), p);
        }
        // Continental target: two core provinces in reach.
        for id in ["core1", "core2"] {
            provinces.insert(ProvinceId(id.into()), province(id, "TheirCore", "land_power"));
        }

        let reach: Vec<(&str, &[crate::model::sea_zone::SeaZoneId])> =
            vec![("Home", &[])];

        let colonial_loot = reachable_loot(
            &reach,
            &FactionId("colonial_power".into()),
            &ProvinceId("nonexistent_capital".into()),
            &provinces,
            &adjacency,
        );
        let continental_loot = reachable_loot(
            &reach,
            &FactionId("land_power".into()),
            &ProvinceId("nonexistent_capital".into()),
            &provinces,
            &adjacency,
        );
        assert!(
            colonial_loot > continental_loot * 2.0,
            "colonies ({colonial_loot}) must be far more tempting than heartland ({continental_loot})"
        );
    }

    #[test]
    fn conflicted_ally_stays_neutral() {
        let mut factions = BTreeMap::new();
        factions.insert(FactionId("bully".into()), faction("bully", "b1"));
        factions.insert(FactionId("victim".into()), faction("victim", "v1"));
        factions.insert(FactionId("torn".into()), faction("torn", "t1"));

        let mut diplomacy = DiplomacyState::default();
        for pair in [("torn", "victim"), ("bully", "torn")] {
            let key = if pair.0 <= pair.1 {
                (FactionId(pair.0.into()), FactionId(pair.1.into()))
            } else {
                (FactionId(pair.1.into()), FactionId(pair.0.into()))
            };
            diplomacy.relations.insert(
                key,
                crate::model::diplomacy::Relation {
                    opinion: 60,
                    status: RelationStatus::Allied,
                    active_treaties: Vec::new(),
                },
            );
        }

        let mut log = Vec::new();
        declare_war(
            FactionId("bully".into()),
            FactionId("victim".into()),
            WarMotivation { casus_belli: CasusBelli::BalanceOfPower, reason: "test" },
            &mut diplomacy,
            &factions,
            &mut log,
            0,
        );

        let war = diplomacy.wars.values().next().expect("war exists");
        assert!(
            !war.defenders.contains(&FactionId("torn".into())),
            "an ally of both sides sits the war out"
        );
    }

    #[test]
    fn last_province_capital_falls_to_total_conquest() {
        let adjacency = SubregionAdjacency::from_pairs([("W".into(), "L".into())]);
        let mut provinces = BTreeMap::new();
        provinces.insert(ProvinceId("w1".into()), province("w1", "W", "winner"));
        provinces.insert(ProvinceId("cap".into()), province("cap", "L", "loser"));
        let mut factions = BTreeMap::new();
        factions.insert(FactionId("winner".into()), faction("winner", "w1"));
        factions.insert(FactionId("loser".into()), faction("loser", "cap"));

        run_victorious_peace(&mut provinces, &mut factions, &adjacency);

        assert!(
            provinces[&ProvinceId("cap".into())].is_controlled_by(&FactionId("winner".into())),
            "a capital that is the loser's last province falls — total conquest"
        );
    }

    type Lands = BTreeMap<ProvinceId, Province>;

    fn lands(list: &[(&str, &str, &str)]) -> Lands {
        list.iter().map(|&(id, region, owner)| (pid(id), a_province(id, region, Some(owner)))).collect()
    }

    fn states(list: &[(&str, &str)]) -> BTreeMap<FactionId, Faction> {
        list.iter().map(|&(id, capital)| (fid(id), a_faction(id, capital))).collect()
    }

    /// An aggressive neighbour with 2,000g eyeing a 1,000g target, for 4,000
    /// seasons. `edit` may give it a reason to stay its hand.
    fn ever_declares(edit: impl FnOnce(&mut BTreeMap<FactionId, Faction>, &mut DiplomacyState, &mut Lands)) -> bool {
        let mut factions = states(&[("wolf", "den"), ("sheep", "fold")]);
        factions.get_mut(&fid("wolf")).unwrap().treasury = 2000.0;
        factions.get_mut(&fid("wolf")).unwrap().aggression = 1.0;
        let mut diplomacy = DiplomacyState::default();
        let mut provinces = lands(&[("den", "west", "wolf"), ("fold", "east", "sheep")]);
        edit(&mut factions, &mut diplomacy, &mut provinces);
        let adjacency = SubregionAdjacency::from_pairs([("west".into(), "east".into())]);
        let mut rng = seeded(1);
        (0..4000).any(|_| {
            consider_declaring_war(&fid("wolf"), &factions, &diplomacy, &provinces, &adjacency, 10, &mut rng)
                .is_some()
        })
    }

    #[test]
    fn a_strong_aggressive_neighbour_attacks_sooner_or_later() {
        assert!(ever_declares(|_, _, _| {}));
    }

    #[test]
    fn weakness_at_home_keeps_the_peace() {
        let wolf = |edit: fn(&mut Faction)| ever_declares(|f, _, _| edit(f.get_mut(&fid("wolf")).unwrap()));
        assert!(!wolf(|w| w.is_bankrupt = true));
        assert!(!wolf(|w| w.stability = 0.54));
        assert!(!wolf(|w| w.treasury = 499.0));
    }

    #[test]
    fn treaties_and_truces_keep_the_peace() {
        let key = (fid("sheep"), fid("wolf"));
        for status in [RelationStatus::Allied, RelationStatus::Protectorate] {
            assert!(!ever_declares(|_, d, _| d.relations.entry(key.clone()).or_default().status = status));
        }
        assert!(!ever_declares(|_, d, _| d.set_truce(&fid("wolf"), &fid("sheep"), 11)));
        assert!(ever_declares(|_, d, _| d.set_truce(&fid("wolf"), &fid("sheep"), 10)), "expired");
    }

    #[test]
    fn havens_neither_attack_nor_are_attacked() {
        assert!(!ever_declares(|_, _, p| p.get_mut(&pid("den")).unwrap().state.population = 50));
        assert!(!ever_declares(|_, _, p| p.get_mut(&pid("fold")).unwrap().state.population = 50));
    }

    #[test]
    fn nobody_marches_on_a_land_they_cannot_reach() {
        assert!(!ever_declares(|_, _, p| p.get_mut(&pid("fold")).unwrap().subregion = "far_side".into()));
    }

    #[test]
    fn two_wars_are_enough() {
        assert!(!ever_declares(|_, d, _| {
            start_war(d, "wolf", "bear");
            start_war(d, "fox", "wolf");
        }));
    }

    #[test]
    fn neither_giants_nor_beggars_are_worth_attacking() {
        let sheep = |gold| ever_declares(|f, _, _| f.get_mut(&fid("sheep")).unwrap().treasury = gold);
        assert!(!sheep(1900.0), "too strong");
        assert!(!sheep(150.0), "nothing to take");
    }

    fn odds(edit: impl FnOnce(&mut Faction, &mut Faction, &mut DiplomacyState)) -> f32 {
        let (mut a, mut b, mut d) = (a_faction("a", "x"), a_faction("b", "y"), DiplomacyState::default());
        edit(&mut a, &mut b, &mut d);
        war_probability(&a, &fid("a"), &b, &fid("b"), &d).0
    }

    #[test]
    fn rivalry_faith_and_ill_will_make_war_likelier() {
        let base = odds(|_, _, _| {});
        assert!((odds(|a, _, _| a.rivals.push(fid("b"))) / base - 3.0).abs() < 1e-3);
        assert!((odds(|_, b, _| b.primary_faith = Faith::Sunni) / base - 2.0).abs() < 1e-3);
        let hatred = odds(|_, _, d| d.relations.entry((fid("a"), fid("b"))).or_default().opinion = -100);
        assert!((hatred / base - 2.0).abs() < 1e-3);
        assert_eq!(odds(|a, _, _| a.aggression = 0.0), 0.0, "pacifists never do");
    }

    #[test]
    fn declaring_war_ends_good_relations_with_every_defender() {
        let mut diplomacy = DiplomacyState::default();
        declare_war(
            fid("a"),
            fid("b"),
            WarMotivation { casus_belli: CasusBelli::ColonialRivalry, reason: "over sugar" },
            &mut diplomacy,
            &states(&[("a", "x"), ("b", "y")]),
            &mut vec![],
            12,
        );
        let war = diplomacy.wars.values().next().unwrap();
        assert_eq!((war.started_turn, war.war_score), (12, 0));
        let relation = diplomacy.relation(&fid("a"), &fid("b"));
        assert_eq!((relation.status, relation.opinion), (RelationStatus::AtWar, -50));
    }

    #[test]
    fn a_negotiated_peace_restores_the_map_and_imposes_a_truce() {
        let mut diplomacy = DiplomacyState::default();
        let id = start_war(&mut diplomacy, "a", "b");
        let mut provinces = lands(&[("x", "west", "a"), ("y", "east", "b")]);
        provinces.get_mut(&pid("y")).unwrap().state.occupier = Some(fid("a"));
        end_war_status_quo(&id, &mut diplomacy, &mut provinces, 100, &mut vec![]);

        assert!(!diplomacy.are_at_war(&fid("a"), &fid("b")));
        assert!(diplomacy.under_truce(&fid("a"), &fid("b"), 100 + TRUCE_TICKS - 1));
        let y = &provinces[&pid("y")].state;
        assert_eq!((&y.controller, &y.occupier), (&Some(fid("b")), &None));
    }

    #[test]
    fn an_even_war_ends_in_exhaustion_with_nothing_gained() {
        let mut diplomacy = DiplomacyState::default();
        start_war(&mut diplomacy, "a", "b");
        let mut provinces = lands(&[("x", "west", "a"), ("x2", "west", "a"), ("y", "east", "b"), ("y2", "east", "b")]);
        let mut factions = states(&[("a", "x"), ("b", "y")]);
        let adjacency = SubregionAdjacency::from_pairs([("west".into(), "east".into())]);
        let mut log = Vec::new();
        let mut rng = seeded(1);
        let mut tick = 0;
        while !diplomacy.wars.is_empty() {
            tick += 1;
            tick_wars(&mut diplomacy, &mut factions, &mut provinces, &[], &adjacency, &mut log, &mut rng, tick);
        }
        assert_eq!(tick, 60, "fifteen years");
        assert!(log.last().unwrap().contains("exhaustion peace"));
        assert_eq!(provinces.values().filter(|p| p.is_controlled_by(&fid("a"))).count(), 2);
        assert!(factions[&fid("a")].stability < 0.7, "war wears a state down");
    }

    /// France takes `count` provinces off Spain.
    fn cede(count: usize, edit: impl FnOnce(&mut Lands)) -> (Lands, BTreeMap<FactionId, Faction>) {
        let mut provinces = lands(&[
            ("paris", "west", "france"),
            ("madrid", "east", "spain"),
            ("aragon", "east", "spain"),
            ("flanders", "east", "spain"),
        ]);
        provinces.get_mut(&pid("flanders")).unwrap().state.governance = GovernanceType::TradingPost;
        edit(&mut provinces);
        let mut factions = states(&[("france", "paris"), ("spain", "madrid")]);
        let adjacency = SubregionAdjacency::from_pairs([("west".into(), "east".into())]);
        transfer_provinces(
            &fid("france"), &fid("spain"), count, &mut provinces, &adjacency, &mut factions, &mut vec![],
        );
        (provinces, factions)
    }

    fn french(provinces: &Lands) -> Vec<&str> {
        provinces.values().filter(|p| p.is_controlled_by(&fid("france"))).map(|p| p.id.0.as_str()).collect()
    }

    #[test]
    fn the_loosest_holdings_are_ceded_first() {
        assert_eq!(french(&cede(1, |_| {}).0), ["flanders", "paris"]);
        assert_eq!(french(&cede(2, |_| {}).0), ["aragon", "flanders", "paris"]);
    }

    #[test]
    fn what_an_army_holds_it_keeps() {
        let (provinces, _) = cede(1, |p| p.get_mut(&pid("aragon")).unwrap().state.occupier = Some(fid("france")));
        assert_eq!(french(&provinces), ["aragon", "paris"]);
        assert_eq!(provinces[&pid("aragon")].state.occupier, None);
    }

    #[test]
    fn conquered_homeland_is_ruled_as_a_restless_colony() {
        let (provinces, _) = cede(2, |_| {});
        let aragon = &provinces[&pid("aragon")].state;
        assert_eq!(aragon.governance, GovernanceType::CrownColony);
        assert_eq!((aragon.loyalty, aragon.grievance), (0.35, 0.55));
        assert_eq!(provinces[&pid("flanders")].state.governance, GovernanceType::TradingPost);
    }

    #[test]
    fn an_indemnity_moves_gold_and_creates_none() {
        let (provinces, factions) = cede(1, |p| {
            for id in ["aragon", "flanders"] {
                p.get_mut(&pid(id)).unwrap().subregion = "beyond_the_sea".into();
            }
        });
        assert_eq!(french(&provinces), ["paris"]);
        assert_eq!(factions[&fid("france")].treasury, 1200.0);
        assert_eq!(factions[&fid("spain")].treasury, 800.0);
    }
}

// ── Territory transfer ────────────────────────────────────────────────────────

/// Transfer up to `count` provinces from `loser` to `winner`.
/// Priority: non-core (colonies/trading posts) → vassal → core territory.
/// Conquered core territory becomes a crown colony for the winner.
///
/// The loser's capital never transfers while they hold anything else —
/// no single war decapitates an empire (the Ottomans annexing Muscovy in
/// one peace deal, say). Only when the capital is all that remains can it
/// fall, which is total conquest.
fn transfer_provinces(
    winner_id: &FactionId,
    loser_id: &FactionId,
    count: usize,
    provinces: &mut BTreeMap<ProvinceId, Province>,
    adjacency: &SubregionAdjacency,
    factions: &mut BTreeMap<FactionId, Faction>,
    log: &mut Vec<String>,
) {
    // Collect winner's provinces for adjacency check
    let winner_provs: Vec<_> = provinces
        .values()
        .filter(|p| p.is_controlled_by(winner_id))
        .map(|p| (p.subregion.clone(), p.sea_zone_access.clone()))
        .collect();

    let loser_capital = factions.get(loser_id).map(|f| f.capital.clone());

    let is_reachable = |p: &Province| {
        winner_provs.iter().any(|(subr, zones)| {
            adjacency.are_adjacent(subr, &p.subregion)
                || zones.iter().any(|z| p.sea_zone_access.contains(z))
        })
    };

    // Score each of loser's provinces as a transfer candidate.
    // Provinces the winner's armies already occupy come first ("uti possidetis"),
    // then by how loosely the loser holds them.
    let transfer_key = |p: &Province| -> (u8, u8) {
        let occupied = if p.state.occupier.as_ref() == Some(winner_id) { 0 } else { 1 };
        (occupied, p.state.governance.transfer_priority())
    };

    let mut candidates: Vec<(ProvinceId, (u8, u8))> = provinces
        .iter()
        .filter(|(_, p)| p.is_controlled_by(loser_id))
        .filter(|(pid, _)| loser_capital.as_ref() != Some(pid))
        .filter(|(_, p)| is_reachable(p))
        .map(|(id, p)| (id.clone(), transfer_key(p)))
        .collect();

    // No non-capital province is reachable. The capital itself falls only in
    // total conquest — when it is the loser's last province. If the loser
    // still holds territory the winner can't reach (Russia beyond the Urals),
    // the winner settles for a war indemnity instead.
    if candidates.is_empty() {
        let loser_holds_other_land = provinces
            .values()
            .any(|p| p.is_controlled_by(loser_id) && Some(&p.id) != loser_capital.as_ref());

        if loser_holds_other_land {
            let indemnity = factions
                .get(loser_id)
                .map(|f| (f.treasury * 0.2).max(0.0))
                .unwrap_or(0.0);
            if indemnity > 0.0 {
                if let Some(loser) = factions.get_mut(loser_id) {
                    loser.treasury -= indemnity;
                }
                if let Some(winner) = factions.get_mut(winner_id) {
                    winner.treasury += indemnity;
                }
                let winner_name = factions.get(winner_id).map(|f| f.name.as_str()).unwrap_or("?");
                let loser_name = factions.get(loser_id).map(|f| f.name.as_str()).unwrap_or("?");
                log.push(format!(
                    "  [INDEMNITY] {} exacts {:.0}g in reparations from {} (no annexable territory in reach).",
                    winner_name, indemnity, loser_name
                ));
            }
            return;
        }

        if let Some(ref cap_id) = loser_capital {
            if let Some(cap_prov) = provinces.get(cap_id) {
                if is_reachable(cap_prov) {
                    candidates.push((cap_id.clone(), transfer_key(cap_prov)));
                }
            }
        }
    }

    if candidates.is_empty() {
        return;
    }

    // Sort: occupied first, then lowest transfer priority (easiest to take)
    candidates.sort_by_key(|(_, s)| *s);

    let winner_name = factions.get(winner_id).map(|f| f.name.as_str()).unwrap_or("?");
    let loser_name  = factions.get(loser_id).map(|f| f.name.as_str()).unwrap_or("?");

    for (pid, _) in candidates.iter().take(count) {
        if let Some(prov) = provinces.get_mut(pid) {
            let prev_gov = prov.state.governance;

            // Conquered core territory → crown colony (not yet integrated)
            let new_gov = if prev_gov == GovernanceType::CoreTerritory {
                GovernanceType::CrownColony
            } else {
                prev_gov
            };

            prov.state.controller = Some(winner_id.clone());
            prov.state.occupier = None;
            prov.state.governance = new_gov;
            // Conquered province starts restless
            prov.state.loyalty   = 0.35;
            prov.state.grievance = 0.55;

            log.push(format!(
                "  [TERRITORY] {} seizes {} from {} (was {:?} → now {:?})",
                winner_name, prov.name, loser_name, prev_gov, new_gov
            ));
        }
    }
}
