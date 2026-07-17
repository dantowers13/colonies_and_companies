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
