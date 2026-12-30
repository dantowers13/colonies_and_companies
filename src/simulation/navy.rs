//! The fleet layer: squadrons built at shipyard towns, sea-zone movement,
//! naval battles, and blockades imposed by real ships.
//!
//! This is what turns the sea into a conqueror's tool: blockades now come
//! from fleet dominance (replacing the old naval-manpower abstraction), and
//! armies cannot make amphibious hops through waters an enemy fleet
//! controls. Britain can only land on the Ganges because the Royal Navy
//! holds the Bay of Bengal — and a power without a navy cannot cross to an
//! island at war with it.

use crate::model::faction::FactionId;
use crate::model::military::{Fleet, MilitaryCulture, ShipRole, ShipTemplate, Vessel};
use crate::model::sea_zone::SeaZoneId;
use crate::simulation::turn::TickResult;
use crate::GameState;
use rand::rngs::SmallRng;
use rand::Rng;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Gold upkeep per vessel per season.
pub const VESSEL_UPKEEP: f32 = 2.0;

// ── Construction ──────────────────────────────────────────────────────────────

pub fn available_ships<'a>(
    templates: &'a [ShipTemplate],
    culture: MilitaryCulture,
    year: u16,
    faction_id: &str,
) -> Vec<&'a ShipTemplate> {
    templates
        .iter()
        .filter(|t| t.available(culture, year, faction_id))
        .collect()
}

fn best_ship<'a>(roster: &[&'a ShipTemplate], roles: &[ShipRole]) -> Option<&'a ShipTemplate> {
    roles.iter().find_map(|role| {
        roster
            .iter()
            .filter(|t| t.role == *role)
            .max_by(|a, b| a.power.partial_cmp(&b.power).unwrap_or(std::cmp::Ordering::Equal))
            .copied()
    })
}

/// Best fighting value per gold among the given roles — the workhorse pick
/// (this is why the 74 ruled the line: the best power-for-money afloat).
fn workhorse_of<'a>(roster: &[&'a ShipTemplate], roles: &[ShipRole]) -> Option<&'a ShipTemplate> {
    roles.iter().find_map(|role| {
        roster
            .iter()
            .filter(|t| t.role == *role)
            .max_by(|a, b| {
                (a.power / a.gold_cost)
                    .partial_cmp(&(b.power / b.gold_cost))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .copied()
    })
}

/// A squadron: one flagship (the biggest thing afloat — a first rate if the
/// culture builds them), workhorse capital ships, screened by cruisers and
/// light craft. Six vessels at most per build.
fn plan_squadron<'a>(roster: &[&'a ShipTemplate], n: usize) -> Vec<&'a ShipTemplate> {
    use ShipRole::*;
    let flagship = best_ship(roster, &[ShipOfTheLine, Galley, Frigate]);
    let line = workhorse_of(roster, &[ShipOfTheLine, Galley, Frigate]);
    let cruiser = workhorse_of(roster, &[Frigate, LightCraft, Galley]);
    let light = workhorse_of(roster, &[LightCraft, Galley, Frigate]);
    (0..n)
        .filter_map(|i| {
            if i == 0 {
                flagship.or(line).or(cruiser)
            } else {
                match i % 3 {
                    0 => line.or(cruiser),
                    1 => cruiser.or(light),
                    _ => light.or(cruiser),
                }
            }
        })
        .collect()
}

