use crate::model::faction::FactionId;
use crate::model::province::{GovernanceType, ProvinceId};
use crate::simulation::turn::TickResult;
use crate::GameState;
use rand::rngs::SmallRng;
use rand::Rng;

/// Check every core and vassal province for uprising risk and resolve any that
/// fire. Capital uprisings trigger government changes.
pub fn tick(state: &mut GameState, result: &mut TickResult, rng: &mut SmallRng) {
    // Snapshot which provinces have controllers and their uprising risks.
    // We need faction bankruptcy data for the risk calculation.
    let candidates: Vec<(ProvinceId, FactionId, f32, bool)> = state
        .provinces
        .iter()
        .filter_map(|(pid, province)| {
            let controller = province.state.controller.as_ref()?;

            // Only core and vassal territories — colonies are handled separately
            if !matches!(
                province.state.governance,
                GovernanceType::CoreTerritory | GovernanceType::VassalTributary
            ) {
                return None;
            }

            let faction = state.factions.get(controller)?;
            let bankruptcy_ticks = if faction.is_bankrupt {
                Some(faction.bankruptcy_ticks)
            } else {
                None
            };

            let risk = province.uprising_risk(bankruptcy_ticks);

            // Only bother rolling for provinces with meaningful risk.
            // 0.25 filters out minor grievances that should simmer, not explode.
            if risk < 0.25 {
                return None;
            }

            let is_capital = faction.capital == *pid;
            Some((pid.clone(), controller.clone(), risk, is_capital))
        })
        .collect();

    for (pid, controller_id, risk, is_capital) in candidates {
        // Per-tick chance scales with risk.
        // At risk=1.0: 3% per tick ≈ once per 8 years at sustained crisis
        // At risk=0.5: 1.5% per tick
        let chance = risk * 0.03;
        if rng.gen::<f32>() > chance {
            continue;
        }

        if is_capital {
            resolve_capital_uprising(state, &pid, &controller_id, result);
        } else {
            resolve_provincial_revolt(state, &pid, &controller_id, risk, result);
        }
    }
}

/// A provincial revolt: the province throws off its controller and becomes
/// ungoverned. The faction takes a stability and prestige hit.
fn resolve_provincial_revolt(
    state: &mut GameState,
    pid: &ProvinceId,
    controller_id: &FactionId,
    risk: f32,
    result: &mut TickResult,
) {
    let province_name = state
        .provinces
        .get(pid)
        .map(|p| p.name.clone())
        .unwrap_or_default();
    let faction_name = state
        .factions
        .get(controller_id)
        .map(|f| f.name.clone())
        .unwrap_or_default();

    result.log(format!(
        "  *** REVOLT: {} rises against {}! Province falls to rebel control. ***",
        province_name, faction_name
    ));
    result.events_fired.push(format!("Revolt: {}", province_name));

    // Province becomes ungoverned; loyalty and grievance partially reset
    if let Some(province) = state.provinces.get_mut(pid) {
        province.state.controller = None;
        province.state.governance = GovernanceType::Frontier;
        // Rebels have won but face their own instability
        province.state.grievance = (province.state.grievance - 0.3).max(0.0);
        province.state.loyalty = 0.4;
        province.state.garrison = 0;
    }

    // Controlling faction loses stability and prestige
    if let Some(faction) = state.factions.get_mut(controller_id) {
        let stability_hit = 0.05 + risk * 0.10; // 5–15% depending on severity
        faction.stability = (faction.stability - stability_hit).max(0.0);
        faction.prestige = (faction.prestige - 0.05).max(0.0);
    }
}

