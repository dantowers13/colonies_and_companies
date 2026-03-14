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

    /// Seasonal production modifier (e.g., winter reduces grain output).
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
    /// Total ticks elapsed since the campaign start (1680, Spring = tick 0).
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

/// Summary of everything that happened in one tick — for display and AI reasoning.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct TickResult {
    pub date: Option<GameDate>,
    pub economic_reports: Vec<crate::model::economy::FinancialReport>,
    pub battles: Vec<crate::model::military::BattleResult>,
    pub events_fired: Vec<String>,
    pub independence_crises: Vec<String>,
    pub log: Vec<String>,
}

impl TickResult {
    pub fn log(&mut self, msg: impl Into<String>) {
        self.log.push(msg.into());
    }
}

// ── Main tick orchestration ───────────────────────────────────────────────────

/// Advance the game state by one seasonal tick. All sub-systems are called here.
pub fn advance(state: &mut GameState, rng: &mut SmallRng) -> Result<TickResult> {
    let mut result = TickResult::default();
    result.date = Some(state.date);

    result.log(format!("=== {} ===", state.date.display()));

    // 1. Economic tick: production → trade flow → state revenue
    super::trade::tick(state, &mut result, rng);

    // 2. Military attrition and supply
    super::combat::supply_tick(state, &mut result);

    // 3. Colonial dynamics: loyalty/grievance accumulation
    super::colonial::tick(state, &mut result);

    // 4. Enlightenment spread along trade routes
    enlightenment_tick(state, &mut result);

    // 5. Event evaluation (conditional triggers)
    super::events::evaluate(state, &mut result, rng);

    // 6. AI decisions
    super::ai::decide(state, &mut result, rng);

    // 7. Advance the calendar
    state.date.advance();

    Ok(result)
}

fn enlightenment_tick(state: &mut GameState, result: &mut TickResult) {
    use crate::model::province::ProvinceId;
    use std::collections::BTreeMap;

    // Collect neighbour enlightenment levels (naive diffusion — proper graph walk in trade.rs)
    let snapshot: BTreeMap<ProvinceId, f32> = state
        .provinces
        .iter()
        .map(|(id, p)| (id.clone(), p.state.enlightenment))
        .collect();

    let season_mod = state.date.season.production_modifier();

    for province in state.provinces.values_mut() {
        // Base spread from own development
        let base = 0.001 * province.state.development.as_f32() * season_mod;
        // Suppression by autocratic governors
        let suppression = if province.state.governance
            == crate::model::province::GovernanceType::CoreTerritory
        {
            // Checked via owning faction's government type — simplified here
            0.0f32
        } else {
            0.0
        };
        let delta = (base - suppression).max(0.0);
        province.state.enlightenment = (province.state.enlightenment + delta).clamp(0.0, 1.0);
    }

    let mean = snapshot.values().sum::<f32>() / snapshot.len().max(1) as f32;
    if mean > 0.3 {
        result.log(format!("  Global Enlightenment mean: {:.2}", mean));
    }
}
