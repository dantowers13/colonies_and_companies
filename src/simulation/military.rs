//! Physical military simulation: army movement, battles, sieges, occupation.
//!
//! Armies move one step per tick along the province graph (same subregion,
//! land-adjacent subregion, or shared sea zone — an abstracted amphibious hop).
//! When armies of warring factions meet in a province a battle is resolved and
//! the result feeds the war score. An unopposed army in enemy territory storms
//! or besieges the province and establishes a military occupation, which
//! drives war score in `war::tick_wars` and territory transfer at the peace.

use crate::model::faction::FactionId;
use crate::model::military::{Army, BattleStance, Regiment, UnitType};
use crate::model::province::{Province, ProvinceId, Terrain};
use crate::simulation::turn::TickResult;
use crate::GameState;
use rand::rngs::SmallRng;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

// ── Main tick ─────────────────────────────────────────────────────────────────

pub fn tick(state: &mut GameState, result: &mut TickResult, rng: &mut SmallRng) {
    let graph = ProvinceGraph::build(&state.provinces, &state.adjacency, &state.province_adjacency);
    regenerate_manpower(state);
    let moved = move_armies(state, &graph, result);
    resolve_battles(state, &graph, result, rng);
    resolve_occupations(state, &moved, result);
    // Clean up destroyed armies
    state.armies.retain(|a| a.regiments.iter().any(|r| r.strength > 0.05));
}

// ── Manpower ──────────────────────────────────────────────────────────────────

/// Slowly regenerate faction manpower toward a cap derived from the population
/// of controlled, non-occupied provinces.
fn regenerate_manpower(state: &mut GameState) {
    let mut caps: BTreeMap<FactionId, u32> = BTreeMap::new();
    for p in state.provinces.values() {
        if let Some(owner) = &p.state.controller {
            if p.state.occupier.is_some() {
                continue; // occupied provinces yield no recruits
            }
            *caps.entry(owner.clone()).or_insert(0) += (p.population_index() * 300.0) as u32;
        }
    }
    // Naval manpower: shipyards train and hold crews; ordinary working
    // ports contribute a little.
    let mut naval_caps: BTreeMap<FactionId, u32> = BTreeMap::new();
    for p in state.provinces.values() {
        if let Some(owner) = &p.state.controller {
            if p.state.occupier.is_some() {
                continue;
            }
            let cap = p.shipyard_count() as u32 * 800
                + if p.has_active_port() { 200 } else { 0 };
            if cap > 0 {
                *naval_caps.entry(owner.clone()).or_insert(0) += cap;
            }
        }
    }

    for (fid, faction) in state.factions.iter_mut() {
        let cap = caps.get(fid).copied().unwrap_or(0);
        if faction.manpower < cap {
            faction.manpower = (faction.manpower + (cap / 50).max(10)).min(cap);
        }
        let naval_cap = naval_caps.get(fid).copied().unwrap_or(0);
        if faction.naval_manpower < naval_cap {
            faction.naval_manpower =
                (faction.naval_manpower + (naval_cap / 50).max(5)).min(naval_cap);
        }
    }
}

// ── Movement ──────────────────────────────────────────────────────────────────

/// Precomputed province movement graph, rebuilt once per tick.
///
/// A march is one step to a province that shares a land border, or an
/// amphibious hop to one that shares a sea zone. Land borders come from the
/// map raster, so a step is a real step: Provence to Dauphiné, not Provence to
/// anywhere in France.
pub struct ProvinceGraph {
    edges: BTreeMap<ProvinceId, Vec<ProvinceId>>,
}

impl ProvinceGraph {
    pub fn build(
        provinces: &BTreeMap<ProvinceId, Province>,
        adjacency: &crate::data::adjacency::SubregionAdjacency,
        province_adjacency: &crate::data::province_adjacency::ProvinceAdjacency,
    ) -> Self {
        let mut edges: BTreeMap<ProvinceId, Vec<ProvinceId>> = BTreeMap::new();
        let all: Vec<&Province> = provinces.values().collect();
        // Without a generated map the only land information available is which
        // subregions touch, which makes every province in a subregion one step
        // from every other. Coarse, but it keeps the engine runnable on a
        // checkout where mapgen has not been run.
        let coarse = province_adjacency.is_empty();

        for from in &all {
            let list: Vec<ProvinceId> = all
                .iter()
                .filter(|p| {
                    if p.id == from.id {
                        return false;
                    }
                    let by_land = if coarse {
                        p.subregion == from.subregion
                            || adjacency.are_adjacent(&from.subregion, &p.subregion)
                    } else {
                        province_adjacency.are_adjacent(&from.id, &p.id)
                    };
                    by_land
                        || from
                            .sea_zone_access
                            .iter()
                            .any(|z| p.sea_zone_access.contains(z))
                })
                .map(|p| p.id.clone())
                .collect();
            edges.insert(from.id.clone(), list);
        }
        ProvinceGraph { edges }
    }

    fn neighbours(&self, id: &ProvinceId) -> &[ProvinceId] {
        self.edges.get(id).map(|v| v.as_slice()).unwrap_or(&[])
    }
}

/// BFS from `start` to the nearest province satisfying `target`.
/// Returns the first step of the path, or None if unreachable within `max_depth`.
fn first_step_towards(
    start: &ProvinceId,
    target: impl Fn(&Province) -> bool,
    provinces: &BTreeMap<ProvinceId, Province>,
    graph: &ProvinceGraph,
    max_depth: u32,
) -> Option<ProvinceId> {
    let start_prov = provinces.get(start)?;
    if target(start_prov) {
        return None; // already there
    }

    let mut visited: BTreeSet<&ProvinceId> = BTreeSet::new();
    visited.insert(start);
    // Queue holds (province, first_step_taken, depth)
    let mut queue: VecDeque<(&ProvinceId, ProvinceId, u32)> = VecDeque::new();

    for n in graph.neighbours(start) {
        if visited.insert(n) {
            queue.push_back((n, n.clone(), 1));
        }
    }

    while let Some((current, first, depth)) = queue.pop_front() {
        let prov = match provinces.get(current) {
            Some(p) => p,
            None => continue,
        };
        if target(prov) {
            return Some(first);
        }
        if depth >= max_depth {
            continue;
        }
        for n in graph.neighbours(current) {
            if visited.insert(n) {
                queue.push_back((n, first.clone(), depth + 1));
            }
        }
    }
    None
}

/// Enemies of `faction` across all active wars.
fn enemies_of(faction: &FactionId, state: &GameState) -> BTreeSet<FactionId> {
    state.diplomacy.enemies_of(faction)
}

