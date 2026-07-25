/// Integration tests for the province map, run against the real generated data.
///
/// These guard the property the map exists to provide: that a step on the
/// campaign map is a step across a real border. Before the map, every province
/// in a subregion was one march from every other, so an army in Provence could
/// reach Brittany in a single season. Any regression back to that — a stale
/// file, a failed regeneration, a silent fallback to the coarse graph — shows
/// up here rather than as a strange campaign three hundred turns later.
use colonies_and_companies::{GameState, ProvinceId};
use std::path::Path;

fn data_dir() -> &'static Path {
    Path::new("data")
}

fn p(id: &str) -> ProvinceId {
    ProvinceId(id.to_string())
}

#[test]
fn province_adjacency_is_loaded() {
    let state = GameState::new_campaign(data_dir(), 1).expect("campaign loads");
    assert!(
        !state.province_adjacency.is_empty(),
        "data/map/province_adjacency.toml did not load — the campaign has silently \
         fallen back to subregion adjacency. Run: cargo run --release -p mapgen -- build"
    );
    // Landlocked and island provinces aside, most of the world should have
    // land neighbours.
    assert!(
        state.province_adjacency.len() > 200,
        "only {} provinces have land borders; expected most of 291",
        state.province_adjacency.len()
    );
}

#[test]
fn every_border_names_a_real_province() {
    let state = GameState::new_campaign(data_dir(), 1).expect("campaign loads");
    for id in state.province_adjacency.province_ids() {
        assert!(
            state.provinces.contains_key(id),
            "adjacency names '{id}', which is not a province"
        );
    }
}

#[test]
fn adjacency_is_symmetric() {
    let state = GameState::new_campaign(data_dir(), 1).expect("campaign loads");
    for a in state.province_adjacency.province_ids() {
        for (b, km) in state.province_adjacency.neighbours(a) {
            assert_eq!(
                state.province_adjacency.border_km(b, a),
                Some(*km),
                "{a} borders {b} but not the other way round"
            );
        }
    }
}

#[test]
fn french_provinces_border_their_real_neighbours() {
    let state = GameState::new_campaign(data_dir(), 1).expect("campaign loads");
    let adj = &state.province_adjacency;

    for (a, b) in [
        ("normandy", "brittany"),
        ("normandy", "ile_de_france"),
        ("provence", "dauphine"),
        ("alsace", "lorraine"),
        ("roussillon", "catalonia"),
        ("artois", "french_flanders"),
    ] {
        assert!(
            adj.are_adjacent(&p(a), &p(b)),
            "{a} and {b} share a real border and should be adjacent"
        );
    }

    // The whole point: opposite ends of France are not one march apart.
    for (a, b) in [
        ("provence", "brittany"),
        ("normandy", "roussillon"),
        ("brittany", "alsace"),
    ] {
        assert!(
            !adj.are_adjacent(&p(a), &p(b)),
            "{a} and {b} are at opposite ends of France and must not be adjacent"
        );
    }
}

#[test]
fn islands_have_no_land_borders() {
    let state = GameState::new_campaign(data_dir(), 1).expect("campaign loads");
    let adj = &state.province_adjacency;

    // Each of these is its own landmass. An army reaches them by sea or not at
    // all — which is exactly the constraint the naval layer is built around.
    for island in ["iceland", "crete", "corsica", "sardinia", "ceylon", "taiwan", "malta"] {
        let neighbours = adj.neighbours(&p(island));
        assert!(
            neighbours.is_empty(),
            "{island} is an island but has land neighbours: {:?}",
            neighbours.iter().map(|(n, _)| n.to_string()).collect::<Vec<_>>()
        );
    }
}

#[test]
fn border_lengths_are_plausible() {
    let state = GameState::new_campaign(data_dir(), 1).expect("campaign loads");
    let adj = &state.province_adjacency;

    for a in adj.province_ids() {
        for (b, km) in adj.neighbours(a) {
            assert!(
                *km >= 8.0 && *km < 5000.0,
                "border {a} | {b} is {km} km, which is not a border length"
            );
        }
    }
}
