//! Assigning land to provinces.
//!
//! The obvious approach — give each place to whichever seed is nearest as the
//! crow flies — produces a map where Iceland governs Svalbard and Crete
//! governs Cyrenaica, because a straight line does not care that the ground
//! between them is sea. Distance here is therefore measured *through terrain*:
//! a flood fill outward from every seed, cheap over land and expensive over
//! water, which is much closer to how far a place actually was from its
//! capital in 1680 anyway.
//!
//! Water is crossable rather than forbidden, because a great many provinces
//! are not one landmass — the Philippines, the Moluccas, Denmark. Crossing it
//! simply costs enough that a province will not reach across a sea for land
//! that something on the same shore could claim.
//!
//! The flood produces a per-pixel answer. Borders are then snapped back onto
//! Natural Earth's administrative units wherever a unit falls clearly inside
//! one province, which is what keeps frontiers on real rivers and watersheds
//! instead of on the geometric bisectors a raw flood would leave behind.

use crate::atoms::Atom;
use crate::features::{self, Features};
use crate::geo_util::Grid;
use crate::raster::{fill_polygon, ProvinceRaster, UNASSIGNED};
use crate::seeds::Seeds;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, BTreeMap};

/// No atom covers this pixel.
const NO_ATOM: u32 = u32::MAX;

/// Costs are carried as hundredths of a kilometre so the queue can order them
/// as integers — float keys in a priority queue are a well-known way to get a
/// different map on a different machine.
type Cost = u32;
const COST_SCALE: f64 = 100.0;

pub struct AssignParams {
    /// How much dearer a kilometre of sea is than a kilometre of land.
    pub sea_penalty: f64,
    /// How much dearer a kilometre of mountain range is than open country.
    /// This is what puts a border on the ridge: the flood arrives from both
    /// sides equally slowed, and meets in the middle of the range.
    pub mountain_penalty: f64,
    /// Flat cost of fording a river, in kilometres. Applied once at the
    /// crossing rather than along the bank, because that is what a river is:
    /// a line that is expensive to get over.
    pub river_crossing_km: f64,
    /// Cost ceiling, in penalised kilometres. Land beyond every seed's reach
    /// stays off the map — this is what keeps Svalbard and the Antarctic out
    /// without having to name them.
    pub max_cost_km: f64,
    /// Share of an administrative unit that must fall to one province before
    /// the whole unit is snapped to it.
    pub snap_share: f64,
}

impl Default for AssignParams {
    fn default() -> Self {
        AssignParams {
            sea_penalty: 12.0,
            mountain_penalty: 3.0,
            river_crossing_km: 60.0,
            max_cost_km: 3000.0,
            snap_share: 0.75,
        }
    }
}

#[derive(Default)]
pub struct AssignStats {
    pub land_pixels: u64,
    pub assigned_pixels: u64,
    pub atoms_snapped: usize,
    pub atoms_per_pixel: usize,
    pub unreached_atoms: Vec<String>,
    pub wrapped_polygons: usize,
    /// Pixels an administrative unit claimed that turned out to be lake.
    pub lake_pixels_cut: u64,
}

/// A ring listed from −179° to +179° is one that crosses the antimeridian, not
/// one that girdles the planet — but a scanline fill cannot tell the difference
/// and would paint the whole latitude band. Natural Earth splits such shapes
/// upstream; the few that survive are dropped here, and the landmass layer
/// covers the same ground anyway.
pub fn wraps_antimeridian(polygon: &geo::Polygon<f64>) -> bool {
    use geo::algorithm::bounding_rect::BoundingRect;
    polygon
        .bounding_rect()
        .is_some_and(|r| r.max().x - r.min().x > 180.0)
}

