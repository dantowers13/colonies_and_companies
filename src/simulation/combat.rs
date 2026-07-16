use crate::model::military::{Army, BattleResult, BattleStance};
use crate::simulation::turn::TickResult;
use crate::GameState;
use rand::rngs::SmallRng;
use rand::Rng;

/// Apply supply-based attrition to all armies each tick.
pub fn supply_tick(state: &mut GameState, result: &mut TickResult) {
    let season = state.date.season;
    let winter_penalty = if season == crate::simulation::turn::Season::Winter { 0.1 } else { 0.0 };

    for army in state.armies.iter_mut() {
        // Check if province can supply army: home ground, or an enemy
        // province under this army's occupation (living off the land)
        let can_supply = state
            .provinces
            .get(&army.location)
            .map(|p| {
                p.is_controlled_by(&army.owner)
                    || p.state.occupier.as_ref() == Some(&army.owner)
            })
            .unwrap_or(false);

        army.supply_level = if can_supply {
            (army.supply_level + 0.2).min(1.0)
        } else {
            (army.supply_level - 0.15 - winter_penalty).max(0.0)
        };

        // Attrition from poor supply
        if army.supply_level < 0.3 {
            let attrition_rate = (0.3 - army.supply_level) * 0.1;
            army.attrition += attrition_rate;
            for regiment in army.regiments.iter_mut() {
                regiment.strength = (regiment.strength - attrition_rate * 0.5).max(0.0);
            }
            if army.attrition > 0.1 {
                result.log(format!(
                    "  {} suffering attrition in {} (supply: {:.0}%)",
                    army.name,
                    army.location,
                    army.supply_level * 100.0
                ));
            }
        }
    }

    // Remove destroyed armies
    state.armies.retain(|a| a.regiments.iter().any(|r| r.strength > 0.05));
}

/// Resolve a battle between two armies. `location_name` is the display name
/// of the battlefield province, used in the narrative report.
pub fn resolve_battle(
    attacker: &Army,
    defender: &Army,
    attacker_stance: BattleStance,
    defender_stance: BattleStance,
    terrain_modifier: f32,
    location_name: &str,
    rng: &mut SmallRng,
) -> BattleResult {
    let mut attack_power = attacker.total_power();
    let mut defend_power = defender.total_power() * terrain_modifier;

    // Apply stance modifiers
    attack_power *= stance_attack_modifier(attacker_stance);
    defend_power *= stance_defence_modifier(defender_stance);

    // Randomness ±20%
    let attack_roll: f32 = rng.gen_range(0.8..1.2);
    let defend_roll: f32 = rng.gen_range(0.8..1.2);
    attack_power *= attack_roll;
    defend_power *= defend_roll;

    let attacker_won = attack_power > defend_power;
    let power_ratio = if attacker_won {
        attack_power / defend_power.max(0.01)
    } else {
        defend_power / attack_power.max(0.01)
    };

    // Casualties: loser takes 20–50%, winner takes 5–20%
    let loser_casualties = (0.2 + (power_ratio - 1.0) * 0.1).clamp(0.2, 0.5);
    let winner_casualties = loser_casualties * 0.3;

    let (attacker_casualties, defender_casualties) = if attacker_won {
        (winner_casualties, loser_casualties)
    } else {
        (loser_casualties, winner_casualties)
    };

    let narrative =
        generate_battle_narrative(attacker, defender, attacker_won, power_ratio, location_name, rng);

    BattleResult {
        attacker: attacker.owner.clone(),
        defender: defender.owner.clone(),
        province: attacker.location.clone(),
        attacker_won,
        attacker_casualties,
        defender_casualties,
        narrative,
    }
}

fn stance_attack_modifier(stance: BattleStance) -> f32 {
    match stance {
        BattleStance::AggressiveAssault => 1.3,
        BattleStance::FlankingManoeuvre => 1.15,
        BattleStance::Cautious => 0.85,
        BattleStance::Defensive => 0.7,
        BattleStance::Siege => 0.6,
        BattleStance::AvoidBattle => 0.1,
    }
}

fn stance_defence_modifier(stance: BattleStance) -> f32 {
    match stance {
        BattleStance::Defensive => 1.4,
        BattleStance::Cautious => 1.1,
        BattleStance::AggressiveAssault => 0.8,
        BattleStance::FlankingManoeuvre => 0.9,
        BattleStance::Siege => 1.2,
        BattleStance::AvoidBattle => 0.5,
    }
}

fn generate_battle_narrative(
    attacker: &Army,
    defender: &Army,
    attacker_won: bool,
    power_ratio: f32,
    location_name: &str,
    rng: &mut SmallRng,
) -> String {
    let outcome = if attacker_won { "routed" } else { "repulsed" };
    let intensity = if power_ratio > 1.5 {
        "decisively"
    } else if power_ratio > 1.2 {
        "narrowly"
    } else {
        "after a hard-fought engagement"
    };
    let province = location_name;

    if attacker_won {
        format!(
            "The {} {} the {} {} at {}.",
            attacker.name, outcome, defender.name, intensity, province
        )
    } else {
        format!(
            "The {} was {} {} by the {} at {}.",
            attacker.name, outcome, intensity, defender.name, province
        )
    }
}
