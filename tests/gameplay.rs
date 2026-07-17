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
fn unstable_states_cannot_settle_frontier() {
    let mut state = GameState::new_campaign(data_dir(), 5).expect("campaign loads");
    let johor = FactionId("johor".into());
    let borneo = ProvinceId("borneo".into());
    let f = state.factions.get_mut(&johor).unwrap();
    f.treasury = 5000.0;
    f.manpower = 5000;
    f.stability = 0.2; // ungovernable — no new settlements

    let mut result = TickResult::default();
    assert!(
        !colonial::settle_frontier(&johor, &borneo, &mut state, &mut result),
        "a collapsing state must consolidate, not expand"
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
fn population_grows_and_towns_rise_over_decades() {
    let mut state = GameState::new_campaign(data_dir(), 5).expect("campaign loads");
    let pop_before: u32 = state.provinces.values().map(|p| p.state.population).sum();
    let slots_before: usize = state.provinces.values().map(|p| p.developed_town_count()).sum();

    let mut town_logs = 0;
    for _ in 0..200 {
        let result = state.advance_tick().unwrap();
        town_logs += result.log.iter().filter(|l| l.contains("[TOWN]")).count();
    }

    let pop_after: u32 = state.provinces.values().map(|p| p.state.population).sum();
    let slots_after: usize = state.provinces.values().map(|p| p.developed_town_count()).sum();

    assert!(pop_after > pop_before, "well-fed regions should grow ({pop_before} → {pop_after})");
    assert!(town_logs > 0 && slots_after > slots_before, "new towns should rise ({slots_before} → {slots_after} slots)");
}

#[test]
fn player_founds_a_town_with_chosen_output() {
    use colonies_and_companies::simulation::population;
    use colonies_and_companies::TradeGood;

    let mut state = GameState::new_campaign(data_dir(), 5).expect("campaign loads");
    let england = FactionId("england".into());
    state.factions.get_mut(&england).unwrap().treasury = 1000.0;

    // London: temperate, development 5 — a manufacturing town is suitable.
    let london = ProvinceId("london_southeast_england".into());
    let before = state.provinces[&london].developed_town_count();

    let mut result = colonies_and_companies::simulation::turn::TickResult::default();
    population::found_town(&england, &london, population::TownPlan::Trade(TradeGood::IronAndArmaments), &mut state, &mut result)
        .expect("founding should succeed");
    assert_eq!(state.provinces[&london].developed_town_count(), before + 1);

    // Sugar in London must be refused.
    let err = population::found_town(&england, &london, population::TownPlan::Trade(TradeGood::Sugar), &mut state, &mut result);
    assert!(err.is_err(), "sugar cannot grow in England");
}

#[test]
fn held_armies_stand_fast_and_marches_are_obeyed() {
    use colonies_and_companies::model::military::ArmyOrder;
    use colonies_and_companies::simulation::military;
    use colonies_and_companies::simulation::turn::TickResult;

    let mut state = GameState::new_campaign(data_dir(), 5).expect("campaign loads");
    let england = FactionId("england".into());
    state.factions.get_mut(&england).unwrap().treasury = 5000.0;
    state.factions.get_mut(&england).unwrap().manpower = 20_000;

    let mut result = TickResult::default();
    let london = ProvinceId("london_southeast_england".into());
    assert!(military::raise_army(&england, london.clone(), &mut state, &mut result) > 0);
    let id = state.armies.last().unwrap().id;

    // Held: stays put across seasons.
    state.armies.iter_mut().find(|a| a.id == id).unwrap().order = Some(ArmyOrder::Hold);
    for _ in 0..4 {
        state.advance_tick().unwrap();
    }
    let army = state.armies.iter().find(|a| a.id == id).expect("army survives");
    assert_eq!(army.location, london, "a held army does not wander");

    // Ordered march: reaches Northern England and converts to Hold.
    state.armies.iter_mut().find(|a| a.id == id).unwrap().order =
        Some(ArmyOrder::MoveTo(ProvinceId("northern_england".into())));
    for _ in 0..6 {
        state.advance_tick().unwrap();
        if state
            .armies
            .iter()
            .find(|a| a.id == id)
            .map_or(true, |a| a.location.0 == "northern_england")
        {
            break;
        }
    }
    let army = state.armies.iter().find(|a| a.id == id).expect("army survives");
    assert_eq!(army.location.0, "northern_england", "the march is obeyed");
    assert_eq!(army.order, Some(ArmyOrder::Hold), "arrival converts to hold");
}

#[test]
fn save_load_roundtrip_preserves_determinism() {
    let dir = std::env::temp_dir().join("cc_save_test");
    let file = dir.join("roundtrip.ron");

    let mut original = GameState::new_campaign(data_dir(), 21).expect("campaign loads");
    for _ in 0..5 {
        original.advance_tick().unwrap();
    }
    original.save(&file).expect("save succeeds");
    let mut restored = GameState::load(&file).expect("load succeeds");

    assert_eq!(original.date.display(), restored.date.display());
    assert_eq!(original.factions.len(), restored.factions.len());

    // The acid test: both timelines must continue identically.
    for _ in 0..5 {
        original.advance_tick().unwrap();
        restored.advance_tick().unwrap();
    }
    let england = FactionId("england".into());
    assert_eq!(
        (original.factions[&england].treasury * 100.0) as i64,
        (restored.factions[&england].treasury * 100.0) as i64,
        "a loaded campaign continues the exact same history"
    );
    let _ = std::fs::remove_dir_all(dir);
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