/// Build the province raster.
pub fn assign(
    grid: Grid,
    atoms: &[Atom],
    extra_land: &[geo::Polygon<f64>],
    features: &Features,
    seeds: &Seeds,
    params: &AssignParams,
) -> (ProvinceRaster, AssignStats) {
    let mut stats = AssignStats::default();

    // ── Which administrative unit covers each pixel, and where land is ──────
    let mut atom_of = vec![NO_ATOM; grid.len()];
    let mut land = vec![false; grid.len()];

    for (i, atom) in atoms.iter().enumerate() {
        for polygon in &atom.geometry {
            if wraps_antimeridian(polygon) {
                stats.wrapped_polygons += 1;
                continue;
            }
            fill_polygon(grid, polygon, |x, y| {
                let idx = grid.index(x, y);
                atom_of[idx] = i as u32;
                land[idx] = true;
            });
        }
    }
    // The landmass layer catches coastline and small islands the admin-1 layer
    // does not resolve. They get no atom, so they are assigned per pixel.
    for polygon in extra_land {
        if wraps_antimeridian(polygon) {
            stats.wrapped_polygons += 1;
            continue;
        }
        fill_polygon(grid, polygon, |x, y| land[grid.index(x, y)] = true);
    }
    // A lake is water. Administrative units are drawn over the top of them and
    // the landmass layer does not cut them out, so without this Lake Superior
    // is dry ground and Ontario borders Michigan across it.
    for idx in 0..grid.len() {
        if features.has(idx, features::LAKE) {
            land[idx] = false;
            if atom_of[idx] != NO_ATOM {
                atom_of[idx] = NO_ATOM;
                stats.lake_pixels_cut += 1;
            }
        }
    }
    stats.land_pixels = land.iter().filter(|&&l| l).count() as u64;

    // ── Flood outward from every anchor ─────────────────────────────────────
    let owner = flood(grid, &land, features, seeds, params);

    // ── Snap borders back onto administrative units ─────────────────────────
    let mut atom_majority: Vec<u16> = vec![UNASSIGNED; atoms.len()];
    {
        let mut tally: Vec<BTreeMap<u16, u32>> = vec![BTreeMap::new(); atoms.len()];
        for (idx, &a) in atom_of.iter().enumerate() {
            if a == NO_ATOM {
                continue;
            }
            let o = owner[idx];
            if o != UNASSIGNED {
                *tally[a as usize].entry(o).or_insert(0) += 1;
            }
        }
        for (i, counts) in tally.iter().enumerate() {
            let total: u32 = counts.values().sum();
            if total == 0 {
                stats
                    .unreached_atoms
                    .push(format!("{} ({})", atoms[i].name, atoms[i].code));
                continue;
            }
            let (&best, &n) = counts.iter().max_by_key(|(_, &n)| n).expect("non-empty");
            // A unit that lands squarely in one province becomes part of that
            // province entire, border and all. A unit split more evenly than
            // that is genuinely bigger than the provinces around it — Sakha,
            // Western Australia — and keeps its per-pixel division instead.
            if n as f64 / total as f64 >= params.snap_share {
                atom_majority[i] = best;
                stats.atoms_snapped += 1;
            } else {
                stats.atoms_per_pixel += 1;
            }
        }
    }

    // ── Compose the final raster ────────────────────────────────────────────
    let mut raster = ProvinceRaster::new(grid);
    for idx in 0..grid.len() {
        if !land[idx] {
            continue; // sea was only ever a transit medium for the flood
        }
        let a = atom_of[idx];
        let value = if a != NO_ATOM && atom_majority[a as usize] != UNASSIGNED {
            atom_majority[a as usize]
        } else {
            owner[idx]
        };
        raster.cells[idx] = value;
        if value != UNASSIGNED {
            stats.assigned_pixels += 1;
        }
    }

    (raster, stats)
}

