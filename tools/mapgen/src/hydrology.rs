//! Rivers and lakes as things in their own right, rather than as marks on the
//! land.
//!
//! A river is not only a line provinces sit either side of. It is a route —
//! the Rhine, the Danube, the Mississippi, the Ganges and the Yangtze were the
//! cheapest way to move goods inland in the period, and the reach of a colonial
//! power up a river is very often the whole story of its interior. So a river
//! is recorded as an ordered chain of provinces from source to mouth, with a
//! mark at the point where boats stop.
//!
//! A lake likewise has a shore, and provinces on the same shore are connected
//! by it even where no land border joins them.

use crate::elevation::ElevationGrid;
use crate::features::Features;
use crate::geo_util::{great_circle_km, Grid};
use crate::raster::{ProvinceRaster, UNASSIGNED};
use std::collections::{BTreeMap, BTreeSet};

/// Boats stop where the water starts falling. Without discharge or gradient
/// data this height stands in for the fall line, which is crude but has the
/// right shape: the Rhine is navigable to Basel, the Amazon almost to the
/// Andes, and no river is navigable over a mountain.
const NAVIGABLE_CEILING_M: i16 = 200;

/// Below this a "river" is a stream that happens to be named, and listing it
/// as a route would suggest a barge could use it.
const MIN_RIVER_KM: f64 = 200.0;

pub struct River {
    pub name: String,
    pub length_km: f64,
    /// Provinces the river runs through, ordered source to mouth.
    pub provinces: Vec<u16>,
    /// How many of those, counting back from the mouth, a boat can reach.
    pub navigable_provinces: usize,
    pub mouth: Option<u16>,
    pub source_m: i16,
}

pub struct Lake {
    pub name: String,
    pub area_km2: f64,
    pub surface_m: i16,
    /// Provinces on its shore. Two of them are connected by the lake whether
    /// or not they share a land border.
    pub shore: Vec<u16>,
}

/// Trace every river through the province raster.
pub fn rivers(
    raster: &ProvinceRaster,
    features: &Features,
    elevation: Option<&ElevationGrid>,
) -> Vec<River> {
    let grid = raster.grid;
    // Natural Earth splits a long river into many features sharing a name.
    let mut by_name: BTreeMap<&str, Vec<&geo::LineString<f64>>> = BTreeMap::new();
    for river in &features.rivers {
        if river.name.is_empty() {
            continue;
        }
        by_name.entry(river.name.as_str()).or_default().push(&river.line);
    }

    let mut out = Vec::new();
    for (name, lines) in by_name {
        // Elevation at which the river passes through each province, and how
        // much of its length lies there.
        let mut seen: BTreeMap<u16, (f64, f64, u64)> = BTreeMap::new();
        let mut length_km = 0.0;
        let mut source_m = i16::MIN;

        for line in &lines {
            for pair in line.0.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                if (a.x - b.x).abs() > 180.0 {
                    continue;
                }
                let seg = great_circle_km(a.y, a.x, b.y, b.x);
                length_km += seg;

                let province = province_at(raster, grid, a.y, a.x);
                if province == UNASSIGNED {
                    continue;
                }
                let metres = elevation.and_then(|e| e.at(a.y, a.x)).unwrap_or(0);
                source_m = source_m.max(metres);
                let entry = seen.entry(province).or_insert((0.0, 0.0, 0));
                entry.0 += metres as f64;
                entry.1 += seg;
                entry.2 += 1;
            }
        }

        if length_km < MIN_RIVER_KM || seen.is_empty() {
            continue;
        }

        // Order source to mouth by mean elevation. Water runs downhill, which
        // is a more dependable guide than the order the source data happens to
        // list its segments in.
        let mut chain: Vec<(u16, f64)> = seen
            .iter()
            .map(|(&p, &(sum, _, n))| (p, sum / n.max(1) as f64))
            .collect();
        chain.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

        let navigable_provinces = chain
            .iter()
            .filter(|&&(_, m)| m <= NAVIGABLE_CEILING_M as f64)
            .count();

        out.push(River {
            name: name.to_owned(),
            length_km,
            mouth: chain.last().map(|&(p, _)| p),
            provinces: chain.iter().map(|&(p, _)| p).collect(),
            navigable_provinces,
            source_m: if source_m == i16::MIN { 0 } else { source_m },
        });
    }

    out.sort_by(|a, b| b.length_km.partial_cmp(&a.length_km).unwrap());
    out
}

