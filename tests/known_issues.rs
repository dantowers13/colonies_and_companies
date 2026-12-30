//! Faults found and not yet fixed.
//!
//! Each test states the correct behaviour and fails today, so each is ignored.
//! See them all with `cargo test --release --test known_issues -- --ignored`.
//! Fixing one means deleting its `#[ignore]`.

use colonies_and_companies::simulation::events::{EventDef, EventEffect, TriggerCondition};
use colonies_and_companies::simulation::trade_routes::{TradeRoutes, UNREACHABLE};
use colonies_and_companies::{FactionId, GameState, ProvinceId};
use std::collections::BTreeSet;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn world() -> GameState {
    GameState::new_campaign(Path::new("data"), 7).expect("campaign loads")
}

#[test]
#[ignore = "adjacency.toml writes 'India - Deccan', provinces write 'India — Deccan'"]
fn every_land_border_joins_two_real_regions() {
    let state = world();
    let regions: BTreeSet<&str> = state.provinces.values().map(|p| p.subregion.as_str()).collect();
    let named: BTreeSet<&str> = regions
        .iter()
        .flat_map(|r| state.adjacency.adjacent_to(r))
        .map(String::as_str)
        .collect();
    let unknown: Vec<_> = named.difference(&regions).collect();
    assert!(unknown.is_empty(), "borders lead to regions no province is in: {unknown:?}");
}

#[test]
#[ignore = "same hyphen/dash mismatch, plus Switzerland and Australasia with no route at all"]
fn every_market_in_the_world_can_be_reached() {
    let state = world();
    let routes = TradeRoutes::build(&state.provinces, &state.sea_zones, &state.adjacency);
    let cut_off: Vec<_> =
        routes.regions().iter().filter(|r| routes.distance("France", r) >= UNREACHABLE).collect();
    assert!(cut_off.is_empty(), "no trade reaches {cut_off:?}");
}

#[test]
#[ignore = "events name towns or old ids: virginia, london, paris, mexico_city, calcutta, madras"]
fn every_event_refers_to_a_real_province_and_faction() {
    fn check(t: &TriggerCondition, state: &GameState, bad: &mut Vec<String>) {
        use TriggerCondition::*;
        match t {
            ProvinceGrievanceAbove { province_id: id, .. } | ProvinceEnlightenmentAbove { province_id: id, .. } => {
                if !state.provinces.contains_key(&ProvinceId(id.clone())) {
                    bad.push(id.clone());
                }
            }
            FactionTreasuryBelow { faction_id: id, .. } | FactionStabilityBelow { faction_id: id, .. } => {
                if !state.factions.contains_key(&FactionId(id.clone())) {
                    bad.push(id.clone());
                }
            }
            And { conditions } | Or { conditions } => conditions.iter().for_each(|c| check(c, state, bad)),
            TurnAbsolute { .. } | TurnRange { .. } => {}
        }
    }
    let state = world();
    let mut bad = Vec::new();
    for EventDef { trigger, effects, .. } in &state.event_defs {
        check(trigger, &state, &mut bad);
        for effect in effects {
            if let EventEffect::ModifyGrievance { province_id, .. } | EventEffect::ModifyLoyalty { province_id, .. } = effect {
                if !state.provinces.contains_key(&ProvinceId(province_id.clone())) {
                    bad.push(province_id.clone());
                }
            }
        }
    }
    assert!(bad.is_empty(), "these events can never fire or do nothing: {bad:?}");
}

#[test]
#[ignore = "irish_sea, adriatic_sea and arctic_ocean list neighbours that do not list them back"]
fn every_sea_passage_runs_both_ways() {
    let state = world();
    let one_way: Vec<String> = state
        .sea_zones
        .values()
        .flat_map(|z| z.adjacent_zones.iter().map(move |to| (z, to)))
        .filter(|(z, to)| !state.sea_zones[*to].adjacent_zones.contains(&z.id))
        .map(|(z, to)| format!("{} → {to}", z.id))
        .collect();
    assert!(one_way.is_empty(), "fleets can leave but never enter: {one_way:?}");
}

#[test]
#[ignore = "factions.toml gives Spain duchy_of_milan"]
fn spain_is_ruled_from_madrid() {
    let state = world();
    let capital = &state.provinces[&state.factions[&FactionId("spain".into())].capital];
    assert_eq!(capital.towns[0].name, "Madrid");
}

#[test]
#[ignore = "trade_policies starts empty and RaiseTariffs only edits existing entries"]
fn an_ai_that_says_it_raised_tariffs_has_raised_them() {
    let mut state = world();
    for _ in 0..40 {
        let result = state.advance_tick().unwrap();
        if result.log.iter().any(|l| l.contains("raises tariffs")) {
            assert!(
                state.factions.values().any(|f| f.trade_policies.values().any(|p| p.import_tariff > 0.05)),
                "the log says tariffs rose, and none has"
            );
            return;
        }
    }
    panic!("nobody was short of money in ten years");
}

#[test]
#[ignore = "a revolt or transfer during an occupation leaves the occupier in place for good"]
fn an_occupation_does_not_outlast_its_war() {
    let mut state = world();
    for _ in 0..560 {
        state.advance_tick().unwrap();
        for p in state.provinces.values() {
            let Some(occupier) = &p.state.occupier else { continue };
            let still_at_war =
                p.state.controller.as_ref().is_some_and(|c| state.diplomacy.are_at_war(occupier, c));
            assert!(still_at_war, "{}: {} is occupied by {occupier}, who is not at war with {:?}",
                state.date.display(), p.id, p.state.controller);
        }
    }
}

#[test]
#[ignore = "declaring war subtracts 50 without a floor"]
fn opinion_stays_on_its_scale() {
    let mut state = world();
    for _ in 0..560 {
        state.advance_tick().unwrap();
        for ((a, b), r) in &state.diplomacy.relations {
            assert!((-100..=100).contains(&r.opinion), "{}: {a} / {b} at {}", state.date.display(), r.opinion);
        }
    }
}

fn play_with(args: &[&str], input: &str) -> std::process::Child {
    let mut child = Command::new(env!("CARGO_BIN_EXE_colonies"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    child
}

#[test]
#[ignore = "end of input reads as a blank line, forever"]
fn play_ends_when_its_input_does() {
    let mut child = play_with(&["play", "--faction", "france"], "n\n");
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if child.try_wait().unwrap().is_some() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    child.kill().unwrap();
    child.wait().unwrap();
    panic!("still printing five seconds after its input closed");
}

#[test]
#[ignore = "the menu indexes the faction map with whatever was typed"]
fn a_typing_slip_at_the_menu_is_not_a_crash() {
    let status = play_with(&["play"], "frnace\nfrance\nq\n").wait().unwrap();
    assert!(status.success(), "{status}");
}