/// How far an army will march to invade enemy territory. Kept short so wars
/// stay in their theatre — no Ottoman columns marching to Kamchatka.
const OFFENSIVE_REACH: u32 = 5;
/// Armies will go further to defend their own realm than to invade.
const DEFENSIVE_REACH: u32 = 10;

/// Move all armies one march. Returns the ids of armies that moved this tick —
/// they cannot storm a province the same season they arrive in it.
fn move_armies(state: &mut GameState, graph: &ProvinceGraph, result: &mut TickResult) -> BTreeSet<u32> {
    // Which factions have armies where (for interception targeting).
    let mut presence: BTreeMap<ProvinceId, BTreeSet<FactionId>> = BTreeMap::new();
    for army in &state.armies {
        presence
            .entry(army.location.clone())
            .or_default()
            .insert(army.owner.clone());
    }

    let moves: Vec<(usize, ProvinceId)> = state
        .armies
        .iter()
        .enumerate()
        .filter_map(|(i, army)| {
            let enemies = enemies_of(&army.owner, state);
            let here = state.provinces.get(&army.location)?;
            let owner = army.owner.clone();

            // Pinned: an enemy army in the same province must be fought,
            // not marched away from.
            if presence
                .get(&army.location)
                .is_some_and(|who| who.iter().any(|f| enemies.contains(f)))
            {
                return None;
            }

            // Player orders override the automatic campaign logic.
            match &army.order {
                Some(crate::model::military::ArmyOrder::Hold) => return None,
                Some(crate::model::military::ArmyOrder::MoveTo(dest)) => {
                    if &army.location == dest {
                        return None; // arrived — handled below by converting to Hold
                    }
                    let dest = dest.clone();
                    let step = first_step_towards(
                        &army.location,
                        |p| p.id == dest,
                        &state.provinces,
                        graph,
                        50,
                    )?;
                    return Some((i, step));
                }
                None => {}
            }

            if !enemies.is_empty() {
                let threatened = |p: &Province| {
                    p.is_controlled_by(&owner)
                        && (p.state.occupier.as_ref().is_some_and(|o| enemies.contains(o))
                            || presence
                                .get(&p.id)
                                .is_some_and(|who| who.iter().any(|f| enemies.contains(f))))
                };

                // Hold position where there is fighting to be done: enemy land
                // to subdue, or home ground under threat.
                let in_enemy_land = here
                    .state
                    .controller
                    .as_ref()
                    .is_some_and(|c| enemies.contains(c));
                let already_occupying = here.state.occupier.as_ref() == Some(&owner);
                if (in_enemy_land && !already_occupying) || threatened(here) {
                    return None;
                }

                // Priority 1: defend the realm — march on invaders at home.
                // Interior lines: a second step if the first didn't arrive,
                // so defenders can actually run invaders down.
                if let Some(step) = first_step_towards(
                    &army.location,
                    threatened,
                    &state.provinces,
                    graph,
                    DEFENSIVE_REACH,
                ) {
                    let arrived = state.provinces.get(&step).is_some_and(&threatened);
                    if !arrived {
                        if let Some(step2) = first_step_towards(
                            &step,
                            threatened,
                            &state.provinces,
                            graph,
                            DEFENSIVE_REACH,
                        ) {
                            return Some((i, step2));
                        }
                    }
                    return Some((i, step));
                }

                // Priority 2: carry the war to the enemy, but only in theatre.
                let step = first_step_towards(
                    &army.location,
                    |p| {
                        p.state.controller.as_ref().is_some_and(|c| enemies.contains(c))
                            && p.state.occupier.as_ref() != Some(&owner)
                    },
                    &state.provinces,
                    graph,
                    OFFENSIVE_REACH,
                )?;
                Some((i, step))
            } else {
                // At peace: head home if stranded abroad.
                if here.is_controlled_by(&owner) {
                    return None;
                }
                let step = first_step_towards(
                    &army.location,
                    |p| p.is_controlled_by(&owner),
                    &state.provinces,
                    graph,
                    DEFENSIVE_REACH,
                )?;
                Some((i, step))
            }
        })
        .collect();

    let mut moved = BTreeSet::new();
    for (i, dest) in moves {
        // Amphibious hops require sea control: a hop that only exists via a
        // shared sea zone is barred if any such zone is blockaded by an
        // enemy fleet. No navy, no invasion across hostile waters.
        let allowed = {
            let army = &state.armies[i];
            let here = state.provinces.get(&army.location);
            let there = state.provinces.get(&dest);
            match (here, there) {
                (Some(a), Some(b)) => {
                    let by_land = if state.province_adjacency.is_empty() {
                        a.subregion == b.subregion
                            || state.adjacency.are_adjacent(&a.subregion, &b.subregion)
                    } else {
                        state.province_adjacency.are_adjacent(&a.id, &b.id)
                    };
                    if by_land {
                        true
                    } else {
                        // Any shared sea lane not blockaded by an enemy will do.
                        let enemies = state.diplomacy.enemies_of(&army.owner);
                        a.sea_zone_access.iter().any(|z| {
                            b.sea_zone_access.contains(z)
                                && state
                                    .sea_zones
                                    .get(z)
                                    .and_then(|sz| sz.blockaded_by.as_ref())
                                    .is_none_or(|blocker| !enemies.contains(blocker))
                        })
                    }
                }
                _ => true,
            }
        };
        if !allowed {
            continue; // the convoy waits for the sea lane to clear
        }
        if let Some(army) = state.armies.get_mut(i) {
            army.location = dest;
            army.is_besieging = false;
            moved.insert(army.id);
            // Ordered marches convert to Hold on arrival.
            if army.order == Some(crate::model::military::ArmyOrder::MoveTo(army.location.clone())) {
                army.order = Some(crate::model::military::ArmyOrder::Hold);
            }
        }
    }
    let _ = result;
    moved
}

// ── Battles ───────────────────────────────────────────────────────────────────

fn terrain_defence_modifier(terrain: Terrain, fort_level: u8, defender_controls: bool) -> f32 {
    let base = match terrain {
        Terrain::Mountains => 1.3,
        Terrain::Hills | Terrain::Forest | Terrain::Jungle | Terrain::Swamp => 1.15,
        _ => 1.0,
    };
    let fort = if defender_controls { fort_level as f32 * 0.1 } else { 0.0 };
    base + fort
}

