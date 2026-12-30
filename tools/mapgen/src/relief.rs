//! Measuring the elevation grid against the province raster.
//!
//! Two questions, answered in one place because they share the same walk.
//!
//! What is the ground like inside each province — how high, how rugged, how
//! much of it is highland. And what is the sea like immediately off it: how
//! deep, and how much continental shelf it has, the shelf being where the fish
//! are and so what a fishery port is actually working.

use crate::elevation::{CoastalWaters, ElevationGrid, ProvinceRelief, ReliefAccum};
use crate::raster::{ProvinceRaster, UNASSIGNED};
use std::collections::{BTreeMap, VecDeque};

/// How far offshore to look for shelf, in raster pixels. Twenty-five pixels is
/// roughly 120 km — far enough to find the shelf edge off a steep coast, near
/// enough that a province is not credited with fishing grounds it could not
/// row to.
const OFFSHORE_REACH_PX: u16 = 25;

/// Sea shallower than this counts as continental shelf.
const SHELF_DEPTH_M: i16 = -200;

/// Relief inside every province, sampled at the elevation grid's own
/// resolution rather than the province raster's.
///
/// Walking the source grid rather than the province raster matters for the
/// small provinces: Monaco covers a few hundred raster pixels but several
/// thousand elevation cells, and averaging the coarser of the two would throw
/// away most of what is known about it.
pub fn province_relief(
    raster: &ProvinceRaster,
    elevation: &ElevationGrid,
) -> BTreeMap<u16, ProvinceRelief> {
    let mut accum: BTreeMap<u16, ReliefAccum> = BTreeMap::new();
    let grid = raster.grid;

    for y in 0..elevation.height() {
        let lat = elevation.row_lat(y);
        let row = grid.row_of(lat).round();
        if row < 0.0 || row >= grid.height as f64 {
            continue;
        }
        let row = row as u32;

        for x in 0..elevation.width() {
            let Some(metres) = elevation.at_cell(x, y) else { continue };
            let col = grid
                .col_of(elevation.col_lon(x))
                .round()
                .rem_euclid(grid.width as f64) as u32;
            let province = raster.cells[grid.index(col, row)];
            if province != UNASSIGNED {
                accum.entry(province).or_default().add(metres);
            }
        }
    }

    accum.into_iter().map(|(id, a)| (id, a.finish())).collect()
}

