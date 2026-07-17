use crate::model::faction::{DomesticFactions, Faction, FactionId, GovernmentType};
use crate::model::province::{GovernanceType, Province, ProvinceId, TransformationType};
use rand::rngs::SmallRng;
use rand::Rng;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

// ── Event definitions ─────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventDef {
    pub id: String,
    pub title: String,
    pub description: String,
    pub trigger: TriggerCondition,
    #[serde(rename = "effect")]
    pub effects: Vec<EventEffect>,
    /// For flavour events: probability per tick when conditions met.
    pub chance: Option<f32>,
    #[serde(default)]
    pub repeatable: bool,
}

// ── Trigger conditions ────────────────────────────────────────────────────────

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

impl TriggerCondition {
    pub fn evaluate(
        &self,
        provinces: &BTreeMap<ProvinceId, crate::model::province::Province>,
        factions: &BTreeMap<FactionId, crate::model::faction::Faction>,
        current_tick: u32,
    ) -> bool {
        use TriggerCondition::*;
        match self {
            ProvinceGrievanceAbove { province_id, threshold } => provinces
                .get(&ProvinceId(province_id.clone()))
                .map(|p| p.state.grievance > *threshold)
                .unwrap_or(false),

            ProvinceEnlightenmentAbove { province_id, threshold } => provinces
                .get(&ProvinceId(province_id.clone()))
                .map(|p| p.state.enlightenment > *threshold)
                .unwrap_or(false),

            FactionTreasuryBelow { faction_id, threshold } => factions
                .get(&FactionId(faction_id.clone()))
                .map(|f| f.treasury < *threshold)
                .unwrap_or(false),

            FactionStabilityBelow { faction_id, threshold } => factions
                .get(&FactionId(faction_id.clone()))
                .map(|f| f.stability < *threshold)
                .unwrap_or(false),

            TurnAbsolute { tick } => current_tick == *tick,

            TurnRange { min_tick, max_tick } => {
                current_tick >= *min_tick && current_tick <= *max_tick
            }

            And { conditions } => conditions.iter().all(|c| c.evaluate(provinces, factions, current_tick)),
            Or { conditions } => conditions.iter().any(|c| c.evaluate(provinces, factions, current_tick)),
        }
    }
}

// ── Event effects ─────────────────────────────────────────────────────────────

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

// ── Pending / fired events ────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingEvent {
    pub def_id: String,
    pub title: String,
    pub effects: Vec<EventEffect>,
}

// ── Main evaluation ───────────────────────────────────────────────────────────

/// Evaluate all loaded event definitions and apply any that trigger.
pub fn evaluate(
    provinces: &mut BTreeMap<ProvinceId, Province>,
    factions: &mut BTreeMap<FactionId, crate::model::faction::Faction>,
    event_defs: &[EventDef],
    fired_ids: &mut BTreeSet<String>,
    current_tick: u32,
    fired_titles: &mut Vec<String>,
    log: &mut Vec<String>,
    rng: &mut SmallRng,
) {
    // Snapshot for condition evaluation (before applying effects this tick)
    let prov_snap: BTreeMap<ProvinceId, Province> = provinces.clone();
    let fact_snap: BTreeMap<FactionId, crate::model::faction::Faction> = factions.clone();

    for def in event_defs {
        // Skip non-repeatable events that already fired
        if !def.repeatable && fired_ids.contains(&def.id) {
            continue;
        }

        // Check trigger condition
        if !def.trigger.evaluate(&prov_snap, &fact_snap, current_tick) {
            continue;
        }

        // For flavour events, roll chance
        if let Some(chance) = def.chance {
            if rng.gen::<f32>() > chance {
                continue;
            }
        }

        // Apply effects
        apply_effects(provinces, factions, &def.effects, log);

        fired_titles.push(def.title.clone());
        log.push(format!("  [EVENT] {}", def.title));
        log.push(format!("    {}", def.description));

        if !def.repeatable {
            fired_ids.insert(def.id.clone());
        }
    }
}

