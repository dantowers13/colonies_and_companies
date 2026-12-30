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
        generate_battle_narrative(attacker, defender, attacker_won, power_ratio, location_name);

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;

    use crate::simulation::turn::Season;

    fn fight(attacker: &Army, defender: &Army, terrain: f32, seed: u64) -> BattleResult {
        resolve_battle(
            attacker,
            defender,
            BattleStance::Cautious,
            BattleStance::Cautious,
            terrain,
            "Blenheim",
            &mut seeded(seed),
        )
    }

    fn attacker_wins_of_200(attacker: &Army, defender: &Army, terrain: f32) -> usize {
        (0..200).filter(|&s| fight(attacker, defender, terrain, s).attacker_won).count()
    }

    #[test]
    fn twice_the_power_always_wins_on_level_ground() {
        let (strong, weak) = (an_army(1, "france", "x", 10, 1.0), an_army(2, "spain", "x", 5, 1.0));
        assert_eq!(attacker_wins_of_200(&strong, &weak, 0.75), 200);
        assert_eq!(attacker_wins_of_200(&weak, &strong, 1.0), 0);
    }

    #[test]
    fn ground_can_turn_an_even_battle() {
        let (a, b) = (an_army(1, "france", "x", 8, 1.0), an_army(2, "spain", "x", 8, 1.0));
        assert!(attacker_wins_of_200(&a, &b, 1.3) < attacker_wins_of_200(&a, &b, 1.0));
    }

    #[test]
    fn quality_beats_numbers() {
        let company = an_army(1, "eic", "plassey", 3, 4.0);
        let nawab = an_army(2, "bengal", "plassey", 8, 0.7);
        assert!(attacker_wins_of_200(&company, &nawab, 1.0) > 180, "Plassey");
    }

    #[test]
    fn losers_bleed_more_and_nobody_is_annihilated() {
        for seed in 0..200 {
            let b = fight(&an_army(1, "france", "x", 8, 1.0), &an_army(2, "spain", "x", 7, 1.0), 1.0, seed);
            let (won, lost) = if b.attacker_won {
                (b.attacker_casualties, b.defender_casualties)
            } else {
                (b.defender_casualties, b.attacker_casualties)
            };
            assert!((0.2..=0.5).contains(&lost), "loser lost {lost}");
            assert!(won < lost && won > 0.0, "winner lost {won}");
        }
    }

    #[test]
    fn the_report_names_the_field_and_the_right_loser() {
        let (strong, weak) = (an_army(1, "france", "x", 10, 1.0), an_army(2, "spain", "x", 2, 1.0));
        let won = fight(&strong, &weak, 1.0, 1);
        assert!(won.narrative.contains("france army 1 routed the spain army 2"), "{}", won.narrative);
        assert!(won.narrative.contains("Blenheim"));
        let lost = fight(&weak, &strong, 1.0, 1);
        assert!(lost.narrative.contains("spain army 2 was repulsed"), "{}", lost.narrative);
    }

    #[test]
    fn boldness_helps_the_attacker_and_caution_the_defender() {
        use BattleStance::*;
        assert!(stance_attack_modifier(AggressiveAssault) > stance_attack_modifier(Cautious));
        assert!(stance_defence_modifier(Defensive) > stance_defence_modifier(AggressiveAssault));
        for stance in [AggressiveAssault, Cautious, FlankingManoeuvre, Defensive, Siege] {
            assert!(stance_attack_modifier(AvoidBattle) < stance_attack_modifier(stance));
            assert!(stance_defence_modifier(AvoidBattle) < stance_defence_modifier(stance));
        }
    }

    /// One supply tick for a French army standing in `location`.
    fn supplied(location: &str, season: Season, level: f32) -> GameState {
        let mut state = world_1680();
        state.date.season = season;
        let mut army = an_army(1, "france", location, 4, 1.0);
        army.supply_level = level;
        state.armies = vec![army];
        supply_tick(&mut state, &mut TickResult::default());
        state
    }

    #[test]
    fn armies_eat_at_home_and_starve_abroad() {
        assert!((supplied("ile_de_france", Season::Summer, 0.5).armies[0].supply_level - 0.7).abs() < 1e-6);
        assert!((supplied("bohemia", Season::Summer, 0.5).armies[0].supply_level - 0.35).abs() < 1e-6);
        assert_eq!(supplied("ile_de_france", Season::Summer, 0.95).armies[0].supply_level, 1.0);
    }

    #[test]
    fn winter_quarters_matter() {
        let summer = supplied("bohemia", Season::Summer, 0.8).armies[0].supply_level;
        let winter = supplied("bohemia", Season::Winter, 0.8).armies[0].supply_level;
        assert!(winter < summer);
    }

    #[test]
    fn an_occupier_lives_off_the_land() {
        let mut state = world_1680();
        state.provinces.get_mut(&pid("bohemia")).unwrap().state.occupier = Some(fid("france"));
        let mut army = an_army(1, "france", "bohemia", 4, 1.0);
        army.supply_level = 0.5;
        state.armies = vec![army];
        supply_tick(&mut state, &mut TickResult::default());
        assert!(state.armies[0].supply_level > 0.5);
    }

    #[test]
    fn hunger_costs_men_only_once_supplies_run_low() {
        assert_eq!(supplied("bohemia", Season::Summer, 1.0).armies[0].regiments[0].strength, 1.0);
        assert!(supplied("bohemia", Season::Summer, 0.1).armies[0].regiments[0].strength < 1.0);
    }

    #[test]
    fn an_army_left_abroad_is_destroyed_in_the_end() {
        let mut state = world_1680();
        state.armies = vec![an_army(1, "france", "bohemia", 4, 1.0)];
        for _ in 0..200 {
            supply_tick(&mut state, &mut TickResult::default());
        }
        assert!(state.armies.is_empty(), "nothing marches for fifty years on nothing");
    }
}
