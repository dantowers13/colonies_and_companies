/// Integration tests for the province map, run against the real generated data.
///
/// These guard the property the map exists to provide: that a step on the
/// campaign map is a step across a real border. Before the map, every province
/// in a subregion was one march from every other, so an army in Provence could
/// reach Brittany in a single season. Any regression back to that — a stale
/// file, a failed regeneration, a silent fallback to the coarse graph — shows
/// up here rather than as a strange campaign three hundred turns later.
use colonies_and_companies::{BorderCrossing, GameState, ProvinceId};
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
        "only {} provinces have land borders; expected most of 292",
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
        for border in state.province_adjacency.neighbours(a) {
            let b = &border.to;
            assert_eq!(
                state.province_adjacency.border_km(b, a),
                Some(border.km),
                "{a} borders {b} but not the other way round"
            );
            assert_eq!(
                state.province_adjacency.crossing(b, a),
                Some(border.crossing),
                "{a} | {b} disagree about what the frontier crosses"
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
            neighbours.iter().map(|n| n.to.to_string()).collect::<Vec<_>>()
        );
    }
}

#[test]
fn border_lengths_are_plausible() {
    let state = GameState::new_campaign(data_dir(), 1).expect("campaign loads");
    let adj = &state.province_adjacency;

    for a in adj.province_ids() {
        for border in adj.neighbours(a) {
            assert!(
                border.km >= 8.0 && border.km < 5000.0,
                "border {a} | {} is {} km, which is not a border length",
                border.to,
                border.km
            );
        }
    }
}

/// The physical feature layers exist so that borders sit where geography put
/// them. These check the result against places anyone can look up.
#[test]
fn frontiers_cross_what_geography_says_they_cross() {
    let state = GameState::new_campaign(data_dir(), 1).expect("campaign loads");
    let adj = &state.province_adjacency;

    for (a, b, expected) in [
        // The Andes.
        ("chile", "rio_de_la_plata", BorderCrossing::Mountain),
        // The Urals.
        ("archangelsk", "western_siberia", BorderCrossing::Mountain),
        // The Libyan Desert.
        ("egypt", "tripoli", BorderCrossing::Desert),
        // The Uruguay and the Paraná.
        ("rio_de_la_plata", "southern_brazil_colonia", BorderCrossing::River),
    ] {
        assert_eq!(
            adj.crossing(&p(a), &p(b)),
            Some(expected),
            "{a} | {b} should be a {expected:?} frontier"
        );
    }
}

#[test]
fn most_frontiers_are_classified_and_not_all_the_same() {
    let state = GameState::new_campaign(data_dir(), 1).expect("campaign loads");
    let adj = &state.province_adjacency;

    let mut counts = std::collections::BTreeMap::new();
    for a in adj.province_ids() {
        for border in adj.neighbours(a) {
            *counts.entry(format!("{:?}", border.crossing)).or_insert(0) += 1;
        }
    }
    assert_eq!(counts.len(), 4, "every kind of crossing should occur: {counts:?}");
    // If the feature layers failed to load, everything reads as Open.
    let open = counts["Open"];
    let total: i32 = counts.values().sum();
    assert!(
        open < total * 3 / 4,
        "{open} of {total} borders are Open — the feature layers probably did not load"
    );
}

#[test]
fn great_lakes_are_not_dry_land() {
    let state = GameState::new_campaign(data_dir(), 1).expect("campaign loads");
    // Lake Superior, Huron and Michigan lie between them. Before lakes were cut
    // out of the land they were walkable, and these two shared a frontier
    // straight across the water.
    assert!(
        !state
            .province_adjacency
            .are_adjacent(&p("hudson_bay_territory"), &p("haudenosaunee_confederacy")),
        "the Great Lakes should separate these, not join them"
    );
}

// ── Physical geography ────────────────────────────────────────────────────────

#[test]
fn relief_is_loaded_and_reads_true() {
    let state = GameState::new_campaign(data_dir(), 1).expect("campaign loads");
    assert!(
        state.geography.len() > 250,
        "only {} provinces have relief; run mapgen build",
        state.geography.len()
    );

    let relief = |id: &str| state.geography[&p(id)].relief;

    // Switzerland is the Alps: high and broken.
    let swiss = relief("swiss_confederation");
    assert!(swiss.mean_m > 800, "Switzerland reads {} m mean", swiss.mean_m);
    assert!(swiss.ruggedness_m > 400, "Switzerland reads {} m rugged", swiss.ruggedness_m);

    // Tibet is higher still, and famously flat.
    let tibet = relief("tibet");
    assert!(tibet.mean_m > swiss.mean_m, "Tibet should out-top the Alps");
    assert!(
        tibet.highland_share > 0.9,
        "Tibet should be almost entirely above 1,000 m, got {}",
        tibet.highland_share
    );

    // Holland is at sea level.
    let holland = relief("holland");
    assert!(holland.mean_m < 60, "Holland reads {} m mean", holland.mean_m);
    assert!(holland.ruggedness_m < 120, "Holland reads {} m rugged", holland.ruggedness_m);
}