/// Measure every lake and find who is on its shore.
pub fn lakes(
    raster: &ProvinceRaster,
    features: &Features,
    elevation: Option<&ElevationGrid>,
) -> Vec<Lake> {
    let grid = raster.grid;
    let mut area: BTreeMap<u16, f64> = BTreeMap::new();
    let mut shore: BTreeMap<u16, BTreeSet<u16>> = BTreeMap::new();
    let mut height: BTreeMap<u16, (f64, u64)> = BTreeMap::new();

    for y in 0..grid.height {
        let lat = grid.row_lat(y);
        let pixel_area = grid.pixel_area_km2(y);
        for x in 0..grid.width {
            let index = grid.index(x, y);
            let lake = features.lake_of[index];
            if lake == 0 {
                continue;
            }
            *area.entry(lake).or_insert(0.0) += pixel_area;
            if let Some(m) = elevation.and_then(|e| e.at(lat, grid.col_lon(x))) {
                let e = height.entry(lake).or_insert((0.0, 0));
                e.0 += m as f64;
                e.1 += 1;
            }
            // Anything with land against it is on the shore.
            let east = if x + 1 == grid.width { 0 } else { x + 1 };
            let west = if x == 0 { grid.width - 1 } else { x - 1 };
            let mut candidates = vec![(east, y), (west, y)];
            if y + 1 < grid.height {
                candidates.push((x, y + 1));
            }
            if y > 0 {
                candidates.push((x, y - 1));
            }
            for (nx, ny) in candidates {
                let province = raster.cells[grid.index(nx, ny)];
                if province != UNASSIGNED {
                    shore.entry(lake).or_default().insert(province);
                }
            }
        }
    }

    let mut out = Vec::new();
    for (id, named) in features.lakes.iter().enumerate() {
        let key = id as u16 + 1;
        let Some(&area_km2) = area.get(&key) else { continue };
        let surface_m = height
            .get(&key)
            .map(|&(sum, n)| (sum / n.max(1) as f64) as i16)
            .unwrap_or(0);
        out.push(Lake {
            name: named.name.clone(),
            area_km2,
            surface_m,
            shore: shore.get(&key).map(|s| s.iter().copied().collect()).unwrap_or_default(),
        });
    }

    out.sort_by(|a, b| b.area_km2.partial_cmp(&a.area_km2).unwrap());
    out
}

/// Which province covers a coordinate, if any.
fn province_at(raster: &ProvinceRaster, grid: Grid, lat: f64, lon: f64) -> u16 {
    let row = grid.row_of(lat).round();
    if row < 0.0 || row >= grid.height as f64 {
        return UNASSIGNED;
    }
    let col = grid.col_of(lon).round().rem_euclid(grid.width as f64) as u32;
    raster.cells[grid.index(col, row as u32)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::*;

    use crate::features::{NamedLake, NamedRiver, LAKE};
    use geo::LineString;

    /// `aaaabbbbcccc` across the equator: a in the west, c in the east.
    fn three_provinces() -> ProvinceRaster {
        draw(&["............", "............", "aaaabbbbcccc", "aaaabbbbcccc", "............", "............"])
    }

    fn river(raster: &ProvinceRaster, name: &str, course: &[(f64, f64)]) -> Features {
        let mut features = Features::empty(raster.grid);
        features.rivers.push(NamedRiver { name: name.into(), line: LineString::from(course.to_vec()) });
        features
    }

    const EASTWARD: [(f64, f64); 4] = [(-150.0, 10.0), (-15.0, 10.0), (15.0, 10.0), (135.0, 10.0)];

    #[test]
    fn a_river_runs_downhill_whichever_way_it_was_drawn() {
        let raster = three_provinces();
        // High in the east: the river, drawn eastward, flows west.
        let slope = ground(raster.grid, |x, _| x as i16 * 100);
        let found = rivers(&raster, &river(&raster, "Rhine", &EASTWARD), Some(&slope));
        assert_eq!(found[0].provinces, [2, 1], "source to mouth");
        assert_eq!(found[0].mouth, Some(1));
        assert_eq!(found[0].navigable_provinces, 1, "boats stop at 200 m");
    }

    #[test]
    fn streams_and_nameless_waters_are_not_routes() {
        let raster = three_provinces();
        let brook = river(&raster, "Brook", &[(0.0, 10.0), (0.5, 10.0)]);
        assert!(rivers(&raster, &brook, None).is_empty());
        assert!(rivers(&raster, &river(&raster, "", &EASTWARD), None).is_empty());
    }

    #[test]
    fn a_river_split_across_features_is_one_river() {
        let raster = three_provinces();
        let mut features = river(&raster, "Danube", &EASTWARD[..2]);
        features.rivers.extend(river(&raster, "Danube", &EASTWARD[2..]).rivers);
        assert_eq!(rivers(&raster, &features, None).len(), 1);
    }

    #[test]
    fn a_lake_knows_its_shore_and_size() {
        let raster = draw(&["......", "aa.bbc", "aa.bbc", "......"]);
        let mut features = Features::empty(raster.grid);
        features.lakes.push(NamedLake { name: "Superior".into() });
        for y in [1, 2] {
            let i = raster.grid.index(2, y);
            features.cells[i] |= LAKE;
            features.lake_of[i] = 1;
        }
        let found = lakes(&raster, &features, Some(&ground(raster.grid, |_, _| 183)));
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].name.as_str(), found[0].surface_m), ("Superior", 183));
        assert_eq!(found[0].shore, [1, 2], "c is not on it");
        let area: f64 = [1, 2].iter().map(|&y| raster.grid.pixel_area_km2(y)).sum();
        assert!((found[0].area_km2 - area).abs() < 1e-6);
    }
}