/// Build a fleet at a province with a working shipyard; it launches into the
/// province's first sea zone. Returns vessels built (0 = could not build).
pub fn build_fleet(
    fid: &FactionId,
    province_id: &crate::model::province::ProvinceId,
    state: &mut GameState,
    result: &mut TickResult,
) -> usize {
    let Some(province) = state.provinces.get(province_id) else { return 0 };
    if !province.is_controlled_by(fid) || province.shipyard_count() == 0 {
        return 0;
    }
    let Some(home_zone) = province.sea_zone_access.first().cloned() else { return 0 };
    let Some(faction) = state.factions.get(fid) else { return 0 };

    let roster = available_ships(
        &state.ship_templates,
        faction.military_culture,
        state.date.year,
        &fid.0,
    );
    if roster.is_empty() {
        return 0;
    }

    let budget = faction.treasury / 2.0;
    let crews = faction.naval_manpower;
    let mut chosen: Vec<&ShipTemplate> = Vec::new();
    let (mut gold, mut crew) = (0.0_f32, 0_u32);
    for t in plan_squadron(&roster, 6) {
        if gold + t.gold_cost > budget || crew + t.crew > crews {
            break;
        }
        gold += t.gold_cost;
        crew += t.crew;
        chosen.push(t);
    }
    if chosen.len() < 2 {
        return 0;
    }

    let vessels: Vec<Vessel> = chosen
        .iter()
        .map(|t| Vessel {
            name: t.name.clone(),
            role: t.role,
            power: t.power,
            crew: t.crew,
            strength: 1.0,
        })
        .collect();

    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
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
    faction.naval_manpower -= crew;
    let adjective = faction.adjective.clone();

    let n = vessels.len();
    let next_id = state.fleets.iter().map(|f| f.id).max().map_or(0, |m| m + 1);
    let zone_name = state
        .sea_zones
        .get(&home_zone)
        .map(|z| z.name.clone())
        .unwrap_or_else(|| home_zone.0.clone());
    state.fleets.push(Fleet {
        id: next_id,
        owner: fid.clone(),
        name: format!("{} Fleet", adjective),
        location: home_zone,
        vessels,
        transporting: None,
        order: None,
    });
    result.log(format!("  [LAUNCH] {} Fleet puts to sea in the {} ({}).", adjective, zone_name, summary));
    n
}