/// A capital uprising: the government itself is overthrown. The government type
/// changes based on the province's Enlightenment level.
fn resolve_capital_uprising(
    state: &mut GameState,
    pid: &ProvinceId,
    controller_id: &FactionId,
    result: &mut TickResult,
) {
    let province_name = state
        .provinces
        .get(pid)
        .map(|p| p.name.clone())
        .unwrap_or_default();
    let enlightenment = state
        .provinces
        .get(pid)
        .map(|p| p.state.enlightenment)
        .unwrap_or(0.0);

    let (faction_name, old_gov, new_gov) = match state.factions.get_mut(controller_id) {
        None => return,
        Some(faction) => {
            let old = faction.government_type;
            let new = old.after_revolution(enlightenment);
            let name = faction.name.clone();

            // Apply the revolution
            faction.government_type = new;
            faction.stability = (faction.stability - 0.30).max(0.0);
            faction.prestige = (faction.prestige - 0.20).max(0.0);
            // Bankruptcy ends under the new regime — debts repudiated
            if faction.is_bankrupt {
                faction.is_bankrupt = false;
                faction.bankruptcy_ticks = 0;
                faction.treasury = faction.treasury.max(-100.0); // debt partially wiped
                result.log("    The new regime repudiates the old debts. Creditors left with nothing.".to_string());
            }

            (name, old, new)
        }
    };

    let gov_change_desc = if old_gov == new_gov {
        format!("{:?} — new regime, same system", new_gov)
    } else {
        format!("{:?} → {:?}", old_gov, new_gov)
    };

    result.log(format!(
        "  *** REVOLUTION: {} — {} has fallen! The capital rises! ***",
        faction_name, province_name
    ));
    result.log(format!(
        "    Government overturned: {}", gov_change_desc
    ));
    result.events_fired.push(format!("Revolution: {}", faction_name));

    // Capital province is devastated but unrest partially releases
    if let Some(province) = state.provinces.get_mut(pid) {
        province.state.grievance = (province.state.grievance - 0.4).max(0.0);
        province.state.loyalty = 0.5; // new regime gets cautious goodwill
        province.state.garrison = 0;  // old garrison dissolved or switched sides
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;

    use crate::model::faction::GovernmentType;

    /// Set the mood of one province and calm every other.
    fn only_restless(province: &str, enlightenment: f32) -> GameState {
        let mut state = world_1680();
        for (id, p) in state.provinces.iter_mut() {
            let restless = id.0 == province;
            p.state.loyalty = if restless { 0.0 } else { 1.0 };
            p.state.grievance = if restless { 1.0 } else { 0.0 };
            p.state.enlightenment = enlightenment;
            p.state.garrison = 0;
        }
        state
    }

    /// Tick until something fires, or give up after 1,000 seasons.
    fn until_it_blows(state: &mut GameState) -> TickResult {
        let mut rng = seeded(3);
        for _ in 0..1000 {
            let mut result = TickResult::default();
            tick(state, &mut result, &mut rng);
            if !result.events_fired.is_empty() {
                return result;
            }
        }
        TickResult::default()
    }

    #[test]
    fn a_content_world_never_rises() {
        assert!(until_it_blows(&mut only_restless("", 0.0)).events_fired.is_empty());
    }

    #[test]
    fn a_provincial_revolt_throws_off_its_ruler() {
        let mut state = only_restless("bohemia", 0.0);
        state.provinces.get_mut(&pid("bohemia")).unwrap().state.garrison = 1;
        let before = state.factions[&fid("habsburg")].clone();
        let result = until_it_blows(&mut state);

        assert_eq!(result.events_fired, ["Revolt: Bohemia"]);
        let bohemia = &state.provinces[&pid("bohemia")].state;
        assert_eq!(bohemia.controller, None);
        assert_eq!(bohemia.governance, GovernanceType::Frontier);
        assert_eq!(bohemia.garrison, 0);
        assert!(bohemia.grievance < 1.0, "winning lets off steam");

        let after = &state.factions[&fid("habsburg")];
        assert!(after.stability < before.stability && after.prestige < before.prestige);
    }

    #[test]
    fn a_capital_rising_changes_the_government_not_the_map() {
        let mut state = only_restless("ile_de_france", 0.9);
        let result = until_it_blows(&mut state);
        let france = &state.factions[&fid("france")];
        assert_eq!(result.events_fired, [format!("Revolution: {}", france.name)]);
        assert_eq!(france.government_type, GovernmentType::ConstitutionalMonarchy);
        assert!(state.provinces[&pid("ile_de_france")].is_controlled_by(&fid("france")));
    }

    #[test]
    fn without_new_ideas_one_king_replaces_another() {
        let mut state = only_restless("ile_de_france", 0.1);
        until_it_blows(&mut state);
        assert_eq!(state.factions[&fid("france")].government_type, GovernmentType::AbsoluteMonarchy);
    }

    #[test]
    fn a_new_regime_repudiates_the_old_debts() {
        let mut state = only_restless("ile_de_france", 0.9);
        let france = state.factions.get_mut(&fid("france")).unwrap();
        france.is_bankrupt = true;
        france.bankruptcy_ticks = 40;
        france.treasury = -5000.0;
        until_it_blows(&mut state);
        let france = &state.factions[&fid("france")];
        assert!(!france.is_bankrupt);
        assert_eq!((france.bankruptcy_ticks, france.treasury), (0, -100.0));
    }

    #[test]
    fn colonies_are_not_this_systems_business() {
        let mut state = only_restless("jamaica", 0.5);
        assert!(until_it_blows(&mut state).events_fired.is_empty());
    }
}
