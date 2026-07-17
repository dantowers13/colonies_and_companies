/// Gameplay-facing integration tests against real data: the player-visible
/// mechanics (frontier settlement, protectorates) behave sensibly.
use colonies_and_companies::model::province::GovernanceType;
use colonies_and_companies::simulation::colonial;
use colonies_and_companies::simulation::turn::TickResult;
use colonies_and_companies::{FactionId, GameState, ProvinceId};
use std::path::Path;

fn data_dir() -> &'static Path {
    Path::new("data")
}

#[test]
fn settling_nearby_frontier_creates_core_territory() {
    let mut state = GameState::new_campaign(data_dir(), 5).expect("campaign loads");

    // Borneo starts as frontier in the same subregion as Johor's holdings.
    let johor = FactionId("johor".into());
    let borneo = ProvinceId("borneo".into());
    assert!(state.provinces[&borneo].state.controller.is_none(), "borneo starts frontier");

    state.factions.get_mut(&johor).unwrap().treasury = 1000.0;
    state.factions.get_mut(&johor).unwrap().manpower = 1000;

    let mut result = TickResult::default();
    assert!(colonial::settle_frontier(&johor, &borneo, &mut state, &mut result));

    let p = &state.provinces[&borneo];
    assert!(p.is_controlled_by(&johor));
    assert_eq!(
        p.state.governance,
        GovernanceType::CoreTerritory,
        "same-subregion settlement is homeland expansion, not a colony"
    );
}

#[test]
fn settling_governed_land_is_refused() {
    let mut state = GameState::new_campaign(data_dir(), 5).expect("campaign loads");
    let johor = FactionId("johor".into());
    let taken = ProvinceId("java_dutch_voc".into());
    assert!(state.provinces[&taken].state.controller.is_some());

    let mut result = TickResult::default();
    assert!(
        !colonial::settle_frontier(&johor, &taken, &mut state, &mut result),
        "cannot settle a governed province"
    );
}

#[test]
fn frontier_gets_settled_over_a_long_campaign() {
    let mut state = GameState::new_campaign(data_dir(), 5).expect("campaign loads");
    let frontier_at_start = state
        .provinces
        .values()
        .filter(|p| p.state.controller.is_none())
        .count();

    for _ in 0..120 {
        state.advance_tick().unwrap();
    }

    let frontier_now = state
        .provinces
        .values()
        .filter(|p| p.state.controller.is_none())
        .count();
    assert!(
        frontier_now < frontier_at_start,
        "AI factions should settle some frontier within 30 years ({frontier_at_start} → {frontier_now})"
    );
}

#[test]
fn protectorates_form_over_a_long_campaign() {
    use colonies_and_companies::model::diplomacy::TreatyType;
    let mut state = GameState::new_campaign(data_dir(), 5).expect("campaign loads");
    for _ in 0..120 {
        state.advance_tick().unwrap();
    }
    let guarantees = state
        .diplomacy
        .treaties
        .values()
        .filter(|t| t.treaty_type == TreatyType::Guarantee)
        .count();
    assert!(
        guarantees > 0,
        "great powers should extend protection over micro-states within 30 years"
    );
}