fn resolve_battles(
    state: &mut GameState,
    graph: &ProvinceGraph,
    result: &mut TickResult,
    rng: &mut SmallRng,
) {
    // Group army indices by province.
    let mut by_province: BTreeMap<ProvinceId, Vec<usize>> = BTreeMap::new();
    for (i, army) in state.armies.iter().enumerate() {
        by_province.entry(army.location.clone()).or_default().push(i);
    }

    for (pid, indices) in by_province {
        if indices.len() < 2 {
            continue;
        }
        // Find the first pair of armies whose owners are at war (one battle
        // per province per tick keeps things simple and bounded).
        let pair = {
            let mut found = None;
            'outer: for (a_pos, &a) in indices.iter().enumerate() {
                for &b in &indices[a_pos + 1..] {
                    let (oa, ob) = (&state.armies[a].owner, &state.armies[b].owner);
                    if oa != ob && state.diplomacy.are_at_war(oa, ob) {
                        found = Some((a, b));
                        break 'outer;
                    }
                }
            }
            found
        };
        let Some((a, b)) = pair else { continue };

        // The controller's army defends. `a` is the lower index and so the
        // earlier-raised army, which is taken to be the one caught in place —
        // that covers both the case where `a` is the controller's and the case
        // where the province belongs to neither of them.
        let controller = state.provinces.get(&pid).and_then(|p| p.state.controller.clone());
        let (att_i, def_i) = if controller.as_ref() == Some(&state.armies[b].owner) {
            (a, b)
        } else {
            (b, a)
        };

        let (terrain, fort) = state
            .provinces
            .get(&pid)
            .map(|p| (p.terrain, p.state.fortification_level))
            .unwrap_or((Terrain::Plains, 0));
        let defender_controls = controller.as_ref() == Some(&state.armies[def_i].owner);
        let terrain_mod = terrain_defence_modifier(terrain, fort, defender_controls);

        let attacker_stance = if state.armies[att_i].total_power() > state.armies[def_i].total_power() {
            BattleStance::AggressiveAssault
        } else {
            BattleStance::Cautious
        };

        let location_name = state
            .provinces
            .get(&pid)
            .map(|p| p.name.as_str())
            .unwrap_or(pid.0.as_str());
        let battle = super::combat::resolve_battle(
            &state.armies[att_i],
            &state.armies[def_i],
            attacker_stance,
            BattleStance::Defensive,
            terrain_mod,
            location_name,
            rng,
        );

        result.log(format!("  [BATTLE] {}", battle.narrative));

        // Apply casualties and morale shifts.
        for (idx, casualties, won) in [
            (att_i, battle.attacker_casualties, battle.attacker_won),
            (def_i, battle.defender_casualties, !battle.attacker_won),
        ] {
            let army = &mut state.armies[idx];
            for r in army.regiments.iter_mut() {
                r.strength = (r.strength - casualties).max(0.0);
                r.morale = (r.morale + if won { 0.1 } else { -0.2 }).clamp(0.05, 1.0);
            }
            army.regiments.retain(|r| r.strength > 0.05);
        }

        // War score: decisiveness scales with loser casualties (0.2–0.5 → 6–15).
        let loser_casualties = if battle.attacker_won {
            battle.defender_casualties
        } else {
            battle.attacker_casualties
        };
        let magnitude = (loser_casualties * 30.0) as i32;
        let (winner, loser) = if battle.attacker_won {
            (state.armies[att_i].owner.clone(), state.armies[def_i].owner.clone())
        } else {
            (state.armies[def_i].owner.clone(), state.armies[att_i].owner.clone())
        };
        adjust_war_score(&winner, &loser, magnitude, &mut state.diplomacy);

        // Loser retreats toward friendly territory.
        let loser_i = if battle.attacker_won { def_i } else { att_i };
        let loser_owner = state.armies[loser_i].owner.clone();
        if let Some(step) = first_step_towards(
            &pid,
            |p| p.is_controlled_by(&loser_owner),
            &state.provinces,
            graph,
            6,
        ) {
            if let Some(army) = state.armies.get_mut(loser_i) {
                army.location = step;
                army.is_besieging = false;
            }
        }
    }
}

/// Shift the war score of the war between `winner` and `loser` by `magnitude`
/// in the winner's favour (positive = attacker side winning).
pub fn adjust_war_score(
    winner: &FactionId,
    loser: &FactionId,
    magnitude: i32,
    diplomacy: &mut crate::model::diplomacy::DiplomacyState,
) {
    for war in diplomacy.wars.values_mut() {
        let winner_attacks = war.attackers.contains(winner) && war.defenders.contains(loser);
        let winner_defends = war.defenders.contains(winner) && war.attackers.contains(loser);
        if winner_attacks {
            war.war_score = (war.war_score + magnitude).clamp(-100, 100);
        } else if winner_defends {
            war.war_score = (war.war_score - magnitude).clamp(-100, 100);
        }
    }
}

// ── Sieges & occupation ───────────────────────────────────────────────────────