pub fn apply_effects(
    provinces: &mut BTreeMap<ProvinceId, Province>,
    factions: &mut BTreeMap<FactionId, crate::model::faction::Faction>,
    effects: &[EventEffect],
    log: &mut Vec<String>,
) {
    for effect in effects {
        match effect {
            EventEffect::ModifyGrievance { province_id, delta } => {
                if let Some(p) = provinces.get_mut(&ProvinceId(province_id.clone())) {
                    p.state.grievance = (p.state.grievance + delta).clamp(0.0, 1.0);
                }
            }
            EventEffect::ModifyLoyalty { province_id, delta } => {
                if let Some(p) = provinces.get_mut(&ProvinceId(province_id.clone())) {
                    p.state.loyalty = (p.state.loyalty + delta).clamp(0.0, 1.0);
                }
            }
            EventEffect::ModifyTreasury { faction_id, delta } => {
                if let Some(f) = factions.get_mut(&FactionId(faction_id.clone())) {
                    f.treasury += delta;
                }
            }
            EventEffect::ModifyStability { faction_id, delta } => {
                if let Some(f) = factions.get_mut(&FactionId(faction_id.clone())) {
                    f.stability = (f.stability + delta).clamp(0.0, 1.0);
                }
            }
            EventEffect::LogMessage { message } => {
                log.push(format!("    {}", message));
            }
            EventEffect::TriggerIndependenceVote { province_id } => {
                log.push(format!("    Independence vote triggered in {}", province_id));
            }
            EventEffect::SpawnArmy { faction_id, province_id, name, size } => {
                log.push(format!(
                    "    {} spawns army '{}' ({} regts) at {}",
                    faction_id, name, size, province_id
                ));
            }
        }
    }
}

// ── Built-in checks (always run, regardless of TOML events) ───────────────────

pub fn check_independence_crises(
    provinces: &mut BTreeMap<ProvinceId, Province>,
    factions: &mut BTreeMap<FactionId, Faction>,
    fired_titles: &mut Vec<String>,
    log: &mut Vec<String>,
    rng: &mut SmallRng,
) {
    let crises: Vec<(ProvinceId, f32, String)> = provinces
        .iter()
        .filter(|(_, p)| p.is_colonial() && p.independence_risk() > 0.72)
        .map(|(id, p)| (id.clone(), p.independence_risk(), p.name.clone()))
        .collect();

    for (pid, risk, name) in crises {
        if rng.gen::<f32>() < 0.05 {
            if let Some(province) = provinces.get_mut(&pid) {
                if let Some(emerging) = province.emerging_nations.first().cloned() {
                    let faction_id = FactionId::from_name(&emerging.name);

                    // Create the new faction if it doesn't exist yet
                    if !factions.contains_key(&faction_id) {
                        let gov = government_for_independence(
                            emerging.transformation_type,
                            province.state.enlightenment,
                        );
                        let dev = province.state.development.as_f32();
                        // A breakaway fights the way its former master drilled it.
                        let culture = province
                            .state
                            .controller
                            .as_ref()
                            .and_then(|c| factions.get(c))
                            .map(|f| f.military_culture)
                            .unwrap_or(
                                crate::model::military::MilitaryCulture::WesternEuropean,
                            );
                        let new_faction = Faction {
                            id: faction_id.clone(),
                            name: emerging.name.clone(),
                            adjective: emerging.name.clone(), // approximate
                            government_type: gov,
                            capital: pid.clone(),
                            treasury: 50.0 + dev * 80.0,
                            debt: 0.0,
                            stability: 0.60,
                            prestige: 0.30,
                            domestic_factions: DomesticFactions::default(),
                            trade_policies: std::collections::BTreeMap::new(),
                            manpower: (200.0 + dev * 150.0) as u32,
                            naval_manpower: 0,
                            is_bankrupt: false,
                            bankruptcy_ticks: 0,
                            reputation: 0.5,
                            aggression: 0.3,
                            primary_faith: province.state.dominant_faith,
                            rivals: Vec::new(),
                            military_culture: culture,
                        };
                        factions.insert(faction_id.clone(), new_faction);
                    }

                    // Hand the province to the new faction
                    province.state.controller = Some(faction_id.clone());
                    province.state.governance = GovernanceType::CoreTerritory;
                    province.state.grievance = 0.15;
                    province.state.loyalty = 0.85; // euphoria of independence
                    province.state.garrison = 0;

                    log.push(format!(
                        "  *** {} has declared independence as the {}! ***",
                        name, emerging.name
                    ));
                    fired_titles.push(format!("Independence: {}", emerging.name));
                }
            }
        } else {
            log.push(format!(
                "  [CRISIS] {} — independence risk {:.0}%",
                name,
                risk * 100.0
            ));
        }
    }
}

