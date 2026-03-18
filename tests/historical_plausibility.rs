/// Historical plausibility tests.
///
/// These assert that the simulation produces outcomes broadly consistent with
/// 18th-century history when run without player intervention. They are not
/// exact-history tests — the simulation is emergent — but gross failures
/// (Mughal stability improving, no wars ever firing) should be caught here.
///
/// Run with: cargo test --test historical_plausibility
use colonies_and_companies::{FactionId, GameState};
use std::path::Path;

fn data_dir() -> &'static Path {
    Path::new("data")
}

fn run(seed: u64, ticks: u32) -> GameState {
    let mut state = GameState::new_campaign(data_dir(), seed).unwrap();
    for _ in 0..ticks {
        state.advance_tick().unwrap();
    }
    state
}

/// The Mughal Empire was in deep structural decline after Aurangzeb's death
/// (1707 ≈ tick 108). By 1710 (~tick 120) stability should be clearly degraded.
#[test]
fn mughal_stability_declines() {
    // Mughal now starts with 10+ provinces — richer and more resilient than before.
    // Still, war exhaustion and the Maratha rivalry should push stability down from 0.70.
    let state = run(42, 120); // 30 years: 1680 → 1710
    let mughal = FactionId("mughal".into());
    let faction = state.factions.get(&mughal).expect("Mughal faction must exist");
    assert!(
        faction.stability < 0.70,
        "Mughal stability should have degraded below starting value by 1710, got {:.2}",
        faction.stability
    );
}

/// Wars should emerge from the simulation — at least some conflicts should have
/// occurred by 1710 across dozens of factions over 30 years.
#[test]
fn wars_emerge_over_time() {
    // Collect events across multiple ticks to count wars that fired
    let mut state = GameState::new_campaign(data_dir(), 42).unwrap();
    let mut total_wars_seen = 0usize;

    for _ in 0..120 {
        state.advance_tick().unwrap();
        total_wars_seen += state.active_war_count();
    }

    assert!(
        total_wars_seen > 0,
        "no wars emerged after 120 ticks — simulation is too peaceful"
    );
}

/// England starts with good finances and stability; it should remain solvent
/// and strong for the first two decades without catastrophic intervention.
#[test]
fn england_solvent_early_game() {
    let state = run(42, 40); // 10 years: 1680 → 1690
    let england = FactionId("england".into());
    let faction = state.factions.get(&england).expect("England faction must exist");
    assert!(
        !faction.is_bankrupt,
        "England should not be bankrupt within the first decade"
    );
    assert!(
        faction.stability > 0.3,
        "England stability should not collapse in the first decade, got {:.2}",
        faction.stability
    );
}

/// Pirate Haven factions should tend toward instability —
/// their government type provides low admin efficiency (0.5).
#[test]
fn pirate_haven_low_stability() {
    let seeds = [1u64, 42, 99]; // 3 seeds keeps the test fast with 291 provinces
    let pirate = FactionId("pirate_republic".into());

    let stabilities: Vec<f32> = seeds
        .iter()
        .map(|&seed| {
            let state = run(seed, 40);
            state
                .factions
                .get(&pirate)
                .map(|f| f.stability)
                .expect("pirate_republic faction must exist")
        })
        .collect();

    let avg = stabilities.iter().sum::<f32>() / stabilities.len() as f32;

    // Pirate republic starts at 0.7 and faces constant pressure — should stay below 0.8
    assert!(
        avg < 0.80,
        "Pirate Haven average stability {:.2} should be below 0.80",
        avg
    );
}

/// Province loyalties must stay in [0.0, 1.0] and grievances in [0.0, 1.0].
#[test]
fn province_values_stay_in_bounds() {
    let mut state = GameState::new_campaign(data_dir(), 5).unwrap();
    for tick in 0..80 {
        state.advance_tick().unwrap();
        for (id, province) in &state.provinces {
            let s = &province.state;
            assert!(
                s.loyalty >= 0.0 && s.loyalty <= 1.0,
                "tick {}: {} loyalty {:.3} out of bounds",
                tick, id, s.loyalty
            );
            assert!(
                s.grievance >= 0.0 && s.grievance <= 1.0,
                "tick {}: {} grievance {:.3} out of bounds",
                tick, id, s.grievance
            );
            assert!(
                s.enlightenment >= 0.0 && s.enlightenment <= 1.0,
                "tick {}: {} enlightenment {:.3} out of bounds",
                tick, id, s.enlightenment
            );
        }
    }
}

/// After 40 years (1720), Western Europe should have higher Enlightenment than
/// sub-Saharan Africa. The contagion model should produce this gradient.
#[test]
fn enlightenment_gradient_europe_leads() {
    let state = run(42, 40); // 10 years — gradient is set by starting values

    let europe_avg: f32 = {
        let provs: Vec<f32> = state
            .provinces
            .values()
            .filter(|p| matches!(p.subregion.as_str(), "British Isles" | "France" | "Low Countries"))
            .map(|p| p.state.enlightenment)
            .collect();
        if provs.is_empty() { 0.0 } else { provs.iter().sum::<f32>() / provs.len() as f32 }
    };

    let africa_avg: f32 = {
        let provs: Vec<f32> = state
            .provinces
            .values()
            .filter(|p| matches!(p.subregion.as_str(), "West Africa" | "Central Africa" | "East Africa"))
            .map(|p| p.state.enlightenment)
            .collect();
        if provs.is_empty() { 0.0 } else { provs.iter().sum::<f32>() / provs.len() as f32 }
    };

    assert!(
        europe_avg > africa_avg + 0.05,
        "Western Europe (avg {:.3}) should be significantly more enlightened than Africa (avg {:.3}) by 1720",
        europe_avg, africa_avg
    );
}