fn resolve_occupations(state: &mut GameState, moved: &BTreeSet<u32>, result: &mut TickResult) {
    // Which factions have an army in each province (post-battle survivors)?
    // Armies that marched this tick are still deploying — they can hold ground
    // and fight, but cannot storm or besiege until next season.
    let mut army_power: BTreeMap<(ProvinceId, FactionId), f32> = BTreeMap::new();
    for army in &state.armies {
        if moved.contains(&army.id) {
            continue;
        }
        *army_power
            .entry((army.location.clone(), army.owner.clone()))
            .or_insert(0.0) += army.total_power();
    }

    // Every faction with any army (deployed or deploying) in each province —
    // presence blocks enemy action even before the army has settled in.
    let mut presence: BTreeMap<ProvinceId, BTreeSet<FactionId>> = BTreeMap::new();
    for army in &state.armies {
        presence
            .entry(army.location.clone())
            .or_default()
            .insert(army.owner.clone());
    }

    // Liberation: a controller's army standing unopposed in its own occupied
    // province lifts the occupation.
    let mut liberations: Vec<ProvinceId> = Vec::new();
    for (pid, fid) in army_power.keys() {
        let Some(province) = state.provinces.get(pid) else { continue };
        if province.state.controller.as_ref() != Some(fid) {
            continue;
        }
        let Some(occupier) = province.state.occupier.clone() else { continue };
        let occupier_present = presence
            .get(pid)
            .is_some_and(|who| who.contains(&occupier));
        if !occupier_present {
            liberations.push(pid.clone());
        }
    }
    for pid in liberations {
        if let Some(province) = state.provinces.get_mut(&pid) {
            province.state.occupier = None;
            result.log(format!("  [LIBERATION] {} is retaken by its garrison's relief.", province.name));
        }
    }

    let mut occupations: Vec<(ProvinceId, FactionId, bool)> = Vec::new(); // (province, occupier, stormed)

    for ((pid, fid), power) in &army_power {
        let Some(province) = state.provinces.get(pid) else { continue };
        let Some(controller) = province.state.controller.clone() else { continue };
        if controller == *fid || !state.diplomacy.are_at_war(fid, &controller) {
            continue;
        }
        if province.state.occupier.as_ref() == Some(fid) {
            continue; // already held
        }
        // Any hostile army in the province — even one still deploying —
        // prevents occupation.
        let contested = presence.get(pid).is_some_and(|who| {
            who.iter().any(|other| other != fid && state.diplomacy.are_at_war(fid, other))
        });
        if contested {
            continue;
        }

        let defence = province.state.garrison as f32 * 0.3
            + province.state.fortification_level as f32 * 4.0;
        occupations.push((pid.clone(), fid.clone(), *power >= defence));
    }

    for (pid, fid, stormed) in occupations {
        let occupier_name = state
            .factions
            .get(&fid)
            .map(|f| f.name.clone())
            .unwrap_or_else(|| fid.0.clone());
        let Some(province) = state.provinces.get_mut(&pid) else { continue };

        if stormed {
            province.state.occupier = Some(fid.clone());
            province.state.garrison = 0;
            province.state.loyalty = (province.state.loyalty - 0.1).max(0.0);
            result.log(format!(
                "  [OCCUPATION] {} occupies {}.",
                occupier_name, province.name
            ));
            for army in state.armies.iter_mut() {
                if army.location == pid && army.owner == fid {
                    army.is_besieging = false;
                }
            }
        } else {
            // Siege: garrison is worn down each tick until the place falls.
            province.state.garrison -= (province.state.garrison / 8).max(1).min(province.state.garrison);
            for army in state.armies.iter_mut() {
                if army.location == pid && army.owner == fid && !army.is_besieging {
                    army.is_besieging = true;
                    result.log(format!(
                        "  [SIEGE] {} lays siege to {}.",
                        occupier_name, province.name
                    ));
                }
            }
        }
    }
}

/// Clear all occupations between two now-at-peace factions.
/// Transferred provinces should be reassigned before calling this.
pub fn clear_occupations_between(
    a: &FactionId,
    b: &FactionId,
    provinces: &mut BTreeMap<ProvinceId, Province>,
) {
    for p in provinces.values_mut() {
        let occ = p.state.occupier.as_ref();
        let ctrl = p.state.controller.as_ref();
        if (occ == Some(a) && ctrl == Some(b)) || (occ == Some(b) && ctrl == Some(a)) {
            p.state.occupier = None;
        }
    }
}

// ── Recruitment & demobilisation ──────────────────────────────────────────────

use crate::model::military::{MilitaryCulture, UnitTemplate};

/// Rough average cost per regiment — used only for AI affordability gates.
pub const GOLD_PER_REGIMENT: f32 = 25.0;

/// Templates a faction can raise in a given year.
pub fn available_templates<'a>(
    templates: &'a [UnitTemplate],
    culture: MilitaryCulture,
    year: u16,
    faction_id: &str,
) -> Vec<&'a UnitTemplate> {
    templates
        .iter()
        .filter(|t| t.available(culture, year, faction_id))
        .collect()
}

/// The cheapest template of the first role that has any — the mass of the
/// army comes from the affordable standard unit, not the guards.
fn mass_of<'a>(roster: &[&'a UnitTemplate], roles: &[UnitType]) -> Option<&'a UnitTemplate> {
    roles.iter().find_map(|role| {
        roster
            .iter()
            .filter(|t| t.role == *role)
            .min_by(|a, b| {
                a.gold_cost.partial_cmp(&b.gold_cost).unwrap_or(std::cmp::Ordering::Equal)
            })
            .copied()
    })
}

/// The most powerful template among the given roles — the elite minority.
fn elite_of<'a>(roster: &[&'a UnitTemplate], roles: &[UnitType]) -> Option<&'a UnitTemplate> {
    roles
        .iter()
        .flat_map(|role| roster.iter().filter(move |t| t.role == *role))
        .max_by(|a, b| a.power.partial_cmp(&b.power).unwrap_or(std::cmp::Ordering::Equal))
        .copied()
}

/// A culturally authentic field-army composition: a mass of standard foot,
/// an elite fifth, a fifth of horse, and a fifth of guns — filled from
/// whatever the culture actually has. A steppe khanate ends up mostly
/// cavalry because it has no line infantry to slot; no special-casing.
fn plan_composition<'a>(roster: &[&'a UnitTemplate], n: usize) -> Vec<&'a UnitTemplate> {
    use UnitType::*;
    const FOOT: &[UnitType] = &[LineInfantry, IrregularInfantry, MeleeInfantry, LightInfantry, Militia];
    let mass = mass_of(roster, FOOT);
    let elite = elite_of(roster, FOOT).or(mass);
    let horse = mass_of(roster, &[HeavyCavalry, HorseArcher, LightCavalry]);
    let guns = mass_of(roster, &[HorseArtillery, FieldArtillery, SiegeArtillery]);

    (0..n)
        .filter_map(|i| match i % 5 {
            2 => elite.or(mass).or(horse),
            3 => horse.or(mass),
            4 => guns.or(horse).or(mass),
            _ => mass.or(horse),
        })
        .collect()
}