/// Lay up the weakest fleet of `fid`: ships sold or rotted in ordinary,
/// half the crews returned to the naval manpower pool.
pub fn decommission_weakest(fid: &FactionId, state: &mut GameState, result: &mut TickResult) {
    let weakest = state
        .fleets
        .iter()
        .enumerate()
        .filter(|(_, f)| &f.owner == fid)
        .min_by(|(_, a), (_, b)| {
            a.total_power()
                .partial_cmp(&b.total_power())
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|(i, _)| i);
    if let Some(i) = weakest {
        let fleet = state.fleets.remove(i);
        let crews: u32 = fleet
            .vessels
            .iter()
            .map(|v| (v.crew as f32 * v.strength * 0.5) as u32)
            .sum();
        if let Some(f) = state.factions.get_mut(fid) {
            f.naval_manpower += crews;
        }
        result.log(format!("  [LAID UP] The {} is decommissioned.", fleet.name));
    }
}

// ── Zone pathfinding ──────────────────────────────────────────────────────────

fn first_zone_step(
    state: &GameState,
    start: &SeaZoneId,
    target: impl Fn(&SeaZoneId) -> bool,
    max_depth: u32,
) -> Option<SeaZoneId> {
    if target(start) {
        return None;
    }
    let mut visited: BTreeSet<SeaZoneId> = BTreeSet::new();
    visited.insert(start.clone());
    let mut queue: VecDeque<(SeaZoneId, SeaZoneId, u32)> = VecDeque::new();
    if let Some(z) = state.sea_zones.get(start) {
        for adj in &z.adjacent_zones {
            if visited.insert(adj.clone()) {
                queue.push_back((adj.clone(), adj.clone(), 1));
            }
        }
    }
    while let Some((current, first, depth)) = queue.pop_front() {
        if target(&current) {
            return Some(first);
        }
        if depth >= max_depth {
            continue;
        }
        if let Some(z) = state.sea_zones.get(&current) {
            for adj in &z.adjacent_zones {
                if visited.insert(adj.clone()) {
                    queue.push_back((adj.clone(), first.clone(), depth + 1));
                }
            }
        }
    }
    None
}

// ── Navy tick ─────────────────────────────────────────────────────────────────

pub fn tick(state: &mut GameState, result: &mut TickResult, rng: &mut SmallRng) {
    move_fleets(state);
    resolve_naval_battles(state, result, rng);
    update_blockades(state, result);
    // Sunk squadrons vanish
    state.fleets.retain(|f| f.vessels.iter().any(|v| v.strength > 0.1));
}

/// Zones adjacent to any port province of the given faction set.
fn home_zones_of(state: &GameState, factions: &BTreeSet<FactionId>) -> BTreeSet<SeaZoneId> {
    let mut zones = BTreeSet::new();
    for p in state.provinces.values() {
        if let Some(c) = &p.state.controller {
            if p.has_port && factions.contains(c) {
                zones.extend(p.sea_zone_access.iter().cloned());
            }
        }
    }
    zones
}

fn move_fleets(state: &mut GameState) {
    let moves: Vec<(usize, SeaZoneId)> = state
        .fleets
        .iter()
        .enumerate()
        .filter_map(|(i, fleet)| {
            // Player orders override automatic cruising.
            match &fleet.order {
                Some(crate::model::military::FleetOrder::Hold) => return None,
                Some(crate::model::military::FleetOrder::MoveTo(dest)) => {
                    if &fleet.location == dest {
                        return None;
                    }
                    let dest = dest.clone();
                    let step = first_zone_step(state, &fleet.location, |z| z == &dest, 12)?;
                    return Some((i, step));
                }
                None => {}
            }
            let enemies = state.diplomacy.enemies_of(&fleet.owner);
            if !enemies.is_empty() {
                // At war: seek the enemy's home waters (to blockade) or
                // enemy fleets (to engage).
                let enemy_zones = home_zones_of(state, &enemies);
                let enemy_fleet_zones: BTreeSet<SeaZoneId> = state
                    .fleets
                    .iter()
                    .filter(|f| enemies.contains(&f.owner))
                    .map(|f| f.location.clone())
                    .collect();
                let step = first_zone_step(
                    state,
                    &fleet.location,
                    |z| enemy_fleet_zones.contains(z) || enemy_zones.contains(z),
                    6,
                )?;
                Some((i, step))
            } else {
                // Peace: head for home waters.
                let mut own = BTreeSet::new();
                own.insert(fleet.owner.clone());
                let home = home_zones_of(state, &own);
                let step = first_zone_step(state, &fleet.location, |z| home.contains(z), 8)?;
                Some((i, step))
            }
        })
        .collect();
    for (i, dest) in moves {
        if let Some(fleet) = state.fleets.get_mut(i) {
            fleet.location = dest;
            if fleet.order == Some(crate::model::military::FleetOrder::MoveTo(fleet.location.clone())) {
                fleet.order = Some(crate::model::military::FleetOrder::Hold);
            }
        }
    }
}

fn resolve_naval_battles(state: &mut GameState, result: &mut TickResult, rng: &mut SmallRng) {
    // One battle per zone per tick between the two strongest hostile fleets.
    let mut by_zone: BTreeMap<SeaZoneId, Vec<usize>> = BTreeMap::new();
    for (i, f) in state.fleets.iter().enumerate() {
        by_zone.entry(f.location.clone()).or_default().push(i);
    }

    for (zone, indices) in by_zone {
        let pair = {
            let mut found = None;
            'outer: for (pos, &a) in indices.iter().enumerate() {
                for &b in &indices[pos + 1..] {
                    let (oa, ob) = (&state.fleets[a].owner, &state.fleets[b].owner);
                    if oa != ob && state.diplomacy.are_at_war(oa, ob) {
                        found = Some((a, b));
                        break 'outer;
                    }
                }
            }
            found
        };
        let Some((a, b)) = pair else { continue };

        let power_a = state.fleets[a].total_power() * rng.gen_range(0.8..1.2);
        let power_b = state.fleets[b].total_power() * rng.gen_range(0.8..1.2);
        let (win, lose) = if power_a >= power_b { (a, b) } else { (b, a) };
        let ratio = (power_a.max(power_b) / power_a.min(power_b).max(0.01)).min(3.0);
        let loser_loss = (0.25 + 0.15 * (ratio - 1.0)).min(0.6);
        let winner_loss = loser_loss * 0.3;

        for (idx, loss) in [(win, winner_loss), (lose, loser_loss)] {
            for v in state.fleets[idx].vessels.iter_mut() {
                v.strength = (v.strength - loss).max(0.0);
            }
            state.fleets[idx].vessels.retain(|v| v.strength > 0.1);
        }

        let zone_name = state.sea_zones.get(&zone).map(|z| z.name.clone()).unwrap_or_default();
        let winner_name = state.fleets[win].name.clone();
        let loser_name = state.fleets[lose].name.clone();
        result.log(format!(
            "  [SEA BATTLE] The {} defeats the {} in the {}.",
            winner_name, loser_name, zone_name
        ));

        // War score: naval victories count.
        let (w_owner, l_owner) = (state.fleets[win].owner.clone(), state.fleets[lose].owner.clone());
        crate::simulation::military::adjust_war_score(
            &w_owner,
            &l_owner,
            (loser_loss * 20.0) as i32,
            &mut state.diplomacy,
        );

        // The beaten fleet runs for home waters.
        let mut own = BTreeSet::new();
        own.insert(l_owner);
        let home = home_zones_of(state, &own);
        let retreat = first_zone_step(state, &zone, |z| home.contains(z), 6);
        if let Some(step) = retreat {
            state.fleets[lose].location = step;
        }
    }
}

