/// Smoke tests for the full simulation loop.
///
/// These run against the real data files in data/ (working directory is the
/// package root when `cargo test` runs). They verify determinism, stability
/// under a full campaign, and absence of panics.
use colonies_and_companies::GameState;
use std::path::Path;

fn data_dir() -> &'static Path {
    Path::new("data")
}

/// The simulation must load without error.
#[test]
fn campaign_loads() {
    GameState::new_campaign(data_dir(), 1).expect("campaign should load from data files");
}

/// Two runs with the same seed must produce identical faction states.
#[test]
fn campaign_is_deterministic() {
    let seed = 12345;
    let ticks = 20;

    let run = |seed| {
        let mut state = GameState::new_campaign(data_dir(), seed).unwrap();
        for _ in 0..ticks {
            state.advance_tick().unwrap();
        }
        // Snapshot treasury and stability for every faction — determinism-sensitive values
        state
            .factions
            .iter()
            .map(|(id, f)| (id.clone(), (f.treasury * 100.0) as i64, (f.stability * 1000.0) as i64))
            .collect::<Vec<_>>()
    };

    let a = run(seed);
    let b = run(seed);
    assert_eq!(a, b, "two runs with the same seed must be identical");
}

/// A different seed must produce a different outcome (probabilistic sanity check).
#[test]
fn different_seeds_diverge() {
    let run = |seed| {
        let mut state = GameState::new_campaign(data_dir(), seed).unwrap();
        for _ in 0..40 {
            state.advance_tick().unwrap();
        }
        state
            .factions
            .values()
            .map(|f| (f.treasury * 100.0) as i64)
            .sum::<i64>()
    };

    // Two different seeds should produce different aggregate treasuries
    let a = run(1);
    let b = run(99999);
    assert_ne!(a, b, "different seeds should diverge");
}

/// 120 ticks (30 years to 1710) must complete without panic.
/// Full 280-tick campaign would take too long with 291 provinces in CI.
#[test]
fn full_campaign_no_panic() {
    let mut state = GameState::new_campaign(data_dir(), 42).unwrap();
    for _ in 0..120 {
        state.advance_tick().unwrap();
    }
    // Basic sanity: the date should have advanced 30 years
    assert_eq!(state.date.year, 1710);
}

/// Provinces never disappear, and every faction reference stays valid even as
/// factions collapse (landless states dissolve) and new ones win independence.
#[test]
fn province_and_faction_references_stay_consistent() {
    let mut state = GameState::new_campaign(data_dir(), 7).unwrap();
    let initial_provinces = state.provinces.len();

    for _ in 0..40 {
        state.advance_tick().unwrap();
    }

    assert_eq!(
        state.provinces.len(),
        initial_provinces,
        "province count should not change (provinces only change controller, not disappear)"
    );

    // Referential integrity: every controller, occupier, army owner, and war
    // belligerent must be a living faction.
    for p in state.provinces.values() {
        if let Some(c) = &p.state.controller {
            assert!(state.factions.contains_key(c), "province {} controlled by dead faction {}", p.id, c);
        }
        if let Some(o) = &p.state.occupier {
            assert!(state.factions.contains_key(o), "province {} occupied by dead faction {}", p.id, o);
        }
    }
    for a in &state.armies {
        assert!(state.factions.contains_key(&a.owner), "army {} owned by dead faction {}", a.name, a.owner);
    }
    for w in state.diplomacy.wars.values() {
        for f in w.attackers.iter().chain(w.defenders.iter()) {
            assert!(state.factions.contains_key(f), "war {} involves dead faction {}", w.name, f);
        }
    }
}

/// All faction stabilities must remain in [0.0, 1.0] throughout.
#[test]
fn stability_stays_in_bounds() {
    let mut state = GameState::new_campaign(data_dir(), 3).unwrap();
    for tick in 0..40 {
        state.advance_tick().unwrap();
        for (id, faction) in &state.factions {
            assert!(
                faction.stability >= 0.0 && faction.stability <= 1.0,
                "tick {}: {} stability {:.3} out of bounds",
                tick,
                id,
                faction.stability
            );
        }
    }
}