/// Raise a new army for `fid` at `location`, sized to treasury and manpower,
/// composed from the faction's cultural roster for the current year.
/// Returns the number of regiments raised (0 if nothing could be afforded).
pub fn raise_army(
    fid: &FactionId,
    location: ProvinceId,
    state: &mut GameState,
    result: &mut TickResult,
) -> usize {
    let Some(faction) = state.factions.get(fid) else { return 0 };
    let roster = available_templates(
        &state.unit_templates,
        faction.military_culture,
        state.date.year,
        &fid.0,
    );
    if roster.is_empty() {
        return 0;
    }

    // Plan the largest affordable army up to 10 regiments: half the treasury
    // is the war chest, the manpower pool is a hard limit.
    let budget = faction.treasury / 2.0;
    let manpower = faction.manpower;
    let mut chosen: Vec<&UnitTemplate> = Vec::new();
    let (mut gold, mut men) = (0.0_f32, 0_u32);
    for t in plan_composition(&roster, 10) {
        if gold + t.gold_cost > budget || men + t.men > manpower {
            break;
        }
        gold += t.gold_cost;
        men += t.men;
        chosen.push(t);
    }
    if chosen.len() < 2 {
        return 0; // not worth fielding a single regiment
    }

    let regiments: Vec<Regiment> = chosen
        .iter()
        .map(|t| Regiment {
            name: t.name.clone(),
            unit_type: t.role,
            power: t.power,
            men: t.men,
            strength: 1.0,
            morale: 0.7,
            home_province: location.clone(),
        })
        .collect();

    // Composition summary for the log: "6× Line Infantry, 2× Cuirassiers…"
    let mut counts: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
    for t in &chosen {
        *counts.entry(t.name.as_str()).or_insert(0) += 1;
    }
    let summary = counts
        .iter()
        .map(|(name, c)| format!("{c}× {name}"))
        .collect::<Vec<_>>()
        .join(", ");

    let Some(faction) = state.factions.get_mut(fid) else { return 0 };
    faction.treasury -= gold;
    faction.manpower -= men;
    let adjective = faction.adjective.clone();

    let location_name = state
        .provinces
        .get(&location)
        .map(|p| p.name.clone())
        .unwrap_or_else(|| location.0.clone());
    let name = format!("{} Army of {}", adjective, location_name);
    let next_id = state.armies.iter().map(|a| a.id).max().map_or(0, |m| m + 1);
    let n = regiments.len();

    state.armies.push(Army {
        id: next_id,
        owner: fid.clone(),
        name: name.clone(),
        location,
        regiments,
        supply_level: 1.0,
        attrition: 0.0,
        is_besieging: false,
        order: None,
    });

    result.log(format!("  [MUSTER] {} raised ({}).", name, summary));
    n
}

