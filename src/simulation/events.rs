use crate::simulation::turn::TickResult;
use crate::GameState;
use rand::rngs::SmallRng;
use rand::Rng;
use serde::{Deserialize, Serialize};

// ── Event definitions ─────────────────────────────────────────────────────────

/// An event trigger loaded from data files.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventDef {
    pub id: String,
    pub title: String,
    pub description: String,
    pub trigger: TriggerCondition,
    pub effect: Vec<EventEffect>,
    /// For flavour events: probability per tick when conditions met (0.0–1.0).
    pub chance: Option<f32>,
    /// Whether this event can fire multiple times.
    pub repeatable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TriggerCondition {
    ProvinceGrievanceAbove { province_id: String, threshold: f32 },
    ProvinceEnlightenmentAbove { province_id: String, threshold: f32 },
    FactionTreasuryBelow { faction_id: String, threshold: f32 },
    FactionStabilityBelow { faction_id: String, threshold: f32 },
    TurnAbsolute { tick: u32 },
    TurnRange { min_tick: u32, max_tick: u32 },
    And { conditions: Vec<TriggerCondition> },
    Or { conditions: Vec<TriggerCondition> },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EventEffect {
    ModifyGrievance { province_id: String, delta: f32 },
    ModifyLoyalty { province_id: String, delta: f32 },
    ModifyTreasury { faction_id: String, delta: f32 },
    ModifyStability { faction_id: String, delta: f32 },
    TriggerIndependenceVote { province_id: String },
    SpawnArmy { faction_id: String, province_id: String, name: String, size: u32 },
    LogMessage { message: String },
}

// ── Pending events ────────────────────────────────────────────────────────────

/// An event that has been queued but not yet applied.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingEvent {
    pub def_id: String,
    pub title: String,
    pub effects: Vec<EventEffect>,
}

// ── Evaluation ────────────────────────────────────────────────────────────────

/// Evaluate all conditional triggers and fire any that match.
pub fn evaluate(state: &mut GameState, result: &mut TickResult, rng: &mut SmallRng) {
    // Drain pending events and apply them
    let pending = std::mem::take(&mut state.pending_events);
    for event in pending {
        apply_effects(state, &event.effects, result);
        result.events_fired.push(event.title.clone());
        result.log(format!("  EVENT: {}", event.title));
    }

    // Built-in conditional checks (supplement TOML-driven events)
    check_colonial_independence(state, result, rng);
    check_bankruptcy(state, result);
}

fn check_colonial_independence(
    state: &mut GameState,
    result: &mut TickResult,
    rng: &mut SmallRng,
) {
    use crate::model::province::ProvinceId;

    let crises: Vec<ProvinceId> = state
        .provinces
        .iter()
        .filter(|(_, p)| p.is_colonial() && p.independence_risk() > 0.85)
        .map(|(id, _)| id.clone())
        .collect();

    for pid in crises {
        // 5% chance per tick of actual independence declaration at high risk
        if rng.gen::<f32>() < 0.05 {
            if let Some(province) = state.provinces.get_mut(&pid) {
                if let Some(emerging) = province.emerging_nations.first().cloned() {
                    result.events_fired.push(format!(
                        "Independence: {} declared as {}",
                        province.name, emerging.name
                    ));
                    result.log(format!(
                        "  *** {} has declared independence as the {}! ***",
                        province.name, emerging.name
                    ));
                    // Reset loyalty/grievance; controller change handled by diplomacy
                    province.state.grievance = 0.3;
                    province.state.loyalty = 0.8;
                }
            }
        }
    }
}

fn check_bankruptcy(state: &mut GameState, result: &mut TickResult) {
    for faction in state.factions.values_mut() {
        if faction.is_bankrupt {
            faction.stability = (faction.stability - 0.05).max(0.0);
            faction.prestige = (faction.prestige - 0.02).max(0.0);
            result.log(format!(
                "  {} is bankrupt — stability deteriorating.",
                faction.name
            ));
        }
    }
}

fn apply_effects(state: &mut GameState, effects: &[EventEffect], result: &mut TickResult) {
    use crate::model::province::ProvinceId;
    use crate::model::faction::FactionId;

    for effect in effects {
        match effect {
            EventEffect::ModifyGrievance { province_id, delta } => {
                if let Some(p) = state.provinces.get_mut(&ProvinceId(province_id.clone())) {
                    p.state.grievance = (p.state.grievance + delta).clamp(0.0, 1.0);
                }
            }
            EventEffect::ModifyLoyalty { province_id, delta } => {
                if let Some(p) = state.provinces.get_mut(&ProvinceId(province_id.clone())) {
                    p.state.loyalty = (p.state.loyalty + delta).clamp(0.0, 1.0);
                }
            }
            EventEffect::ModifyTreasury { faction_id, delta } => {
                if let Some(f) = state.factions.get_mut(&FactionId(faction_id.clone())) {
                    f.treasury += delta;
                }
            }
            EventEffect::ModifyStability { faction_id, delta } => {
                if let Some(f) = state.factions.get_mut(&FactionId(faction_id.clone())) {
                    f.stability = (f.stability + delta).clamp(0.0, 1.0);
                }
            }
            EventEffect::LogMessage { message } => {
                result.log(format!("  {}", message));
            }
            EventEffect::TriggerIndependenceVote { province_id } => {
                result.log(format!("  Independence vote triggered in {}", province_id));
            }
            EventEffect::SpawnArmy { faction_id, province_id, name, size } => {
                result.log(format!(
                    "  Spawning army '{}' ({} regiments) for {} in {}",
                    name, size, faction_id, province_id
                ));
            }
        }
    }
}