/// Choose a government type appropriate for this kind of independence.
fn government_for_independence(t: TransformationType, enlightenment: f32) -> GovernmentType {
    match t {
        TransformationType::RepublicanRevolution => GovernmentType::Republic,
        TransformationType::CompanyBreakaway => GovernmentType::MerchantRepublic,
        TransformationType::ColonialIndependence if enlightenment > 0.40 => {
            GovernmentType::Republic
        }
        TransformationType::ColonialIndependence => GovernmentType::ConstitutionalMonarchy,
        TransformationType::NationalLiberation => GovernmentType::TribalConfederacy,
        TransformationType::FrontierConsolidation => GovernmentType::TribalConfederacy,
        _ => GovernmentType::AbsoluteMonarchy,
    }
}

pub fn check_bankruptcy(
    factions: &mut BTreeMap<FactionId, crate::model::faction::Faction>,
    log: &mut Vec<String>,
) {
    for faction in factions.values_mut() {
        // Declare bankruptcy when treasury falls below -500
        if !faction.is_bankrupt && faction.treasury < -500.0 {
            faction.is_bankrupt = true;
            faction.bankruptcy_ticks = 0;
            // Immediate shock: creditors seize assets, military goes unpaid
            faction.stability = (faction.stability - 0.15).max(0.0);
            faction.prestige = (faction.prestige - 0.20).max(0.0);
            log.push(format!(
                "  *** [BANKRUPTCY] {} has gone bankrupt! Treasury: {:.0}g — creditors unpaid, army wages in arrears. ***",
                faction.name, faction.treasury
            ));
        }

        if faction.is_bankrupt {
            faction.bankruptcy_ticks += 1;
            let t = faction.bankruptcy_ticks;

            // Exponential stability drain: negligible at first, severe after years.
            // drain = 0.001 * (1 + t/30)^2
            // t=1 (1 season):  ~0.001  — barely felt
            // t=40 (10 years): ~0.007  — serious unrest
            // t=80 (20 years): ~0.019  — near-collapse
            let exponent = (1.0 + t as f32 / 30.0).powi(2);
            let drain = 0.001 * exponent;
            faction.stability = (faction.stability - drain).max(0.0);

            // Narrative messages at escalating thresholds
            if t == 8 {
                log.push(format!(
                    "  [{}] Two years without pay — soldiers desert, tax collectors flee. Unrest spreads.",
                    faction.name
                ));
            } else if t == 20 {
                log.push(format!(
                    "  [{}] Five years of insolvency. Regional governors withhold taxes. Peasant revolts reported.",
                    faction.name
                ));
            } else if t == 40 {
                log.push(format!(
                    "  [{}] A DECADE of bankruptcy. The lower classes have risen. Provincial militias refuse orders.",
                    faction.name
                ));
            } else if t == 80 {
                log.push(format!(
                    "  [{}] TWENTY YEARS of ruin. The regime teeters. Revolution is imminent.",
                    faction.name
                ));
            }

            // Forced austerity crawl toward solvency
            faction.treasury += 15.0;
        }
    }
}