/// Disband the weakest army of `fid`, returning half its manpower to the pool.
pub fn demobilise_weakest(fid: &FactionId, state: &mut GameState, result: &mut TickResult) {
    let weakest = state
        .armies
        .iter()
        .enumerate()
        .filter(|(_, a)| &a.owner == fid)
        .min_by(|(_, a), (_, b)| {
            a.total_power()
                .partial_cmp(&b.total_power())
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|(i, _)| i);

    if let Some(i) = weakest {
        let army = state.armies.remove(i);
        let returned: u32 = army
            .regiments
            .iter()
            .map(|r| (r.men as f32 * r.strength * 0.5) as u32)
            .sum();
        if let Some(faction) = state.factions.get_mut(fid) {
            faction.manpower += returned;
        }
        result.log(format!("  [DISBAND] {} demobilised.", army.name));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;
    use crate::data::adjacency::SubregionAdjacency;
    use crate::model::diplomacy::{CasusBelli, DiplomacyState, War, WarId};
    use crate::model::province::{Climate, GovernanceType, ProvinceState, Tier};
    use crate::model::religion::Faith;

    fn make_province(id: &str, subregion: &str, controller: Option<&str>) -> Province {
        Province {
            id: ProvinceId(id.into()),
            name: id.into(),
            subregion: subregion.into(),
            terrain: Terrain::Plains,
            climate: Climate::Temperate,
            towns: vec![],
            has_coastline: false,
            has_port: false,
            sea_zone_access: vec![],
            emerging_nations: vec![],
            state: ProvinceState {
                controller: controller.map(|c| FactionId(c.into())),
                occupier: None,
                governance: GovernanceType::CoreTerritory,
                population: 1000,
                development: Tier::new(3),
                loyalty: 0.8,
                grievance: 0.1,
                enlightenment: 0.0,
                garrison: 0,
                fortification_level: 0,
                dominant_faith: Faith::Catholic,
                religious_tension: 0.0,
            },
        }
    }

    /// Three provinces in a chain of subregions: a — b — c.
    fn chain_world() -> (BTreeMap<ProvinceId, Province>, SubregionAdjacency) {
        let mut provinces = BTreeMap::new();
        for (id, subregion, owner) in [
            ("a", "west", Some("red")),
            ("b", "middle", None),
            ("c", "east", Some("blue")),
        ] {
            provinces.insert(ProvinceId(id.into()), make_province(id, subregion, owner));
        }
        let adjacency = SubregionAdjacency::from_pairs([
            ("west".into(), "middle".into()),
            ("middle".into(), "east".into()),
        ]);
        (provinces, adjacency)
    }

    #[test]
    fn pathfinding_takes_first_step_along_chain() {
        let (provinces, adjacency) = chain_world();
        let graph = ProvinceGraph::build(&provinces, &adjacency, &Default::default());
        let blue = FactionId("blue".into());
        let step = first_step_towards(
            &ProvinceId("a".into()),
            |p| p.is_controlled_by(&blue),
            &provinces,
            &graph,
            10,
        );
        assert_eq!(step, Some(ProvinceId("b".into())));
    }

    #[test]
    fn pathfinding_respects_depth_limit() {
        let (provinces, adjacency) = chain_world();
        let graph = ProvinceGraph::build(&provinces, &adjacency, &Default::default());
        let blue = FactionId("blue".into());
        let step = first_step_towards(
            &ProvinceId("a".into()),
            |p| p.is_controlled_by(&blue),
            &provinces,
            &graph,
            1, // c is 2 steps away
        );
        assert_eq!(step, None, "target beyond max_depth must be unreachable");
    }

    #[test]
    fn sea_zone_access_bridges_provinces() {
        let mut provinces = BTreeMap::new();
        let mut island = make_province("island", "isolated", Some("blue"));
        island.sea_zone_access = vec![crate::model::sea_zone::SeaZoneId("channel".into())];
        let mut mainland = make_province("mainland", "elsewhere", Some("red"));
        mainland.sea_zone_access = vec![crate::model::sea_zone::SeaZoneId("channel".into())];
        provinces.insert(island.id.clone(), island);
        provinces.insert(mainland.id.clone(), mainland);

        let graph = ProvinceGraph::build(&provinces, &SubregionAdjacency::default(), &Default::default());
        let blue = FactionId("blue".into());
        let step = first_step_towards(
            &ProvinceId("mainland".into()),
            |p| p.is_controlled_by(&blue),
            &provinces,
            &graph,
            3,
        );
        assert_eq!(step, Some(ProvinceId("island".into())));
    }

    fn one_war(attacker: &str, defender: &str) -> DiplomacyState {
        let mut diplomacy = DiplomacyState::default();
        let id = diplomacy.next_war_id();
        diplomacy.wars.insert(
            id.clone(),
            War {
                id,
                name: "Test War".into(),
                attackers: vec![FactionId(attacker.into())],
                defenders: vec![FactionId(defender.into())],
                started_turn: 0,
                casus_belli: CasusBelli::BalanceOfPower,
                war_score: 0,
            },
        );
        diplomacy
    }

    #[test]
    fn war_score_moves_towards_winner() {
        let red = FactionId("red".into());
        let blue = FactionId("blue".into());

        // Attacker (red) wins → score rises
        let mut diplomacy = one_war("red", "blue");
        adjust_war_score(&red, &blue, 10, &mut diplomacy);
        assert_eq!(diplomacy.wars[&WarId(0)].war_score, 10);

        // Defender (blue) wins → score falls
        adjust_war_score(&blue, &red, 25, &mut diplomacy);
        assert_eq!(diplomacy.wars[&WarId(0)].war_score, -15);
    }

    #[test]
    fn war_score_ignores_unrelated_factions() {
        let mut diplomacy = one_war("red", "blue");
        adjust_war_score(
            &FactionId("green".into()),
            &FactionId("blue".into()),
            10,
            &mut diplomacy,
        );
        assert_eq!(diplomacy.wars[&WarId(0)].war_score, 0);
    }

    #[test]
    fn peace_clears_occupations_both_ways() {
        let (mut provinces, _) = chain_world();
        let red = FactionId("red".into());
        let blue = FactionId("blue".into());
        // Blue occupies red's province and vice versa
        provinces.get_mut(&ProvinceId("a".into())).unwrap().state.occupier = Some(blue.clone());
        provinces.get_mut(&ProvinceId("c".into())).unwrap().state.occupier = Some(red.clone());

        clear_occupations_between(&red, &blue, &mut provinces);

        assert!(provinces[&ProvinceId("a".into())].state.occupier.is_none());
        assert!(provinces[&ProvinceId("c".into())].state.occupier.is_none());
    }

    #[test]
    fn third_party_occupation_survives_others_peace() {
        let (mut provinces, _) = chain_world();
        let green = FactionId("green".into());
        provinces.get_mut(&ProvinceId("a".into())).unwrap().state.occupier = Some(green.clone());

        clear_occupations_between(
            &FactionId("red".into()),
            &FactionId("blue".into()),
            &mut provinces,
        );

        assert_eq!(
            provinces[&ProvinceId("a".into())].state.occupier,
            Some(green),
            "green's occupation is not party to the red–blue peace"
        );
    }

    fn load_roster() -> Vec<UnitTemplate> {
        crate::data::loader::load_units(std::path::Path::new("data")).expect("units.toml loads")
    }

    #[test]
    fn qing_cannot_raise_line_infantry_but_france_can() {
        let templates = load_roster();
        let qing_1750 = available_templates(&templates, MilitaryCulture::EastAsian, 1750, "qing");
        let france_1750 = available_templates(&templates, MilitaryCulture::WesternEuropean, 1750, "france");

        assert!(
            !qing_1750.iter().any(|t| t.role == UnitType::LineInfantry),
            "the Qing never adopted European line doctrine"
        );
        assert!(
            qing_1750.iter().any(|t| t.name == "Eight Banners Cavalry"),
            "the Banners are the Qing elite"
        );
        assert!(
            france_1750.iter().any(|t| t.role == UnitType::LineInfantry),
            "France drills line infantry"
        );
    }

    #[test]
    fn westernisation_arrives_on_historical_schedule() {
        let templates = load_roster();

        // Petrine Russia: western line from ~1705, streltsy gone by then
        let russia_1690 = available_templates(&templates, MilitaryCulture::EasternEuropean, 1690, "russia");
        let russia_1720 = available_templates(&templates, MilitaryCulture::EasternEuropean, 1720, "russia");
        assert!(russia_1690.iter().any(|t| t.name == "Streltsy"));
        assert!(!russia_1690.iter().any(|t| t.name == "Western-Drilled Line Infantry"));
        assert!(russia_1720.iter().any(|t| t.name == "Western-Drilled Line Infantry"));
        assert!(!russia_1720.iter().any(|t| t.name == "Streltsy"));

        // Ottoman Nizam-i Cedid: 1792, not before
        let ottoman_1780 = available_templates(&templates, MilitaryCulture::IslamicGunpowder, 1780, "ottoman");
        let ottoman_1795 = available_templates(&templates, MilitaryCulture::IslamicGunpowder, 1795, "ottoman");
        assert!(!ottoman_1780.iter().any(|t| t.role == UnitType::LineInfantry));
        assert!(ottoman_1795.iter().any(|t| t.name == "Nizam-i Cedid Infantry"));

        // European-drilled sepoys from 1745
        let india_1700 = available_templates(&templates, MilitaryCulture::SouthAsian, 1700, "maratha");
        let india_1760 = available_templates(&templates, MilitaryCulture::SouthAsian, 1760, "maratha");
        assert!(!india_1700.iter().any(|t| t.name == "European-Drilled Sepoys"));
        assert!(india_1760.iter().any(|t| t.name == "European-Drilled Sepoys"));
    }

    #[test]
    fn steppe_armies_come_out_mounted() {
        let templates = load_roster();
        let roster = available_templates(&templates, MilitaryCulture::SteppeNomad, 1700, "kalmyk");
        let comp = plan_composition(&roster, 10);
        let mounted = comp
            .iter()
            .filter(|t| {
                matches!(
                    t.role,
                    UnitType::HeavyCavalry | UnitType::LightCavalry | UnitType::HorseArcher
                )
            })
            .count();
        // With no line infantry, foot slots fall to irregulars but the horse
        // and gun slots stay mounted/mixed — the army must not be a European
        // clone.
        assert!(mounted >= 2, "steppe composition should field cavalry ({comp:?})");
        assert!(
            !comp.iter().any(|t| t.role == UnitType::LineInfantry),
            "no line infantry on the steppe"
        );
    }

    #[test]
    fn western_composition_is_line_horse_and_guns() {
        let templates = load_roster();
        let roster = available_templates(&templates, MilitaryCulture::WesternEuropean, 1760, "france");
        let comp = plan_composition(&roster, 10);
        assert_eq!(comp.iter().filter(|t| t.role == UnitType::LineInfantry).count(), 6);
        assert_eq!(comp.iter().filter(|t| t.role == UnitType::HeavyCavalry).count(), 2);
        assert_eq!(comp.iter().filter(|t| t.role == UnitType::HorseArtillery).count(), 2);
    }

    #[test]
    fn terrain_modifier_rewards_mountains_and_forts() {
        let plains = terrain_defence_modifier(Terrain::Plains, 0, true);
        let mountains = terrain_defence_modifier(Terrain::Mountains, 0, true);
        let fortified = terrain_defence_modifier(Terrain::Plains, 3, true);
        let fort_not_theirs = terrain_defence_modifier(Terrain::Plains, 3, false);
        assert!(mountains > plains);
        assert!(fortified > plains);
        assert_eq!(fort_not_theirs, plains, "fort only helps its controller");
    }

    use crate::model::military::ArmyOrder;
    use crate::model::sea_zone::SeaZoneId;

    fn march(state: &mut GameState) -> BTreeSet<u32> {
        let graph = ProvinceGraph::build(&state.provinces, &state.adjacency, &state.province_adjacency);
        move_armies(state, &graph, &mut TickResult::default())
    }

    fn battle(state: &mut GameState, seed: u64) -> TickResult {
        let graph = ProvinceGraph::build(&state.provinces, &state.adjacency, &state.province_adjacency);
        let mut result = TickResult::default();
        resolve_battles(state, &graph, &mut result, &mut seeded(seed));
        result
    }

    fn occupy(state: &mut GameState) -> TickResult {
        let mut result = TickResult::default();
        resolve_occupations(state, &BTreeSet::new(), &mut result);
        result
    }

    /// France and Spain at war, with the given armies in the field.
    fn at_war(armies: Vec<Army>) -> GameState {
        let mut state = world_1680();
        start_war(&mut state.diplomacy, "france", "spain");
        state.armies = armies;
        state
    }

    fn occupier(state: &GameState, province: &str) -> Option<String> {
        state.provinces[&pid(province)].state.occupier.as_ref().map(|f| f.0.clone())
    }

    #[test]
    fn manpower_refills_to_a_cap_that_occupation_lowers() {
        let refilled = |occupied: bool| {
            let mut state = world_1680();
            state.factions.get_mut(&fid("france")).unwrap().manpower = 0;
            if occupied {
                for p in state.provinces.values_mut().filter(|p| p.is_controlled_by(&fid("france"))).take(10) {
                    p.state.occupier = Some(fid("spain"));
                }
            }
            for _ in 0..200 {
                regenerate_manpower(&mut state);
            }
            let full = state.factions[&fid("france")].manpower;
            regenerate_manpower(&mut state);
            assert_eq!(state.factions[&fid("france")].manpower, full, "it settles");
            full
        };
        assert!(refilled(true) > 0);
        assert!(refilled(true) < refilled(false));
    }

    #[test]
    fn only_seafarers_raise_crews() {
        let mut state = world_1680();
        for f in state.factions.values_mut() {
            f.naval_manpower = 0;
        }
        regenerate_manpower(&mut state);
        assert!(state.factions[&fid("england")].naval_manpower > 0);
        assert_eq!(state.factions[&fid("tibet")].naval_manpower, 0);
    }

    #[test]
    fn raising_an_army_spends_at_most_half_the_treasury() {
        let mut state = world_1680();
        let france = state.factions.get_mut(&fid("france")).unwrap();
        (france.treasury, france.manpower) = (500.0, 100_000);
        let raised = raise_army(&fid("france"), pid("ile_de_france"), &mut state, &mut TickResult::default());
        let france = &state.factions[&fid("france")];
        let men: u32 = state.armies[0].regiments.iter().map(|r| r.men).sum();
        assert!((2..=10).contains(&raised));
        assert!(france.treasury >= 250.0 && france.treasury < 500.0);
        assert_eq!(france.manpower, 100_000 - men);
    }

    #[test]
    fn no_money_or_no_men_means_no_army() {
        for (gold, men) in [(10.0, 100_000), (10_000.0, 100)] {
            let mut state = world_1680();
            let france = state.factions.get_mut(&fid("france")).unwrap();
            (france.treasury, france.manpower) = (gold, men);
            assert_eq!(raise_army(&fid("france"), pid("ile_de_france"), &mut state, &mut TickResult::default()), 0);
            assert!(state.armies.is_empty());
            assert_eq!(state.factions[&fid("france")].treasury, gold, "nothing was spent");
        }
    }

    #[test]
    fn army_ids_are_never_reused_while_in_service() {
        let mut state = world_1680();
        state.armies = vec![an_army(7, "spain", "aragon", 2, 1.0)];
        let france = state.factions.get_mut(&fid("france")).unwrap();
        (france.treasury, france.manpower) = (10_000.0, 100_000);
        raise_army(&fid("france"), pid("ile_de_france"), &mut state, &mut TickResult::default());
        raise_army(&fid("france"), pid("ile_de_france"), &mut state, &mut TickResult::default());
        let ids: BTreeSet<u32> = state.armies.iter().map(|a| a.id).collect();
        assert_eq!(ids.len(), 3);
    }

    #[test]
    fn demobilising_sends_half_the_weakest_army_home() {
        let mut state = world_1680();
        state.armies = vec![
            an_army(1, "france", "ile_de_france", 8, 1.0),
            an_army(2, "france", "ile_de_france", 2, 1.0),
            an_army(3, "spain", "aragon", 1, 1.0),
        ];
        let before = state.factions[&fid("france")].manpower;
        demobilise_weakest(&fid("france"), &mut state, &mut TickResult::default());
        assert_eq!(state.armies.iter().map(|a| a.id).collect::<Vec<_>>(), [1, 3]);
        assert_eq!(state.factions[&fid("france")].manpower, before + 1000);
    }

    #[test]
    fn an_army_told_to_hold_holds() {
        let mut army = an_army(1, "france", "roussillon", 4, 1.0);
        army.order = Some(ArmyOrder::Hold);
        let mut state = at_war(vec![army]);
        assert!(march(&mut state).is_empty());
    }

    #[test]
    fn an_ordered_march_ends_in_holding_the_place() {
        let mut army = an_army(1, "france", "ile_de_france", 4, 1.0);
        army.order = Some(ArmyOrder::MoveTo(pid("provence")));
        let mut state = world_1680();
        state.armies = vec![army];
        let mut steps = 0;
        while !march(&mut state).is_empty() {
            steps += 1;
            assert!(steps < 20, "it never arrived");
        }
        assert!(steps > 1, "Paris is not next to Marseille");
        assert_eq!(state.armies[0].location, pid("provence"));
        assert_eq!(state.armies[0].order, Some(ArmyOrder::Hold));
    }

    #[test]
    fn an_enemy_in_the_province_pins_an_army() {
        let mut army = an_army(1, "france", "catalonia", 4, 1.0);
        army.order = Some(ArmyOrder::MoveTo(pid("ile_de_france")));
        let mut state = at_war(vec![army, an_army(2, "spain", "catalonia", 4, 1.0)]);
        assert!(march(&mut state).is_empty(), "both must fight");
    }

    #[test]
    fn at_peace_stranded_armies_walk_home() {
        let mut state = world_1680();
        state.armies = vec![an_army(1, "france", "aragon", 4, 1.0)];
        for _ in 0..10 {
            march(&mut state);
        }
        assert!(state.provinces[&state.armies[0].location].is_controlled_by(&fid("france")));
    }

    #[test]
    fn at_war_an_army_makes_for_the_enemy() {
        let mut state = at_war(vec![an_army(1, "france", "roussillon", 4, 1.0)]);
        march(&mut state);
        assert!(state.provinces[&state.armies[0].location].is_controlled_by(&fid("spain")));
    }

    #[test]
    fn a_hostile_fleet_bars_the_crossing() {
        let crossing = |blockader: Option<&str>| {
            let mut army = an_army(1, "france", "saint_domingue", 4, 1.0);
            army.order = Some(ArmyOrder::MoveTo(pid("jamaica")));
            let mut state = world_1680();
            start_war(&mut state.diplomacy, "france", "england");
            state.armies = vec![army];
            let shared: Vec<SeaZoneId> = state.provinces[&pid("jamaica")].sea_zone_access.clone();
            for z in shared {
                state.sea_zones.get_mut(&z).unwrap().blockaded_by = blockader.map(fid);
            }
            !march(&mut state).is_empty()
        };
        assert!(crossing(None));
        assert!(crossing(Some("netherlands")), "a neutral's blockade is not against France");
        assert!(!crossing(Some("england")));
    }

    #[test]
    fn a_battle_costs_both_sides_and_moves_the_war() {
        let mut state = at_war(vec![
            an_army(1, "spain", "roussillon", 2, 1.0),
            an_army(2, "france", "roussillon", 10, 1.0),
        ]);
        let result = battle(&mut state, 1);
        assert!(result.log[0].contains("[BATTLE]"));
        assert!(state.armies.iter().all(|a| a.regiments.iter().all(|r| r.strength < 1.0)));
        assert!(state.diplomacy.wars.values().next().unwrap().war_score > 0, "France is winning its war");
        assert!(
            state.provinces[&state.armies[0].location].is_controlled_by(&fid("spain")),
            "the beaten army falls back to its own country"
        );
        assert!(state.armies[0].regiments[0].morale < 1.0);
        assert_eq!(state.armies[1].location, pid("roussillon"));
    }

    #[test]
    fn armies_at_peace_share_a_province_without_fighting() {
        let mut state = world_1680();
        state.armies = vec![
            an_army(1, "spain", "catalonia", 2, 1.0),
            an_army(2, "france", "catalonia", 10, 1.0),
        ];
        assert!(battle(&mut state, 1).log.is_empty());
    }

    #[test]
    fn an_undefended_province_is_stormed() {
        let mut state = at_war(vec![an_army(1, "france", "catalonia", 10, 1.0)]);
        let p = &mut state.provinces.get_mut(&pid("catalonia")).unwrap().state;
        (p.garrison, p.fortification_level) = (3, 0);
        let result = occupy(&mut state);
        assert_eq!(occupier(&state, "catalonia").as_deref(), Some("france"));
        assert!(state.provinces[&pid("catalonia")].is_controlled_by(&fid("spain")), "not yet ceded");
        assert!(result.log[0].contains("[OCCUPATION]"));
    }

    #[test]
    fn a_fortress_must_be_starved_out() {
        let mut state = at_war(vec![an_army(1, "france", "catalonia", 2, 1.0)]);
        let p = &mut state.provinces.get_mut(&pid("catalonia")).unwrap().state;
        (p.garrison, p.fortification_level) = (20, 0);
        assert!(occupy(&mut state).log[0].contains("[SIEGE]"));
        assert!(state.armies[0].is_besieging);
        assert_eq!(occupier(&state, "catalonia"), None);
        let mut seasons = 1;
        while occupier(&state, "catalonia").is_none() {
            occupy(&mut state);
            seasons += 1;
            assert!(seasons < 60, "it never fell");
        }
        assert!(seasons > 3);
    }

    #[test]
    fn an_army_cannot_storm_the_season_it_arrives() {
        let mut state = at_war(vec![an_army(1, "france", "catalonia", 10, 1.0)]);
        resolve_occupations(&mut state, &BTreeSet::from([1]), &mut TickResult::default());
        assert_eq!(occupier(&state, "catalonia"), None);
    }

    #[test]
    fn a_defending_army_prevents_occupation() {
        let mut state = at_war(vec![
            an_army(1, "france", "catalonia", 10, 1.0),
            an_army(2, "spain", "catalonia", 1, 1.0),
        ]);
        occupy(&mut state);
        assert_eq!(occupier(&state, "catalonia"), None);
    }

    #[test]
    fn neutrals_do_not_occupy() {
        let mut state = at_war(vec![an_army(1, "england", "catalonia", 10, 1.0)]);
        occupy(&mut state);
        assert_eq!(occupier(&state, "catalonia"), None);
    }

    #[test]
    fn relief_lifts_an_occupation_unless_the_occupier_stands_there() {
        let relieved = |armies| {
            let mut state = at_war(armies);
            state.provinces.get_mut(&pid("catalonia")).unwrap().state.occupier = Some(fid("france"));
            occupy(&mut state);
            occupier(&state, "catalonia").is_none()
        };
        let spanish = || an_army(1, "spain", "catalonia", 4, 1.0);
        assert!(relieved(vec![spanish()]));
        assert!(!relieved(vec![spanish(), an_army(2, "france", "catalonia", 1, 1.0)]));
        assert!(!relieved(vec![]));
    }

    #[test]
    fn war_scores_never_leave_the_scale() {
        let mut diplomacy = one_war("red", "blue");
        for _ in 0..20 {
            adjust_war_score(&fid("red"), &fid("blue"), 30, &mut diplomacy);
        }
        assert_eq!(diplomacy.wars[&WarId(0)].war_score, 100);
        for _ in 0..20 {
            adjust_war_score(&fid("blue"), &fid("red"), 30, &mut diplomacy);
        }
        assert_eq!(diplomacy.wars[&WarId(0)].war_score, -100);
    }

    #[test]
    fn every_culture_can_field_an_army_in_every_decade() {
        let templates = load_roster();
        let state = world_1680();
        for faction in state.factions.values() {
            for year in (1680..=1820).step_by(10) {
                let roster = available_templates(&templates, faction.military_culture, year, &faction.id.0);
                assert_eq!(plan_composition(&roster, 10).len(), 10, "{} in {year}", faction.name);
            }
        }
    }
}