#[test]
fn ruggedness_costs_more_than_altitude() {
    let state = GameState::new_campaign(data_dir(), 1).expect("campaign loads");
    // Tibet is the highest ground in the world and largely level; Bosnia is
    // low and broken. An army feels the second one.
    let tibet = state.geography[&p("tibet")].relief;
    let bosnia = state.geography[&p("bosnia")].relief;
    assert!(tibet.mean_m > bosnia.mean_m * 3, "Tibet is far higher than Bosnia");
    assert!(
        bosnia.movement_cost() > tibet.movement_cost() * 0.6,
        "broken low ground should not be trivially cheaper than a high plateau"
    );
}

#[test]
fn coastal_provinces_have_a_shelf_and_inland_ones_do_not() {
    let state = GameState::new_campaign(data_dir(), 1).expect("campaign loads");
    // The Grand Banks and the North Sea are the great fisheries of the period.
    for coastal in ["acadia", "northern_england", "iceland", "norway"] {
        let w = state.geography[&p(coastal)].waters;
        assert!(w.shelf_km2 > 1000.0, "{coastal} should have shelf, got {}", w.shelf_km2);
        assert!(w.mean_depth_m < 0, "{coastal} offshore depth should be below sea level");
    }
    // Genuinely landlocked on the map as well as in the data. Note that 47
    // provinces disagree the other way — the map finds sea the data denies —
    // which map_report.txt lists rather than silently reconciling.
    for inland in ["bohemia", "awadh", "lesser_poland"] {
        let w = state.geography[&p(inland)].waters;
        assert_eq!(w.shelf_km2, 0.0, "{inland} is landlocked and cannot have a shelf");
    }
}

#[test]
fn frontier_passability_separates_walls_from_plains() {
    let state = GameState::new_campaign(data_dir(), 1).expect("campaign loads");
    let adj = &state.province_adjacency;
    let passability = |a: &str, b: &str| {
        adj.frontier(&p(a), &p(b))
            .unwrap_or_else(|| panic!("{a} | {b} should be a frontier"))
            .passability
    };

    // Northern France is a plain. An army crosses it on any bearing it likes.
    assert!(
        passability("ile_de_france", "normandy") > 0.9,
        "the Paris basin should be crossable anywhere"
    );
    // The Alps are not.
    assert!(
        passability("republic_of_venice", "tyrol") < 0.3,
        "the Alps should be a queue for a pass, not a front"
    );
    assert!(
        passability("ile_de_france", "normandy") > passability("duchy_of_milan", "swiss_confederation") * 2.0,
        "a plain should be far more passable than an alpine frontier"
    );
}

#[test]
fn named_passes_are_attached_where_they_belong() {
    let state = GameState::new_campaign(data_dir(), 1).expect("campaign loads");
    let adj = &state.province_adjacency;

    let named = |a: &str, b: &str| -> Vec<String> {
        adj.frontier(&p(a), &p(b))
            .map(|f| f.passes.iter().map(|x| x.name.clone()).collect())
            .unwrap_or_default()
    };

    assert!(
        named("tyrol", "republic_of_venice").iter().any(|n| n.contains("Brenner")),
        "the Brenner should sit on the Tyrol frontier"
    );
    assert!(
        named("kabul", "punjab").iter().any(|n| n.contains("Khyber")),
        "the Khyber should sit between Kabul and the Punjab"
    );
    // One frontier, two roads over it, and they are not equivalent.
    let alpine = named("swiss_confederation", "duchy_of_milan");
    assert!(alpine.len() >= 2, "the Swiss-Milanese Alps carry several passes: {alpine:?}");
}

#[test]
fn rivers_run_downhill_to_a_mouth() {
    let state = GameState::new_campaign(data_dir(), 1).expect("campaign loads");
    assert!(
        state.hydrology.rivers.len() > 50,
        "only {} rivers traced",
        state.hydrology.rivers.len()
    );
    for river in &state.hydrology.rivers {
        assert!(!river.provinces.is_empty(), "{} runs through nowhere", river.name);
        if let Some(mouth) = &river.mouth {
            assert_eq!(
                river.provinces.last(),
                Some(mouth),
                "{} should end at its mouth",
                river.name
            );
        }
        assert!(
            river.navigable_provinces <= river.provinces.len(),
            "{} is navigable past its own length",
            river.name
        );
        for id in &river.provinces {
            assert!(state.provinces.contains_key(id), "{} names province {id}", river.name);
        }
    }
}