/// Blockades now come from ships: a zone is blockaded by the faction whose
/// fleets dominate it (≥2× any hostile fleet power present) while at war
/// with someone whose ports touch the zone.
fn update_blockades(state: &mut GameState, result: &mut TickResult) {
    let previous: BTreeMap<SeaZoneId, FactionId> = state
        .sea_zones
        .iter()
        .filter_map(|(id, z)| z.blockaded_by.clone().map(|f| (id.clone(), f)))
        .collect();

    // Fleet power per (zone, faction).
    let mut power: BTreeMap<(SeaZoneId, FactionId), f32> = BTreeMap::new();
    for f in &state.fleets {
        *power.entry((f.location.clone(), f.owner.clone())).or_insert(0.0) += f.total_power();
    }

    let mut planned: BTreeMap<SeaZoneId, FactionId> = BTreeMap::new();
    for ((zone, fid), p) in &power {
        // Must dominate the zone.
        let hostile_power: f32 = power
            .iter()
            .filter(|((z, other), _)| {
                z == zone && other != fid && state.diplomacy.are_at_war(fid, other)
            })
            .map(|(_, pw)| *pw)
            .sum();
        if *p < 4.0 || *p < hostile_power * 2.0 {
            continue;
        }
        // Must be at war with a power whose ports touch this zone.
        let enemies = state.diplomacy.enemies_of(fid);
        if enemies.is_empty() {
            continue;
        }
        let enemy_ports_here = state.provinces.values().any(|pr| {
            pr.has_port
                && pr.state.controller.as_ref().is_some_and(|c| enemies.contains(c))
                && pr.sea_zone_access.contains(zone)
        });
        if !enemy_ports_here {
            continue;
        }
        let entry = planned.entry(zone.clone());
        entry.or_insert_with(|| fid.clone());
    }

    for z in state.sea_zones.values_mut() {
        z.blockaded_by = None;
    }
    for (zone_id, fid) in &planned {
        if let Some(z) = state.sea_zones.get_mut(zone_id) {
            z.blockaded_by = Some(fid.clone());
        }
        if previous.get(zone_id) != Some(fid) {
            let fname = state.factions.get(fid).map(|f| f.name.as_str()).unwrap_or("?");
            let zname = state.sea_zones.get(zone_id).map(|z| z.name.as_str()).unwrap_or("?");
            result.log(format!("  [BLOCKADE] The fleet of {} blockades the {}.", fname, zname));
        }
    }
    for (zone_id, _) in previous {
        if !planned.contains_key(&zone_id) {
            let zname = state.sea_zones.get(&zone_id).map(|z| z.name.as_str()).unwrap_or("?");
            result.log(format!("  [BLOCKADE] The blockade of the {} is lifted.", zname));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;

    fn roster() -> Vec<ShipTemplate> {
        crate::data::loader::load_ships(std::path::Path::new("data")).expect("ships.toml loads")
    }

    #[test]
    fn the_seventy_four_arrives_in_1755() {
        let ships = roster();
        let rn_1740 = available_ships(&ships, MilitaryCulture::WesternEuropean, 1740, "england");
        let rn_1760 = available_ships(&ships, MilitaryCulture::WesternEuropean, 1760, "england");
        assert!(!rn_1740.iter().any(|t| t.name == "74-Gun Ship of the Line"));
        assert!(rn_1760.iter().any(|t| t.name == "74-Gun Ship of the Line"));
        // The squadron planner: a first-rate flagship, 74s as the workhorse
        // of the line — exactly the Royal Navy pattern.
        let squadron = plan_squadron(&rn_1760, 6);
        assert_eq!(squadron[0].name, "First-Rate Ship of the Line", "flagship leads");
        assert!(squadron.iter().any(|t| t.name == "74-Gun Ship of the Line"));
    }

    #[test]
    fn specialists_and_rates_exist_on_schedule() {
        let ships = roster();
        let rn_1685 = available_ships(&ships, MilitaryCulture::WesternEuropean, 1685, "england");
        // Bomb ketch from 1682 (the bombardment of Algiers made it famous).
        assert!(rn_1685.iter().any(|t| t.name == "Bomb Ketch"));
        // Fireships fade after 1780.
        let rn_1790 = available_ships(&ships, MilitaryCulture::WesternEuropean, 1790, "england");
        assert!(rn_1685.iter().any(|t| t.name == "Fireship"));
        assert!(!rn_1790.iter().any(|t| t.name == "Fireship"));
        // The galleon is Iberian and gone by 1710.
        let spain_1690 = available_ships(&ships, MilitaryCulture::WesternEuropean, 1690, "spain");
        let spain_1720 = available_ships(&ships, MilitaryCulture::WesternEuropean, 1720, "spain");
        assert!(spain_1690.iter().any(|t| t.name == "Galleon"));
        assert!(!spain_1720.iter().any(|t| t.name == "Galleon"));
        assert!(!rn_1685.iter().any(|t| t.name == "Galleon"), "no English galleons");
        // The fluyt is Dutch.
        let dutch = available_ships(&ships, MilitaryCulture::WesternEuropean, 1700, "netherlands");
        assert!(dutch.iter().any(|t| t.name == "Armed Fluyt"));
        assert!(!rn_1685.iter().any(|t| t.name == "Armed Fluyt"));
    }

    #[test]
    fn qing_sails_war_junks_not_ships_of_the_line() {
        let ships = roster();
        let qing = available_ships(&ships, MilitaryCulture::EastAsian, 1760, "qing");
        assert!(!qing.iter().any(|t| t.role == ShipRole::ShipOfTheLine));
        assert!(qing.iter().any(|t| t.name == "War Junk"));
        // Joseon's Panokseon is theirs alone.
        assert!(!qing.iter().any(|t| t.name == "Panokseon"));
        let joseon = available_ships(&ships, MilitaryCulture::EastAsian, 1760, "joseon");
        assert!(joseon.iter().any(|t| t.name == "Panokseon"));
    }

    #[test]
    fn galleys_are_gone_by_the_late_century() {
        let ships = roster();
        let med_1700 = available_ships(&ships, MilitaryCulture::IslamicGunpowder, 1700, "algiers");
        let med_1790 = available_ships(&ships, MilitaryCulture::IslamicGunpowder, 1790, "algiers");
        assert!(med_1700.iter().any(|t| t.role == ShipRole::Galley));
        assert!(!med_1790.iter().any(|t| t.role == ShipRole::Galley));
        // The xebec sails on.
        assert!(med_1790.iter().any(|t| t.name == "Xebec"));
    }

    use crate::model::military::FleetOrder;

    fn build(faction: &str, province: &str, gold: f32, crews: u32) -> (usize, GameState) {
        let mut state = world_1680();
        let f = state.factions.get_mut(&fid(faction)).unwrap();
        (f.treasury, f.naval_manpower) = (gold, crews);
        let built = build_fleet(&fid(faction), &pid(province), &mut state, &mut TickResult::default());
        (built, state)
    }

    #[test]
    fn portsmouth_launches_a_squadron_into_home_waters() {
        let (built, state) = build("england", "london_southeast_england", 10_000.0, 100_000);
        assert_eq!(built, 6);
        let fleet = &state.fleets[0];
        assert!(state.provinces[&pid("london_southeast_england")].sea_zone_access.contains(&fleet.location));
        let crew: u32 = fleet.vessels.iter().map(|v| v.crew).sum();
        let england = &state.factions[&fid("england")];
        assert_eq!(england.naval_manpower, 100_000 - crew);
        assert!((5_000.0..10_000.0).contains(&england.treasury));
    }

    #[test]
    fn fleets_need_a_yard_of_your_own_money_and_crews() {
        let yard = "london_southeast_england";
        for (why, faction, province, gold, crews) in [
            ("no shipyard", "england", "northern_england", 10_000.0, 100_000),
            ("not yours", "france", yard, 10_000.0, 100_000),
            ("no money", "england", yard, 50.0, 100_000),
            ("no sailors", "england", yard, 10_000.0, 10),
            ("no such place", "england", "atlantis", 10_000.0, 100_000),
        ] {
            let (built, state) = build(faction, province, gold, crews);
            assert_eq!(built, 0, "{why}");
            assert!(state.fleets.is_empty(), "{why}");
            assert_eq!(state.factions[&fid(faction)].treasury, gold, "{why}: nothing spent");
        }
    }

    #[test]
    fn laying_up_the_weakest_fleet_returns_half_its_crews() {
        let mut state = world_1680();
        state.fleets = vec![
            a_fleet(1, "england", "north_sea", 6, 2.0),
            a_fleet(2, "england", "north_sea", 2, 1.0),
            a_fleet(3, "france", "north_sea", 1, 1.0),
        ];
        let before = state.factions[&fid("england")].naval_manpower;
        decommission_weakest(&fid("england"), &mut state, &mut TickResult::default());
        assert_eq!(state.fleets.iter().map(|f| f.id).collect::<Vec<_>>(), [1, 3]);
        assert_eq!(state.factions[&fid("england")].naval_manpower, before + 200);
    }

    fn sea_war(fleets: Vec<Fleet>) -> GameState {
        let mut state = world_1680();
        start_war(&mut state.diplomacy, "england", "france");
        state.fleets = fleets;
        state
    }

    fn blockader(state: &GameState, zone: &str) -> Option<String> {
        state.sea_zones[&zid(zone)].blockaded_by.as_ref().map(|f| f.0.clone())
    }

    #[test]
    fn a_dominant_fleet_off_enemy_ports_blockades_them() {
        let mut state = sea_war(vec![a_fleet(1, "england", "english_channel", 6, 2.0)]);
        let mut result = TickResult::default();
        update_blockades(&mut state, &mut result);
        assert_eq!(blockader(&state, "english_channel").as_deref(), Some("england"));
        assert!(result.log[0].contains("blockades"));

        state.fleets.clear();
        let mut result = TickResult::default();
        update_blockades(&mut state, &mut result);
        assert_eq!(blockader(&state, "english_channel"), None);
        assert!(result.log[0].contains("lifted"));
    }

    #[test]
    fn blockades_need_war_strength_and_an_enemy_port() {
        let blockades = |fleets: Vec<Fleet>, zone: &str, peace: bool| {
            let mut state = sea_war(fleets);
            if peace {
                state.diplomacy.wars.clear();
            }
            update_blockades(&mut state, &mut TickResult::default());
            blockader(&state, zone).is_some()
        };
        let english = |zone: &str, ships| a_fleet(1, "england", zone, ships, 2.0);
        assert!(!blockades(vec![english("english_channel", 6)], "english_channel", true), "at peace");
        assert!(!blockades(vec![english("english_channel", 1)], "english_channel", false), "one frigate");
        assert!(!blockades(vec![english("black_sea", 6)], "black_sea", false), "no French ports there");
        let contested = vec![english("english_channel", 6), a_fleet(2, "france", "english_channel", 5, 2.0)];
        assert!(!blockades(contested, "english_channel", false), "the French are still afloat");
    }

    #[test]
    fn the_stronger_fleet_wins_and_the_score_shows_it() {
        let mut state = sea_war(vec![
            a_fleet(1, "france", "english_channel", 2, 1.0),
            a_fleet(2, "england", "english_channel", 6, 2.0),
        ]);
        let mut result = TickResult::default();
        resolve_naval_battles(&mut state, &mut result, &mut seeded(1));
        assert!(result.log[0].contains("england fleet 2 defeats the france fleet 1"), "{:?}", result.log);
        assert!(state.fleets[0].vessels[0].strength < state.fleets[1].vessels[0].strength);
        assert!(state.fleets[1].vessels[0].strength < 1.0, "victory is not free");
        assert!(state.diplomacy.wars.values().next().unwrap().war_score > 0);
    }

    #[test]
    fn fleets_at_peace_pass_each_other_by() {
        let mut state = sea_war(vec![
            a_fleet(1, "netherlands", "english_channel", 2, 1.0),
            a_fleet(2, "england", "english_channel", 6, 2.0),
        ]);
        let mut result = TickResult::default();
        resolve_naval_battles(&mut state, &mut result, &mut seeded(1));
        assert!(result.log.is_empty());
    }

    #[test]
    fn a_fleet_sails_where_it_is_sent_and_stays() {
        let mut fleet = a_fleet(1, "england", "north_sea", 4, 1.0);
        fleet.order = Some(FleetOrder::MoveTo(zid("caribbean_sea")));
        let mut state = world_1680();
        state.fleets = vec![fleet];
        let mut legs = 0;
        while state.fleets[0].location != zid("caribbean_sea") {
            move_fleets(&mut state);
            legs += 1;
            assert!(legs < 12, "lost at sea in {}", state.fleets[0].location);
        }
        assert!(legs > 1);
        assert_eq!(state.fleets[0].order, Some(FleetOrder::Hold));
        move_fleets(&mut state);
        assert_eq!(state.fleets[0].location, zid("caribbean_sea"));
    }

    #[test]
    fn peacetime_fleets_come_home() {
        let mut state = world_1680();
        state.fleets = vec![a_fleet(1, "england", "bay_of_bengal", 4, 1.0)];
        for _ in 0..10 {
            move_fleets(&mut state);
        }
        let home = home_zones_of(&state, &BTreeSet::from([fid("england")]));
        assert!(home.contains(&state.fleets[0].location));
    }

    #[test]
    fn every_coastal_culture_can_plan_a_squadron_in_every_decade() {
        let ships = roster();
        let state = world_1680();
        for p in state.provinces.values().filter(|p| p.has_port) {
            let Some(owner) = &p.state.controller else { continue };
            let culture = state.factions[owner].military_culture;
            for year in (1680..=1820).step_by(10) {
                let available = available_ships(&ships, culture, year, &owner.0);
                if culture != MilitaryCulture::SteppeNomad {
                    assert_eq!(plan_squadron(&available, 6).len(), 6, "{owner} in {year}");
                }
            }
        }
    }
}