/// Multi-source Dijkstra from every province anchor, over land cheaply and
/// water dearly, stopping at the cost ceiling.
///
/// Mountains and rivers enter here. They are not obstacles to be routed around
/// so much as prices to be paid, and pricing them is what makes the resulting
/// borders look like real ones: the flood from either side of a range slows
/// equally and meets along the ridge, and a river is a line the flood will
/// only cross once it has run out of cheaper ground to take.
fn flood(
    grid: Grid,
    land: &[bool],
    features: &Features,
    seeds: &Seeds,
    params: &AssignParams,
) -> Vec<u16> {
    let max_cost = (params.max_cost_km * COST_SCALE) as Cost;

    let mut cost: Vec<Cost> = vec![Cost::MAX; grid.len()];
    let mut owner: Vec<u16> = vec![UNASSIGNED; grid.len()];
    let mut heap: BinaryHeap<Reverse<(Cost, u32)>> = BinaryHeap::new();

    // Step costs depend only on the row, so precompute them once rather than
    // recomputing a cosine for every one of 130 million edge relaxations.
    let step_v = (grid.pixel_height_km() * COST_SCALE) as Cost;
    let step_h: Vec<Cost> = (0..grid.height)
        .map(|y| (grid.pixel_width_km(y) * COST_SCALE) as Cost)
        .collect();
    let sea_penalty = params.sea_penalty;
    let mountain_penalty = params.mountain_penalty;
    let ford = (params.river_crossing_km * COST_SCALE) as Cost;

    for seed in &seeds.list {
        for anchor in &seed.anchors {
            let x = grid.col_of(anchor[1]).round().rem_euclid(grid.width as f64) as u32;
            let y = (grid.row_of(anchor[0]).round().max(0.0) as u32).min(grid.height - 1);
            let idx = grid.index(x, y);
            // An anchor may land a pixel offshore at this resolution; seeding
            // it regardless lets the flood step onto its own island.
            if cost[idx] == 0 {
                continue; // two anchors in the same pixel
            }
            cost[idx] = 0;
            owner[idx] = seed.index as u16 + 1;
            heap.push(Reverse((0, idx as u32)));
        }
    }

    while let Some(Reverse((c, idx))) = heap.pop() {
        let idx = idx as usize;
        if c > cost[idx] {
            continue; // stale queue entry
        }
        let y = (idx / grid.width as usize) as u32;
        let x = (idx % grid.width as usize) as u32;
        let here = owner[idx];

        let relax = |nx: u32, ny: u32, base: Cost, cost: &mut Vec<Cost>, owner: &mut Vec<u16>, heap: &mut BinaryHeap<Reverse<(Cost, u32)>>| {
            let n = grid.index(nx, ny);
            let mut step = if !land[n] {
                (base as f64 * sea_penalty) as Cost
            } else if features.has(n, features::MOUNTAIN) {
                (base as f64 * mountain_penalty) as Cost
            } else {
                base
            };
            // Entering a river pixel from a non-river one is a ford. Moving
            // along a river costs nothing extra — a river is a barrier across,
            // not along, and historically it was a road along.
            if features.has(n, features::RIVER) && !features.has(idx, features::RIVER) {
                step = step.saturating_add(ford);
            }
            let next = c.saturating_add(step);
            if next <= max_cost && next < cost[n] {
                cost[n] = next;
                owner[n] = here;
                heap.push(Reverse((next, n as u32)));
            }
        };

        // East and west wrap: the map is a cylinder, and Kamchatka's neighbour
        // across the antimeridian is Alaska, not the far side of Eurasia.
        let east = if x + 1 == grid.width { 0 } else { x + 1 };
        let west = if x == 0 { grid.width - 1 } else { x - 1 };
        relax(east, y, step_h[y as usize], &mut cost, &mut owner, &mut heap);
        relax(west, y, step_h[y as usize], &mut cost, &mut owner, &mut heap);
        if y + 1 < grid.height {
            relax(x, y + 1, step_v, &mut cost, &mut owner, &mut heap);
        }
        if y > 0 {
            relax(x, y - 1, step_v, &mut cost, &mut owner, &mut heap);
        }
    }

    owner
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::*;

    use crate::raster::ProvinceRaster;
    use geo::MultiPolygon;

    /// 10° pixels; row 9 is just south of the equator.
    const GRID: Grid = Grid { width: 36, height: 18 };

    fn land(west: f64, south: f64, east: f64, north: f64) -> geo::Polygon<f64> {
        rectangle(west, south, east, north)
    }

    fn assigned(
        atoms: &[Atom],
        extra: &[geo::Polygon<f64>],
        features: &Features,
        list: &[(&str, f64, f64)],
        max_cost_km: f64,
    ) -> (ProvinceRaster, AssignStats) {
        let params = AssignParams { max_cost_km, ..AssignParams::default() };
        assign(GRID, atoms, extra, features, &seeds(list), &params)
    }

    fn at(raster: &ProvinceRaster, lat: f64, lon: f64) -> u16 {
        raster.cells[GRID.index(GRID.col_of(lon).round() as u32, GRID.row_of(lat).round() as u32)]
    }

    #[test]
    fn open_land_is_divided_down_the_middle() {
        let (map, stats) = assigned(
            &[],
            &[land(-60.0, -10.0, 60.0, 10.0)],
            &Features::empty(GRID),
            &[("west", 5.0, -55.0), ("east", 5.0, 55.0)],
            50_000.0,
        );
        assert_eq!(sketch(&map)[8], "............aaaaaabbbbbb............");
        assert_eq!(stats.land_pixels, stats.assigned_pixels);
    }

    #[test]
    fn the_sea_is_crossed_but_never_owned() {
        let islands = [land(-60.0, 0.0, -30.0, 10.0), land(-10.0, 0.0, 10.0, 10.0)];
        let one = [("a", 5.0, -55.0)];
        let (map, _) = assigned(&[], &islands, &Features::empty(GRID), &one, 500_000.0);
        assert_eq!(at(&map, 5.0, -5.0), 1, "the far island is reached");
        assert_eq!(at(&map, 5.0, -25.0), UNASSIGNED, "the strait stays sea");
    }

    #[test]
    fn land_beyond_reach_stays_off_the_map() {
        let islands = [land(-60.0, 0.0, -30.0, 10.0), land(-10.0, 0.0, 10.0, 10.0)];
        let (map, _) = assigned(&[], &islands, &Features::empty(GRID), &[("a", 5.0, -55.0)], 4000.0);
        assert_eq!(at(&map, 5.0, -55.0), 1);
        assert_eq!(at(&map, 5.0, -5.0), UNASSIGNED);
    }

    #[test]
    fn mountains_push_the_border_towards_whoever_must_climb() {
        let border = |ridge: bool| {
            let mut features = Features::empty(GRID);
            if ridge {
                for lon in [-45.0, -35.0, -25.0] {
                    let i = GRID.index(GRID.col_of(lon).round() as u32, 8);
                    features.cells[i] |= features::MOUNTAIN;
                }
            }
            let strip = [land(-60.0, 0.0, 60.0, 10.0)];
            let (map, _) = assigned(&[], &strip, &features, &[("a", 5.0, -55.0), ("b", 5.0, 55.0)], 90_000.0);
            sketch(&map)[8].matches('a').count()
        };
        assert_eq!(border(false), 6);
        assert!(border(true) < 6, "the western power is slowed by its own mountains");
    }

    #[test]
    fn a_unit_mostly_in_one_province_joins_it_whole() {
        let unit = |code: &str, west, east| Atom {
            code: code.into(),
            name: code.into(),
            geometry: MultiPolygon::new(vec![land(west, 0.0, east, 10.0)]),
        };
        let list = [("a", 5.0, -55.0), ("b", 5.0, 55.0)];
        let strip = |west_unit_ends: f64| {
            let atoms = [unit("W", -60.0, west_unit_ends), unit("E", west_unit_ends, 60.0)];
            let (map, stats) = assigned(&atoms, &[], &Features::empty(GRID), &list, 90_000.0);
            (sketch(&map)[8].trim_matches('.').to_string(), stats)
        };
        let (row, stats) = strip(10.0); // six of seven pixels are nearer to a
        assert_eq!(row, "aaaaaaabbbbb");
        assert_eq!(stats.atoms_snapped, 2);
        let (row, stats) = strip(50.0); // six of eleven: too even to snap
        assert_eq!(row, "aaaaaabbbbbb");
        assert_eq!(stats.atoms_per_pixel, 1);
    }

    #[test]
    fn lakes_are_cut_out_of_the_land() {
        let mut features = Features::empty(GRID);
        let lake = GRID.index(GRID.col_of(5.0).round() as u32, 8);
        features.cells[lake] |= features::LAKE;
        let strip = [land(-60.0, 0.0, 60.0, 10.0)];
        let (map, _) = assigned(&[], &strip, &features, &[("a", 5.0, -55.0)], 90_000.0);
        assert_eq!(map.cells[lake], UNASSIGNED);
        assert_eq!(at(&map, 5.0, 55.0), 1, "and the flood goes on past it");
    }

    #[test]
    fn shapes_that_wrap_the_world_are_recognised() {
        assert!(wraps_antimeridian(&rectangle(-179.0, 0.0, 179.0, 10.0)));
        assert!(!wraps_antimeridian(&rectangle(-60.0, 0.0, 60.0, 10.0)));
    }
}