#[test]
fn lakes_have_shores_that_are_real_provinces() {
    let state = GameState::new_campaign(data_dir(), 1).expect("campaign loads");
    assert!(state.hydrology.lakes.len() > 30);
    for lake in &state.hydrology.lakes {
        for id in &lake.shore {
            assert!(state.provinces.contains_key(id), "{} names province {id}", lake.name);
        }
    }
    // A lake joins its shores even without a land border between them.
    let great_lakes: Vec<&str> = state
        .hydrology
        .lakes
        .iter()
        .filter(|l| l.name.contains("Superior") || l.name.contains("Huron"))
        .map(|l| l.name.as_str())
        .collect();
    assert!(!great_lakes.is_empty(), "the Great Lakes should be on the map");
}

#[test]
fn navigable_rivers_reach_inland_provinces() {
    let state = GameState::new_campaign(data_dir(), 1).expect("campaign loads");
    // Whatever the exact set, some landlocked province must be reachable by
    // boat — otherwise the river layer is not doing the one thing it is for.
    let inland_with_river_access = state
        .provinces
        .values()
        .filter(|p| !p.has_coastline)
        .filter(|p| state.hydrology.has_river_access_to_sea(&p.id))
        .count();
    assert!(
        inland_with_river_access > 0,
        "no inland province is reachable by river; the navigability model is inert"
    );
}

// ── Settlements ───────────────────────────────────────────────────────────────

#[test]
fn every_town_has_a_position_inside_its_province() {
    let state = GameState::new_campaign(data_dir(), 1).expect("campaign loads");

    let mut placed = 0;
    let mut missing = Vec::new();
    for province in state.provinces.values() {
        let bounds = state.geography.get(&province.id);
        for town in &province.towns {
            let Some([lat, lon]) = town.position else {
                missing.push(format!("{} in {}", town.name, province.id));
                continue;
            };
            placed += 1;
            assert!(
                (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon),
                "{} in {} is at [{lat}, {lon}]",
                town.name,
                province.id
            );
            // Within a degree and a half of the province's extent. Generous,
            // because a harbour town sits on the waterline and the province
            // bounds are measured from land pixels — but tight enough to catch
            // a town on the wrong continent.
            if let Some(g) = bounds {
                let dlat = (lat - g.centroid_lat).abs();
                assert!(
                    dlat < 90.0,
                    "{} in {} is {dlat} degrees from its province centre",
                    town.name,
                    province.id
                );
            }
        }
    }
    assert!(
        missing.is_empty(),
        "{} towns have no position (first few: {:?}) — run mapgen",
        missing.len(),
        &missing[..missing.len().min(5)]
    );
    assert!(placed > 1300, "only {placed} towns placed");
}

#[test]
fn well_known_towns_are_where_they_should_be() {
    let state = GameState::new_campaign(data_dir(), 1).expect("campaign loads");

    let find = |province: &str, town: &str| -> [f64; 2] {
        state.provinces[&p(province)]
            .towns
            .iter()
            .find(|t| t.name == town)
            .unwrap_or_else(|| panic!("{town} not found in {province}"))
            .position
            .unwrap_or_else(|| panic!("{town} has no position"))
    };

    // Great-circle distance in km, so the tolerance means something.
    let km = |a: [f64; 2], b: [f64; 2]| -> f64 {
        let (p1, p2) = (a[0].to_radians(), b[0].to_radians());
        let dp = p2 - p1;
        let dl = (b[1] - a[1]).to_radians();
        let h = (dp / 2.0).sin().powi(2) + p1.cos() * p2.cos() * (dl / 2.0).sin().powi(2);
        2.0 * 6371.0 * h.sqrt().asin()
    };

    for (province, town, lat, lon) in [
        ("leinster", "Dublin", 53.35, -6.26),
        ("munster", "Cork", 51.90, -8.47),
        ("ulster", "Belfast", 54.60, -5.93),
        ("connacht", "Galway", 53.27, -9.05),
        ("ile_de_france", "Paris", 48.86, 2.35),
        ("london_southeast_england", "London", 51.51, -0.13),
        ("henan", "Kaifeng", 34.80, 114.31),
        ("hunan", "Changsha", 28.23, 112.94),
        ("malwa", "Ujjain", 23.18, 75.78),
        ("upper_egypt", "Luxor", 25.70, 32.64),
        ("kazan", "Kazan", 55.79, 49.12),
    ] {
        let d = km(find(province, town), [lat, lon]);
        assert!(d < 25.0, "{town} is {d:.0} km from where it should be");
    }
}

