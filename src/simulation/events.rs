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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;

    use crate::model::military::MilitaryCulture;
    use crate::model::province::EmergingNation;
    use TriggerCondition::*;

    type World = (BTreeMap<ProvinceId, Province>, BTreeMap<FactionId, Faction>);

    /// Virginia, half aggrieved and half enlightened, under England.
    fn little_world() -> World {
        let mut virginia = a_province("virginia", "america", Some("england"));
        virginia.state.governance = GovernanceType::CrownColony;
        virginia.state.grievance = 0.5;
        virginia.state.enlightenment = 0.5;
        virginia.state.loyalty = 0.5;
        virginia.emerging_nations.push(EmergingNation {
            name: "United States".into(),
            transformation_type: TransformationType::ColonialIndependence,
            key_triggers: vec![],
        });
        (
            BTreeMap::from([(virginia.id.clone(), virginia)]),
            BTreeMap::from([(fid("england"), a_faction("england", "london"))]),
        )
    }

    fn holds(trigger: TriggerCondition, tick: u32) -> bool {
        let (provinces, factions) = little_world();
        trigger.evaluate(&provinces, &factions, tick)
    }

    fn grievance_above(threshold: f32) -> TriggerCondition {
        ProvinceGrievanceAbove { province_id: "virginia".into(), threshold }
    }

    fn event(id: &str, trigger: TriggerCondition, effects: Vec<EventEffect>) -> EventDef {
        EventDef {
            id: id.into(),
            title: id.into(),
            description: String::new(),
            trigger,
            effects,
            chance: None,
            repeatable: false,
        }
    }

    /// Evaluate for `ticks` and return the titles fired, in order.
    fn fire(defs: &[EventDef], world: &mut World, ticks: u32) -> Vec<String> {
        let (mut ids, mut titles, mut log) = (BTreeSet::new(), Vec::new(), Vec::new());
        let mut rng = seeded(1);
        for tick in 0..ticks {
            evaluate(&mut world.0, &mut world.1, defs, &mut ids, tick, &mut titles, &mut log, &mut rng);
        }
        titles
    }

    #[test]
    fn province_triggers_compare_strictly_above() {
        assert!(holds(grievance_above(0.49), 0));
        assert!(!holds(grievance_above(0.5), 0), "equal is not above");
        let enlightened = |t| ProvinceEnlightenmentAbove { province_id: "virginia".into(), threshold: t };
        assert!(holds(enlightened(0.4), 0));
        assert!(!holds(enlightened(0.6), 0));
    }

    #[test]
    fn faction_triggers_compare_strictly_below() {
        let poor = |t| FactionTreasuryBelow { faction_id: "england".into(), threshold: t };
        assert!(holds(poor(1000.1), 0) && !holds(poor(1000.0), 0));
        let shaky = |t| FactionStabilityBelow { faction_id: "england".into(), threshold: t };
        assert!(holds(shaky(0.8), 0) && !holds(shaky(0.6), 0));
    }

    #[test]
    fn a_trigger_on_something_unknown_never_holds() {
        assert!(!holds(ProvinceGrievanceAbove { province_id: "atlantis".into(), threshold: -1.0 }, 0));
        assert!(!holds(FactionTreasuryBelow { faction_id: "narnia".into(), threshold: 1e9 }, 0));
    }

    #[test]
    fn turn_triggers_include_both_ends() {
        let window = || TurnRange { min_tick: 10, max_tick: 20 };
        for (tick, expected) in [(9, false), (10, true), (20, true), (21, false)] {
            assert_eq!(holds(window(), tick), expected, "tick {tick}");
        }
        assert!(holds(TurnAbsolute { tick: 7 }, 7) && !holds(TurnAbsolute { tick: 7 }, 8));
    }

    #[test]
    fn compound_triggers_nest() {
        let (yes, no) = (|| grievance_above(0.1), || grievance_above(0.9));
        assert!(!holds(And { conditions: vec![yes(), no()] }, 0));
        assert!(holds(Or { conditions: vec![no(), yes()] }, 0));
        assert!(holds(And { conditions: vec![yes(), Or { conditions: vec![no(), yes()] }] }, 0));
    }

    #[test]
    fn effects_apply_and_shares_stay_between_zero_and_one() {
        let (mut provinces, mut factions) = little_world();
        let id = || "virginia".to_string();
        let england = || "england".to_string();
        let mut log = Vec::new();
        apply_effects(
            &mut provinces,
            &mut factions,
            &[
                EventEffect::ModifyGrievance { province_id: id(), delta: 5.0 },
                EventEffect::ModifyLoyalty { province_id: id(), delta: -5.0 },
                EventEffect::ModifyTreasury { faction_id: england(), delta: -1500.0 },
                EventEffect::ModifyStability { faction_id: england(), delta: 5.0 },
                EventEffect::LogMessage { message: "Tea in the harbour".into() },
            ],
            &mut log,
        );
        let virginia = &provinces[&pid("virginia")].state;
        assert_eq!((virginia.grievance, virginia.loyalty), (1.0, 0.0));
        let england = &factions[&fid("england")];
        assert_eq!((england.treasury, england.stability), (-500.0, 1.0), "treasuries may go negative");
        assert!(log[0].contains("Tea in the harbour"));
    }

    #[test]
    fn one_off_events_fire_once_and_repeatable_ones_every_time() {
        let once = event("once", grievance_above(0.1), vec![]);
        let mut again = event("again", grievance_above(0.1), vec![]);
        again.repeatable = true;
        let fired = fire(&[once, again], &mut little_world(), 5);
        assert_eq!(fired.iter().filter(|t| *t == "once").count(), 1);
        assert_eq!(fired.iter().filter(|t| *t == "again").count(), 5);
    }

    #[test]
    fn chance_decides_how_often_an_event_fires() {
        let mut coin = event("coin", grievance_above(0.1), vec![]);
        coin.repeatable = true;
        coin.chance = Some(0.5);
        let heads = fire(std::slice::from_ref(&coin), &mut little_world(), 1000).len();
        assert!((400..600).contains(&heads), "{heads} in 1000 at even odds");
        coin.chance = Some(1.0);
        assert_eq!(fire(&[coin], &mut little_world(), 50).len(), 50);
    }

    #[test]
    fn an_event_cannot_set_off_another_in_the_same_tick() {
        let spark = event(
            "spark",
            grievance_above(0.4),
            vec![EventEffect::ModifyGrievance { province_id: "virginia".into(), delta: 0.4 }],
        );
        let blaze = event("blaze", grievance_above(0.8), vec![]);
        let defs = [spark, blaze];
        assert_eq!(fire(&defs, &mut little_world(), 1), ["spark"]);
        assert_eq!(fire(&defs, &mut little_world(), 2), ["spark", "blaze"]);
    }

    /// Push Virginia past the brink and wait for the break.
    fn after_independence(mut world: World) -> World {
        let virginia = world.0.get_mut(&pid("virginia")).unwrap();
        virginia.state.grievance = 1.0;
        virginia.state.enlightenment = 1.0;
        virginia.state.loyalty = 0.0;
        let mut rng = seeded(1);
        for _ in 0..500 {
            check_independence_crises(&mut world.0, &mut world.1, &mut vec![], &mut vec![], &mut rng);
        }
        world
    }

    #[test]
    fn a_colony_past_the_brink_becomes_its_own_nation() {
        let mut world = little_world();
        world.1.get_mut(&fid("england")).unwrap().military_culture = MilitaryCulture::EastAsian;
        let (provinces, factions) = after_independence(world);

        let virginia = &provinces[&pid("virginia")];
        assert!(virginia.is_controlled_by(&fid("united_states")));
        assert_eq!(virginia.state.governance, GovernanceType::CoreTerritory);
        assert!(virginia.state.loyalty > 0.8 && virginia.state.grievance < 0.2);

        let nation = &factions[&fid("united_states")];
        assert_eq!(nation.capital, pid("virginia"));
        assert_eq!(nation.government_type, GovernmentType::Republic, "it is enlightened");
        assert_eq!(
            nation.military_culture,
            MilitaryCulture::EastAsian,
            "it fights as its former master drilled it"
        );
    }

    #[test]
    fn a_second_colony_joins_the_nation_that_already_exists() {
        let mut world = little_world();
        let mut existing = a_faction("united_states", "boston");
        existing.treasury = 777.0;
        world.1.insert(existing.id.clone(), existing);
        let (provinces, factions) = after_independence(world);
        assert!(provinces[&pid("virginia")].is_controlled_by(&fid("united_states")));
        let nation = &factions[&fid("united_states")];
        assert_eq!((nation.treasury, &nation.capital), (777.0, &pid("boston")), "not refounded");
    }

    #[test]
    fn contented_colonies_and_home_provinces_do_not_secede() {
        let (mut provinces, mut factions) = little_world();
        let mut rng = seeded(1);
        for _ in 0..500 {
            check_independence_crises(&mut provinces, &mut factions, &mut vec![], &mut vec![], &mut rng);
        }
        assert!(provinces[&pid("virginia")].is_controlled_by(&fid("england")));

        provinces.get_mut(&pid("virginia")).unwrap().state.governance = GovernanceType::CoreTerritory;
        let (provinces, _) = after_independence((provinces, factions));
        assert!(provinces[&pid("virginia")].is_controlled_by(&fid("england")));
    }

    #[test]
    fn the_kind_of_break_decides_the_government() {
        use TransformationType::*;
        for (kind, enlightenment, expected) in [
            (RepublicanRevolution, 0.0, GovernmentType::Republic),
            (CompanyBreakaway, 0.0, GovernmentType::MerchantRepublic),
            (ColonialIndependence, 0.41, GovernmentType::Republic),
            (ColonialIndependence, 0.40, GovernmentType::ConstitutionalMonarchy),
            (NationalLiberation, 0.9, GovernmentType::TribalConfederacy),
            (FrontierConsolidation, 0.9, GovernmentType::TribalConfederacy),
            (Conquest, 0.9, GovernmentType::AbsoluteMonarchy),
        ] {
            assert_eq!(government_for_independence(kind.clone(), enlightenment), expected, "{kind:?}");
        }
    }

    fn bankruptcy_after(treasury: f32, ticks: usize) -> (Faction, Vec<String>) {
        let mut factions = little_world().1;
        let england = fid("england");
        factions.get_mut(&england).unwrap().treasury = treasury;
        let mut log = Vec::new();
        for _ in 0..ticks {
            check_bankruptcy(&mut factions, &mut log);
        }
        (factions.remove(&england).unwrap(), log)
    }

    #[test]
    fn bankruptcy_is_declared_below_minus_500() {
        let (solvent, log) = bankruptcy_after(-500.0, 1);
        assert!(!solvent.is_bankrupt && log.is_empty());
        let (ruined, log) = bankruptcy_after(-501.0, 1);
        assert!(ruined.is_bankrupt);
        assert!(ruined.stability < 0.56 && ruined.prestige < 0.31, "the shock is immediate");
        assert!(log[0].contains("BANKRUPTCY"));
    }

    #[test]
    fn bankruptcy_hurts_more_the_longer_it_lasts() {
        let lost = |from, to| bankruptcy_after(-9000.0, from).0.stability - bankruptcy_after(-9000.0, to).0.stability;
        assert!(lost(30, 40) > 2.0 * lost(1, 11), "a second decade is worse than the first");
        let (after_two_years, log) = bankruptcy_after(-9000.0, 8);
        assert_eq!(after_two_years.bankruptcy_ticks, 8);
        assert!(log.last().unwrap().contains("Two years without pay"));
    }

    #[test]
    fn austerity_slowly_refills_a_bankrupt_treasury() {
        assert_eq!(bankruptcy_after(-1000.0, 10).0.treasury, -850.0);
    }
}
