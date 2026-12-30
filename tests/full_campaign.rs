//! Whole campaigns, 1680 to 1820.
//!
//! Slow-burning faults do not show in a forty-year run: Andorra took eighty
//! years to outgrow its neutrality and another sixty to build an empire. These
//! play every one of the 560 ticks, check the rules that must hold at each,
//! and then look at the world that comes out.

use colonies_and_companies::model::diplomacy::{RelationStatus, TreatyType, MAX_ALLIANCES};
use colonies_and_companies::model::faction::{haven_states, FactionId};
use colonies_and_companies::model::province::ProvinceId;
use colonies_and_companies::GameState;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const CAMPAIGN_TICKS: u32 = 560;

/// Rules no tick of any campaign may break.
fn check_alliances_and_wars(state: &GameState, seed: u64) {
    let when = format!("seed {seed}, {}", state.date.display());

    let signed: BTreeSet<(&FactionId, &FactionId)> = state
        .diplomacy
        .treaties
        .values()
        .filter(|t| t.treaty_type == TreatyType::DefensiveAlliance)
        .flat_map(|t| [(&t.parties[0], &t.parties[1]), (&t.parties[1], &t.parties[0])])
        .collect();
    for ((a, b), relation) in &state.diplomacy.relations {
        if relation.status == RelationStatus::Allied {
            assert!(signed.contains(&(a, b)), "{when}: {a:?} and {b:?} are allied without a treaty");
        }
    }

    for faction in state.factions.keys() {
        let allies = state.diplomacy.allies_of(faction).len();
        assert!(allies <= MAX_ALLIANCES, "{when}: {faction:?} has {allies} allies");
    }

    // One principal, its allies, and at most one guarantor.
    for war in state.diplomacy.wars.values() {
        assert_eq!(war.attackers.len(), 1, "{when}: {}", war.name);
        assert!(
            war.defenders.len() <= MAX_ALLIANCES + 2,
            "{when}: {} drew in {} defenders",
            war.name,
            war.defenders.len()
        );
    }
}

fn play_to_1820(seed: u64) {
    let mut state = GameState::new_campaign(Path::new("data"), seed).expect("campaign loads");
    let starting_population: BTreeMap<ProvinceId, u32> =
        state.provinces.iter().map(|(id, p)| (id.clone(), p.state.population)).collect();

    // Microstates of Europe: tiny, neutral, and meant to stay both.
    let microstates: Vec<FactionId> = ["andorra", "monaco", "ragusa", "san_marino"]
        .map(|id| FactionId(id.into()))
        .to_vec();
    let havens = haven_states(&state.provinces);
    for m in &microstates {
        assert!(havens.contains(m), "{m:?} should open as a haven");
    }

    for _ in 0..CAMPAIGN_TICKS {
        state.advance_tick().expect("tick succeeds");
        check_alliances_and_wars(&state, seed);
    }
    assert_eq!(state.date.year, 1820);

    // The smallest states are still small, still neutral, still there.
    let havens = haven_states(&state.provinces);
    for m in &microstates {
        assert_eq!(state.province_count(m), 1, "seed {seed}: {m:?} should hold one province in 1820");
        assert!(havens.contains(m), "seed {seed}: {m:?} should still be a haven in 1820");
    }

    // Growth tops out near 0.3% a season, or 5.4x over the campaign. Whole
    // thousands make tiny provinces lumpy, hence the allowance.
    for (id, province) in &state.provinces {
        let limit = starting_population[id] as f32 * 5.4 + 25.0;
        assert!(
            province.state.population as f32 <= limit,
            "seed {seed}: {id} went from {}k to {}k",
            starting_population[id],
            province.state.population
        );
    }

    // And the great powers are the great powers.
    let mut by_size: Vec<(usize, &FactionId)> =
        state.factions.keys().map(|f| (state.province_count(f), f)).collect();
    by_size.sort_by(|a, b| b.cmp(a));
    let largest: Vec<&str> = by_size.iter().take(10).map(|(_, f)| f.0.as_str()).collect();
    for power in ["france", "qing", "mughal", "habsburg"] {
        assert!(largest.contains(&power), "seed {seed}: {power} missing from the ten largest: {largest:?}");
    }
}

// One test per seed, so they run in parallel and a failure names its campaign.

#[test]
fn world_of_1820_is_plausible_seed_7() {
    play_to_1820(7);
}

#[test]
fn world_of_1820_is_plausible_seed_42() {
    play_to_1820(42);
}
