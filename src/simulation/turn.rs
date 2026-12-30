use crate::simulation::events::EventDef;
use crate::GameState;
use anyhow::Result;
use rand::rngs::SmallRng;
use serde::{Deserialize, Serialize};

// ── Calendar ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Season {
    Spring,
    Summer,
    Autumn,
    Winter,
}

impl Season {
    pub fn next(self) -> Self {
        match self {
            Season::Spring => Season::Summer,
            Season::Summer => Season::Autumn,
            Season::Autumn => Season::Winter,
            Season::Winter => Season::Spring,
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Season::Spring => "Spring",
            Season::Summer => "Summer",
            Season::Autumn => "Autumn",
            Season::Winter => "Winter",
        }
    }

    pub fn production_modifier(self) -> f32 {
        match self {
            Season::Spring => 1.0,
            Season::Summer => 1.15,
            Season::Autumn => 1.05,
            Season::Winter => 0.75,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct GameDate {
    pub year: u16,
    pub season: Season,
}

impl GameDate {
    pub fn absolute_tick(self) -> u32 {
        let years_elapsed = self.year as u32 - 1680;
        let season_offset = match self.season {
            Season::Spring => 0,
            Season::Summer => 1,
            Season::Autumn => 2,
            Season::Winter => 3,
        };
        years_elapsed * 4 + season_offset
    }

    pub fn advance(&mut self) {
        self.season = self.season.next();
        if self.season == Season::Spring {
            self.year += 1;
        }
    }

    pub fn display(&self) -> String {
        format!("{} {}", self.season.display_name(), self.year)
    }
}

// ── Tick result ───────────────────────────────────────────────────────────────

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct TickResult {
    pub date: Option<GameDate>,
    pub events_fired: Vec<String>,
    pub log: Vec<String>,
}

impl TickResult {
    pub fn log(&mut self, msg: impl Into<String>) {
        self.log.push(msg.into());
    }
}

// ── Main tick ─────────────────────────────────────────────────────────────────

pub fn advance(state: &mut GameState, rng: &mut SmallRng) -> Result<TickResult> {
    let mut result = TickResult::default();
    result.date = Some(state.date);

    let tick = state.date.absolute_tick();

    // 0. The navy: fleet movement, sea battles, and blockades — must precede
    //    trade (blocked zones raise route costs) and army movement
    //    (amphibious hops need sea control).
    super::navy::tick(state, &mut result, rng);

    // 1. Economic: production → trade flow → prices → revenue
    super::trade::tick(state, &mut result, rng);

    // 2. Military attrition
    super::combat::supply_tick(state, &mut result);

    // 2b. Physical military: movement, battles, sieges, occupation
    super::military::tick(state, &mut result, rng);

    // 3. Colonial: loyalty/grievance
    super::colonial::tick(state, &mut result);

    // 3b. Population: growth on plenty, famine on want, towns on prosperity
    super::population::tick(state, &mut result, rng);

    // 4. Enlightenment spread
    enlightenment_tick(state);

    // 5. TOML-driven events (loaded at campaign start)
    let event_defs: Vec<EventDef> = state.event_defs.clone();
    super::events::evaluate(
        &mut state.provinces,
        &mut state.factions,
        &event_defs,
        &mut state.fired_event_ids,
        tick,
        &mut result.events_fired,
        &mut result.log,
        rng,
    );

    // 6a. Regional uprisings (core territory revolts, capital revolutions)
    super::uprisings::tick(state, &mut result, rng);

    // 6b. Built-in structural checks
    super::events::check_independence_crises(
        &mut state.provinces,
        &mut state.factions,
        &mut result.events_fired,
        &mut result.log,
        rng,
    );
    super::events::check_bankruptcy(&mut state.factions, &mut result.log);

    // 6c. Factions that hold no territory cease to exist
    remove_landless_factions(state, &mut result);

    // 6d. Stability slowly mends in peacetime — order returns unless war,
    //     bankruptcy, or fresh revolts keep tearing it down
    stability_recovery(state);

    // 7. AI decisions (including war)
    super::ai::decide(state, &mut result, rng);

    // 8. Advance calendar
    state.date.advance();

    Ok(result)
}

/// A faction that controls no provinces has been annexed, partitioned, or
/// dissolved — remove it and everything that references it. (Freshly spawned
/// independence factions always receive provinces at creation, so they are
/// never culled here.)
fn remove_landless_factions(state: &mut GameState, result: &mut TickResult) {
    use std::collections::BTreeSet;

    let landed: BTreeSet<_> = state
        .provinces
        .values()
        .filter_map(|p| p.state.controller.clone())
        .collect();

    let dead: Vec<_> = state
        .factions
        .keys()
        .filter(|fid| !landed.contains(*fid))
        .cloned()
        .collect();

    for fid in &dead {
        let name = state
            .factions
            .get(fid)
            .map(|f| f.name.clone())
            .unwrap_or_else(|| fid.0.clone());
        result.log(format!("  [COLLAPSE] {} has ceased to exist.", name));

        state.factions.remove(fid);
        state.armies.retain(|a| &a.owner != fid);
        state.fleets.retain(|f| &f.owner != fid);

        // Lift any occupations it was maintaining.
        for p in state.provinces.values_mut() {
            if p.state.occupier.as_ref() == Some(fid) {
                p.state.occupier = None;
            }
        }

        // Strike it from wars; wars with an empty side end.
        let war_ids: Vec<_> = state.diplomacy.wars.keys().cloned().collect();
        for wid in war_ids {
            let Some(war) = state.diplomacy.wars.get_mut(&wid) else { continue };
            war.attackers.retain(|f| f != fid);
            war.defenders.retain(|f| f != fid);
            if war.attackers.is_empty() || war.defenders.is_empty() {
                let war_name = war.name.clone();
                state.diplomacy.wars.remove(&wid);
                result.log(format!("  [PEACE] {} ends — a belligerent no longer exists.", war_name));
            }
        }

        // Void treaties and relations involving it.
        state.diplomacy.treaties.retain(|_, t| !t.parties.contains(fid));
        state.diplomacy.relations.retain(|(a, b), _| a != fid && b != fid);
    }
}

/// At peace and solvent, a state's administration slowly restores order:
/// stability climbs toward 0.7. Without this, one bad decade left empires
/// pinned at zero stability forever — ungovernable but immortal.
fn stability_recovery(state: &mut GameState) {
    use std::collections::BTreeSet;
    let mut at_war: BTreeSet<crate::model::faction::FactionId> = BTreeSet::new();
    for war in state.diplomacy.wars.values() {
        at_war.extend(war.attackers.iter().cloned());
        at_war.extend(war.defenders.iter().cloned());
    }
    for (fid, faction) in state.factions.iter_mut() {
        if !at_war.contains(fid) && !faction.is_bankrupt && faction.stability < 0.7 {
            faction.stability = (faction.stability + 0.0015).min(0.7);
        }
    }
}

fn enlightenment_tick(state: &mut GameState) {
    use std::collections::BTreeMap;

    let season_mod = state.date.season.production_modifier();

    // 1. Compute subregion average enlightenment from current values (read-only pass).
    let mut subregion_sum: BTreeMap<String, (f32, u32)> = BTreeMap::new();
    for p in state.provinces.values() {
        let e = subregion_sum.entry(p.subregion.clone()).or_insert((0.0, 0));
        e.0 += p.state.enlightenment;
        e.1 += 1;
    }
    let subregion_avg: BTreeMap<String, f32> = subregion_sum
        .into_iter()
        .map(|(k, (sum, n))| (k, if n > 0 { sum / n as f32 } else { 0.0 }))
        .collect();

    // 2. Compute max enlightenment of each province's sea-zone neighbours.
    //    Two provinces sharing a sea zone can exchange ideas.
    use crate::model::sea_zone::SeaZoneId;
    let sea_zone_max: BTreeMap<SeaZoneId, f32> = {
        let mut zone_max: BTreeMap<SeaZoneId, f32> = BTreeMap::new();
        for p in state.provinces.values() {
            for z in &p.sea_zone_access {
                let entry = zone_max.entry(z.clone()).or_insert(0.0);
                *entry = entry.max(p.state.enlightenment);
            }
        }
        zone_max
    };

    // 3. Update each province.
    for p in state.provinces.values_mut() {
        let dev = p.state.development.as_f32();

        // Intrinsic growth: universities, printing presses, literate merchant class.
        // Very slow on its own — Enlightenment needs contact to thrive.
        let own_growth = 0.0003 * dev * season_mod;

        // Contagion from adjacent subregions (land spread).
        let land_spread: f32 = state.adjacency
            .adjacent_to(p.subregion.as_str())
            .iter()
            .filter_map(|adj| subregion_avg.get(adj))
            .map(|&avg| (avg - p.state.enlightenment).max(0.0))
            .fold(0.0_f32, f32::max)
            * 0.0008;

        // Sea spread: ideas flow along trade routes.
        let sea_spread: f32 = p.sea_zone_access
            .iter()
            .filter_map(|z| sea_zone_max.get(z))
            .map(|&max_e| (max_e - p.state.enlightenment).max(0.0))
            .fold(0.0_f32, f32::max)
            * 0.0005;

        let delta = (own_growth + land_spread + sea_spread) * season_mod;
        p.state.enlightenment = (p.state.enlightenment + delta).clamp(0.0, 1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;

    use crate::model::diplomacy::{Treaty, TreatyType};

    #[test]
    fn four_seasons_make_a_year() {
        let mut date = GameDate { year: 1680, season: Season::Spring };
        let mut seen = Vec::new();
        for _ in 0..4 {
            seen.push(date.display());
            date.advance();
        }
        assert_eq!(seen, ["Spring 1680", "Summer 1680", "Autumn 1680", "Winter 1680"]);
        assert_eq!(date.display(), "Spring 1681");
    }

    #[test]
    fn ticks_count_seasons_since_1680() {
        let mut date = GameDate { year: 1680, season: Season::Spring };
        for expected in 0..560 {
            assert_eq!(date.absolute_tick(), expected);
            date.advance();
        }
        assert_eq!(date.year, 1820);
    }

    #[test]
    fn harvests_peak_in_summer_and_fail_in_winter() {
        let output = Season::production_modifier;
        assert!(output(Season::Summer) > output(Season::Autumn));
        assert!(output(Season::Autumn) > output(Season::Spring));
        assert!(output(Season::Winter) < output(Season::Spring));
    }

    #[test]
    fn a_tick_reports_the_season_it_played() {
        let mut state = world_1680();
        let result = state.advance_tick().unwrap();
        assert_eq!(result.date.unwrap().display(), "Spring 1680");
        assert_eq!(state.date.display(), "Summer 1680");
    }

    fn stability_after(edit: impl FnOnce(&mut GameState)) -> f32 {
        let mut state = world_1680();
        state.factions.get_mut(&fid("france")).unwrap().stability = 0.5;
        edit(&mut state);
        stability_recovery(&mut state);
        state.factions[&fid("france")].stability
    }

    #[test]
    fn order_returns_in_peace_but_not_in_war_or_bankruptcy() {
        assert!(stability_after(|_| {}) > 0.5);
        assert_eq!(stability_after(|s| { start_war(&mut s.diplomacy, "spain", "france"); }), 0.5);
        assert_eq!(stability_after(|s| s.factions.get_mut(&fid("france")).unwrap().is_bankrupt = true), 0.5);
    }

    #[test]
    fn recovery_stops_at_seventy_percent_and_takes_nothing_away() {
        let mut state = world_1680();
        state.factions.get_mut(&fid("france")).unwrap().stability = 0.6;
        state.factions.get_mut(&fid("spain")).unwrap().stability = 0.9;
        for _ in 0..1000 {
            stability_recovery(&mut state);
        }
        assert_eq!(state.factions[&fid("france")].stability, 0.7);
        assert_eq!(state.factions[&fid("spain")].stability, 0.9);
    }

    #[test]
    fn a_fallen_state_leaves_nothing_behind() {
        let mut state = world_1680();
        let (venice, ottoman) = (fid("venice"), fid("ottoman"));
        state.armies = vec![an_army(1, "venice", "greece", 2, 1.0), an_army(2, "ottoman", "greece", 2, 1.0)];
        state.fleets = vec![a_fleet(1, "venice", "adriatic_sea", 2, 1.0)];
        state.provinces.get_mut(&pid("greece")).unwrap().state.occupier = Some(venice.clone());
        start_war(&mut state.diplomacy, "venice", "ottoman");
        let id = state.diplomacy.next_treaty_id();
        state.diplomacy.treaties.insert(id.clone(), Treaty {
            id,
            treaty_type: TreatyType::DefensiveAlliance,
            parties: vec![venice.clone(), fid("habsburg")],
            signed_turn: 0,
            expires_turn: None,
            annual_subsidy: 0.0,
        });
        state.provinces.get_mut(&pid("republic_of_venice")).unwrap().state.controller = Some(ottoman.clone());

        let mut result = TickResult::default();
        remove_landless_factions(&mut state, &mut result);

        assert!(!state.factions.contains_key(&venice));
        assert_eq!(state.armies.len(), 1, "the Ottoman army stays");
        assert!(state.fleets.is_empty() && state.diplomacy.treaties.is_empty());
        assert!(state.diplomacy.wars.is_empty(), "there is nobody left to fight");
        assert_eq!(state.provinces[&pid("greece")].state.occupier, None);
        assert!(result.log.iter().any(|l| l.contains("[COLLAPSE]")));
    }

    #[test]
    fn a_war_goes_on_when_only_one_ally_falls() {
        let mut state = world_1680();
        let war = start_war(&mut state.diplomacy, "ottoman", "habsburg");
        state.diplomacy.wars.get_mut(&war).unwrap().defenders.push(fid("venice"));
        state.provinces.get_mut(&pid("republic_of_venice")).unwrap().state.controller = Some(fid("ottoman"));
        remove_landless_factions(&mut state, &mut TickResult::default());
        assert_eq!(state.diplomacy.wars[&war].defenders, [fid("habsburg")]);
    }

    #[test]
    fn ideas_only_accumulate_and_travel_from_the_enlightened() {
        let spread = |england: f32| {
            let mut state = world_1680();
            for p in state.provinces.values_mut() {
                p.state.enlightenment = if p.is_controlled_by(&fid("england")) { england } else { 0.0 };
            }
            for _ in 0..40 {
                enlightenment_tick(&mut state);
            }
            assert!(state.provinces.values().all(|p| (0.0..=1.0).contains(&p.state.enlightenment)));
            state.provinces[&pid("holland")].state.enlightenment
        };
        assert!(spread(0.0) > 0.0, "every province learns a little by itself");
        assert!(spread(1.0) > spread(0.0), "Holland reads English pamphlets");
    }
}