/// The sea off each province, out to `OFFSHORE_REACH_PX`.
///
/// Every sea pixel is claimed by whichever coastline is nearest in pixels — a
/// breadth-first spread from all coasts at once — so a strait is divided
/// between the shores facing it rather than credited twice.
pub fn coastal_waters(
    raster: &ProvinceRaster,
    elevation: &ElevationGrid,
) -> BTreeMap<u16, CoastalWaters> {
    let grid = raster.grid;
    let mut owner: Vec<u16> = vec![UNASSIGNED; grid.len()];
    let mut steps: Vec<u16> = vec![u16::MAX; grid.len()];
    let mut queue: VecDeque<u32> = VecDeque::new();

    // Seed from every sea pixel touching land, tagged with that land.
    for y in 0..grid.height {
        for x in 0..grid.width {
            let index = grid.index(x, y);
            if raster.cells[index] != UNASSIGNED {
                continue; // this is land
            }
            let mut neighbour_land = UNASSIGNED;
            for (nx, ny) in neighbours(grid, x, y) {
                let v = raster.cells[grid.index(nx, ny)];
                if v != UNASSIGNED {
                    neighbour_land = v;
                    break;
                }
            }
            if neighbour_land != UNASSIGNED {
                owner[index] = neighbour_land;
                steps[index] = 0;
                queue.push_back(index as u32);
            }
        }
    }

    while let Some(index) = queue.pop_front() {
        let index = index as usize;
        let step = steps[index];
        if step >= OFFSHORE_REACH_PX {
            continue;
        }
        let y = (index / grid.width as usize) as u32;
        let x = (index % grid.width as usize) as u32;
        let here = owner[index];
        for (nx, ny) in neighbours(grid, x, y) {
            let n = grid.index(nx, ny);
            if raster.cells[n] != UNASSIGNED || steps[n] != u16::MAX {
                continue;
            }
            steps[n] = step + 1;
            owner[n] = here;
            queue.push_back(n as u32);
        }
    }

    let mut out: BTreeMap<u16, (f64, f64, u64)> = BTreeMap::new();
    for y in 0..grid.height {
        let lat = grid.row_lat(y);
        let area = grid.pixel_area_km2(y);
        for x in 0..grid.width {
            let index = grid.index(x, y);
            let province = owner[index];
            if province == UNASSIGNED {
                continue;
            }
            let Some(metres) = elevation.at(lat, grid.col_lon(x)) else { continue };
            // A pixel the province raster calls sea but the elevation grid
            // calls land is a coastline disagreement between two datasets, not
            // a fishing ground.
            if metres >= 0 {
                continue;
            }
            let entry = out.entry(province).or_insert((0.0, 0.0, 0));
            entry.0 += metres as f64;
            if metres >= SHELF_DEPTH_M {
                entry.1 += area;
            }
            entry.2 += 1;
        }
    }

    out.into_iter()
        .map(|(id, (sum, shelf, n))| {
            (
                id,
                CoastalWaters {
                    mean_depth_m: if n > 0 { sum / n as f64 } else { 0.0 },
                    shelf_km2: shelf,
                },
            )
        })
        .collect()
}

/// The four neighbours of a pixel, wrapping east–west.
fn neighbours(grid: crate::geo_util::Grid, x: u32, y: u32) -> impl Iterator<Item = (u32, u32)> {
    let east = if x + 1 == grid.width { 0 } else { x + 1 };
    let west = if x == 0 { grid.width - 1 } else { x - 1 };
    let mut out = vec![(east, y), (west, y)];
    if y + 1 < grid.height {
        out.push((x, y + 1));
    }
    if y > 0 {
        out.push((x, y - 1));
    }
    out.into_iter()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::*;

    #[test]
    fn each_province_is_measured_on_its_own_ground() {
        let raster = draw(&["aabb", "aabb"]);
        let relief = province_relief(&raster, &ground(raster.grid, |x, _| if x < 2 { 100 } else { 3000 }));
        assert_eq!((relief[&1].mean_m, relief[&2].mean_m), (100.0, 3000.0));
        assert_eq!((relief[&1].highland_share, relief[&2].highland_share), (0.0, 1.0));
    }

    #[test]
    fn the_sea_belongs_to_the_nearer_shore() {
        let raster = draw(&["a......b....", "a......b...."]);
        let shelf = |depth| coastal_waters(&raster, &ground(raster.grid, move |_, _| depth));
        let shallow = shelf(-50);
        assert!(shallow[&1].shelf_km2 > 0.0 && shallow[&2].shelf_km2 > 0.0);
        let sea: f64 = (0..2).map(|y| raster.grid.pixel_area_km2(y) * 10.0).sum();
        let claimed = shallow[&1].shelf_km2 + shallow[&2].shelf_km2;
        assert!((claimed / sea - 1.0).abs() < 1e-9, "all of it, and none of it twice");
        assert_eq!(shelf(-4000)[&1].shelf_km2, 0.0, "the deep is not shelf");
        assert_eq!(shelf(-4000)[&1].mean_depth_m, -4000.0);
    }

    #[test]
    fn a_landlocked_province_has_no_sea() {
        let raster = draw(&[".aaa.", ".aba.", ".aaa."]);
        let waters = coastal_waters(&raster, &ground(raster.grid, |_, _| -50));
        assert!(waters.contains_key(&1) && !waters.contains_key(&2));
    }
}
