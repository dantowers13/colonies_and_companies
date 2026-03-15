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

    // 1. Economic: production → trade flow → prices → revenue
    super::trade::tick(state, &mut result, rng);

    // 2. Military attrition
    super::combat::supply_tick(state, &mut result);

    // 3. Colonial: loyalty/grievance
    super::colonial::tick(state, &mut result);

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
        &mut result.events_fired,
        &mut result.log,
        rng,
    );
    super::events::check_bankruptcy(&mut state.factions, &mut result.log);

    // 7. AI decisions (including war)
    super::ai::decide(state, &mut result, rng);

    // 8. Advance calendar
    state.date.advance();

    Ok(result)
}

fn enlightenment_tick(state: &mut GameState) {
    let season_mod = state.date.season.production_modifier();
    for province in state.provinces.values_mut() {
        let base = 0.0015 * province.state.development.as_f32() * season_mod;
        province.state.enlightenment = (province.state.enlightenment + base).clamp(0.0, 1.0);
    }
}