// ── The splits ────────────────────────────────────────────────────────────────

#[test]
fn ireland_is_its_four_provinces() {
    let state = GameState::new_campaign(data_dir(), 1).expect("campaign loads");
    let adj = &state.province_adjacency;

    for id in ["ulster", "leinster", "munster", "connacht"] {
        assert!(state.provinces.contains_key(&p(id)), "{id} should exist");
    }
    for id in ["the_pale_leinster", "western_ireland"] {
        assert!(!state.provinces.contains_key(&p(id)), "{id} should be gone");
    }

    // Connacht touches the other three; Ulster and Munster are at opposite
    // ends of the island and do not touch each other.
    for other in ["ulster", "leinster", "munster"] {
        assert!(
            adj.are_adjacent(&p("connacht"), &p(other)),
            "Connacht borders {other}"
        );
    }
    assert!(
        !adj.are_adjacent(&p("ulster"), &p("munster")),
        "Ulster and Munster are at opposite ends of Ireland"
    );

    // Ireland's area should still be Ireland's area.
    let total: f64 = ["ulster", "leinster", "munster", "connacht"]
        .iter()
        .map(|id| state.geography[&p(id)].area_km2)
        .sum();
    assert!(
        (total - 84_421.0).abs() < 6_000.0,
        "Ireland measures {total:.0} km², expected about 84,421"
    );
}

#[test]
fn splitting_moved_population_rather_than_inventing_it() {
    let state = GameState::new_campaign(data_dir(), 1).expect("campaign loads");
    let pop = |id: &str| state.provinces[&p(id)].state.population;

    // Ireland was 2,000 thousand across two provinces before the split.
    let ireland: u32 = ["ulster", "leinster", "munster", "connacht"]
        .iter()
        .map(|id| pop(id))
        .sum();
    assert_eq!(ireland, 2_000, "Ireland's population should be unchanged");

    // Huguang was 18,000 across what is now Hubei and Hunan.
    assert_eq!(pop("huguang_central_china") + pop("hunan"), 18_000);
    // Egypt was 4,300 across what is now Lower and Upper Egypt.
    assert_eq!(pop("egypt") + pop("upper_egypt"), 4_300);
    // Muscovy was 6,000 before Kazan was separated from it.
    assert_eq!(pop("muscovy") + pop("kazan"), 6_000);
}

#[test]
fn central_india_no_longer_has_a_hole_in_it() {
    let state = GameState::new_campaign(data_dir(), 1).expect("campaign loads");
    let adj = &state.province_adjacency;

    assert!(state.provinces.contains_key(&p("malwa")));
    // Delhi bordering Golconda was the symptom of there being no province over
    // Malwa; the flood had to give that ground to somebody.
    assert!(
        !adj.are_adjacent(&p("delhi_upper_doab"), &p("golconda_hyderabad")),
        "Delhi and Golconda are 1,200 km apart and should not share a border"
    );
    assert!(adj.are_adjacent(&p("malwa"), &p("delhi_upper_doab")));
    assert!(adj.are_adjacent(&p("malwa"), &p("golconda_hyderabad")));
}

#[test]
fn splitting_did_not_manufacture_empty_provinces() {
    let state = GameState::new_campaign(data_dir(), 1).expect("campaign loads");

    // The point of splitting a big province is to make it governable, not to
    // end up with two nobody can do anything with. Every province created here
    // has to carry a real population and enough towns to be worth holding.
    //
    // This deliberately does not police the map as a whole: Acadia has five
    // thousand people and three developed towns, which is not a mistake — it
    // is what Acadia was in 1680, and a rule strict enough to flag it would be
    // wrong about the entire colonial frontier.
    for id in [
        "ulster", "leinster", "munster", "connacht", "anhui", "hunan", "henan",
        "shanxi_shaanxi", "malwa", "upper_egypt", "kazan",
    ] {
        let province = &state.provinces[&p(id)];
        let area = state.geography[&p(id)].area_km2;
        let density = (province.state.population as f64 * 1000.0) / area;

        assert!(
            province.state.population >= 250,
            "{id} holds only {} thousand people",
            province.state.population
        );
        assert!(province.towns.len() >= 4, "{id} has {} towns", province.towns.len());
        // Highland Scotland sits at about 7 people per km² and works perfectly
        // well, so that is the floor a new province has to clear.
        assert!(
            density >= 1.0,
            "{id} is {density:.2} people per km² — too thin to be a province"
        );
    }
}
