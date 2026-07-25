//! Physical geography: lakes, rivers, mountain ranges, deserts, wetlands.
//!
//! These do two jobs, and the second is the more interesting one.
//!
//! They tell the map where water and high ground are. Lakes are cut out of the
//! land, so the Great Lakes separate Canada from the American colonies the way
//! they actually did, and Baikal is not a plain.
//!
//! They also steer the assignment flood. Where an administrative unit is
//! larger than the provinces around it the flood has nothing to snap to, and
//! its borders come out as geometric bisectors — smooth arcs through Siberia
//! and the Sahara that look exactly like what they are. Making the flood pay
//! to climb a range and pay to ford a river moves those borders onto the ridges
//! and rivers instead, which is where real frontiers went, and for the same
//! reason: that is where movement was expensive.
//!
//! Reservoirs are deliberately excluded. They are twentieth-century dams, and
//! there is no Lake Nasser in 1680.

use crate::geo_util::Grid;
use crate::raster::fill_polygon;
use anyhow::{bail, Context, Result};
use geo::{LineString, Polygon};
use std::path::Path;

pub const LAKE: u8 = 1 << 0;
pub const RIVER: u8 = 1 << 1;
pub const MOUNTAIN: u8 = 1 << 2;
pub const DESERT: u8 = 1 << 3;
pub const WETLAND: u8 = 1 << 4;

/// Natural Earth ranks features by the map scale at which they deserve to be
/// drawn, which doubles as a usable measure of significance. Including every
/// stream and pond would leave the flood unable to move at all.
pub const LAKE_MAX_SCALERANK: i64 = 3;
pub const RIVER_MAX_SCALERANK: i64 = 5;

#[derive(Default)]
pub struct FeatureStats {
    pub lakes: usize,
    pub rivers: usize,
    pub ranges: usize,
    pub deserts: usize,
    pub wetlands: usize,
    pub lake_pixels: u64,
    pub river_pixels: u64,
    pub mountain_pixels: u64,
}

/// A lake big enough to have a name and a shore.
pub struct NamedLake {
    pub name: String,
}

/// A river's course, kept after rasterising so its route through the provinces
/// can be traced.
pub struct NamedRiver {
    pub name: String,
    pub line: LineString<f64>,
}

pub struct Features {
    pub grid: Grid,
    /// Bit flags per pixel.
    pub cells: Vec<u8>,
    /// Which lake covers each pixel: 0 for none, otherwise an index into
    /// `lakes` plus one. Kept separate from the flags because a lake needs an
    /// identity — Lake Superior has a name, a shore and an area, and "water"
    /// does not.
    pub lake_of: Vec<u16>,
    pub lakes: Vec<NamedLake>,
    pub rivers: Vec<NamedRiver>,
}

impl Features {
    pub fn empty(grid: Grid) -> Self {
        Features {
            grid,
            cells: vec![0; grid.len()],
            lake_of: vec![0; grid.len()],
            lakes: Vec::new(),
            rivers: Vec::new(),
        }
    }

    #[inline]
    pub fn has(&self, index: usize, flag: u8) -> bool {
        self.cells[index] & flag != 0
    }

    /// Rasterise every physical layer found in `cache_dir`. Missing files are
    /// not an error — the map simply loses that layer's influence.
    pub fn load(cache_dir: &Path, grid: Grid) -> Result<(Self, FeatureStats)> {
        let mut features = Features::empty(grid);
        let mut stats = FeatureStats::default();

        let lakes = cache_dir.join("lakes.geojson");
        if lakes.exists() {
            let named = load_named_polygons(&lakes, |props| {
                // "Reservoir" is a dam, and dams are not 18th-century geography.
                let class = str_prop(props, "featurecla").unwrap_or_default();
                let natural = class == "Lake" || class == "Alkaline Lake";
                natural && int_prop(props, "scalerank").unwrap_or(99) <= LAKE_MAX_SCALERANK
            }, "name")?;
            for (name, polygons) in named {
                features.lakes.push(NamedLake { name });
                let id = features.lakes.len() as u16; // 0 means "no lake"
                for polygon in &polygons {
                    features.burn_lake(polygon, id);
                }
            }
            stats.lakes = features.lakes.len();
        }

        let rivers = cache_dir.join("rivers.geojson");
        if rivers.exists() {
            let named = load_named_lines(&rivers, |props| {
                int_prop(props, "scalerank").unwrap_or(99) <= RIVER_MAX_SCALERANK
            })?;
            for (name, line) in named {
                features.burn_line(&line, RIVER);
                features.rivers.push(NamedRiver { name, line });
            }
            stats.rivers = features.rivers.len();
        }

        let regions = cache_dir.join("regions.geojson");
        if regions.exists() {
            // Deltas count as wetland alongside the marshes proper: the Nile,
            // Ganges and Mississippi deltas are all provincial boundaries.
            let mut burn = |classes: &[&str], flag: u8| -> Result<usize> {
                let polygons = load_polygons(&regions, |props| {
                    str_prop(props, "FEATURECLA")
                        .is_some_and(|c| classes.contains(&c.as_str()))
                })?;
                for polygon in &polygons {
                    features.burn_polygon(polygon, flag);
                }
                Ok(polygons.len())
            };
            stats.ranges = burn(&["Range/mtn"], MOUNTAIN)?;
            stats.deserts = burn(&["Desert"], DESERT)?;
            stats.wetlands = burn(&["Wetlands", "Delta"], WETLAND)?;
        }

        for &cell in &features.cells {
            if cell & LAKE != 0 {
                stats.lake_pixels += 1;
            }
            if cell & RIVER != 0 {
                stats.river_pixels += 1;
            }
            if cell & MOUNTAIN != 0 {
                stats.mountain_pixels += 1;
            }
        }

        Ok((features, stats))
    }

    /// Burn a lake, recording both that the pixel is water and which lake it is.
    fn burn_lake(&mut self, polygon: &Polygon<f64>, id: u16) {
        if crate::assign::wraps_antimeridian(polygon) {
            return;
        }
        let grid = self.grid;
        let cells = &mut self.cells;
        let lake_of = &mut self.lake_of;
        fill_polygon(grid, polygon, |x, y| {
            let index = grid.index(x, y);
            cells[index] |= LAKE;
            lake_of[index] = id;
        });
    }

    fn burn_polygon(&mut self, polygon: &Polygon<f64>, flag: u8) {
        if crate::assign::wraps_antimeridian(polygon) {
            return;
        }
        let grid = self.grid;
        let cells = &mut self.cells;
        fill_polygon(grid, polygon, |x, y| cells[grid.index(x, y)] |= flag);
    }

    /// Draw a river as a one-pixel line. A river is a barrier to be crossed,
    /// not an area to be occupied, so it wants a line rather than a fill.
    fn burn_line(&mut self, line: &LineString<f64>, flag: u8) {
        let grid = self.grid;
        for pair in line.0.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            // A segment spanning half the globe is one crossing the
            // antimeridian, not a river.
            if (a.x - b.x).abs() > 180.0 {
                continue;
            }
            let (x0, y0) = (grid.col_of(a.x).round(), grid.row_of(a.y).round());
            let (x1, y1) = (grid.col_of(b.x).round(), grid.row_of(b.y).round());
            let steps = ((x1 - x0).abs().max((y1 - y0).abs())).ceil().max(1.0);
            for i in 0..=(steps as i64) {
                let t = i as f64 / steps;
                let x = (x0 + (x1 - x0) * t).round();
                let y = (y0 + (y1 - y0) * t).round();
                if y < 0.0 || y >= grid.height as f64 {
                    continue;
                }
                let x = (x as i64).rem_euclid(grid.width as i64) as u32;
                let index = grid.index(x, y as u32);
                self.cells[index] |= flag;
            }
        }
    }

    /// Write a human-readable rendering of the feature layers, for checking
    /// that rivers and ranges landed where they should.
    pub fn save_png(&self, path: &Path) -> Result<()> {
        let mut img = image::RgbImage::new(self.grid.width, self.grid.height);
        for y in 0..self.grid.height {
            for x in 0..self.grid.width {
                let c = self.cells[self.grid.index(x, y)];
                // Later layers paint over earlier ones, so the most
                // navigationally decisive feature is the one shown.
                let rgb = if c & LAKE != 0 {
                    [40, 90, 200]
                } else if c & RIVER != 0 {
                    [90, 170, 235]
                } else if c & MOUNTAIN != 0 {
                    [140, 110, 85]
                } else if c & WETLAND != 0 {
                    [70, 140, 110]
                } else if c & DESERT != 0 {
                    [220, 200, 130]
                } else {
                    [0, 0, 0]
                };
                img.put_pixel(x, y, image::Rgb(rgb));
            }
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        img.save(path)
            .with_context(|| format!("writing {}", path.display()))?;
        Ok(())
    }
}

// ── GeoJSON helpers ───────────────────────────────────────────────────────────

type Props = geojson::JsonObject;

fn str_prop(props: &Props, key: &str) -> Option<String> {
    props.get(key)?.as_str().map(str::to_owned)
}

fn int_prop(props: &Props, key: &str) -> Option<i64> {
    let v = props.get(key)?;
    v.as_i64().or_else(|| v.as_f64().map(|f| f as i64))
}

fn collection(path: &Path) -> Result<geojson::FeatureCollection> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("reading {}", path.display()))?;
    let geojson: geojson::GeoJson = text
        .parse()
        .with_context(|| format!("parsing {} as GeoJSON", path.display()))?;
    match geojson {
        geojson::GeoJson::FeatureCollection(fc) => Ok(fc),
        _ => bail!("{} is not a GeoJSON FeatureCollection", path.display()),
    }
}

fn load_polygons(path: &Path, keep: impl Fn(&Props) -> bool) -> Result<Vec<Polygon<f64>>> {
    let mut out = Vec::new();
    for feature in collection(path)?.features {
        let Some(props) = feature.properties.as_ref() else { continue };
        if !keep(props) {
            continue;
        }
        let Some(raw) = feature.geometry else { continue };
        let Ok(geometry) = geo::Geometry::<f64>::try_from(raw) else { continue };
        match geometry {
            geo::Geometry::Polygon(p) => out.push(p),
            geo::Geometry::MultiPolygon(mp) => out.extend(mp),
            _ => {}
        }
    }
    Ok(out)
}

/// Load polygons grouped by name. Natural Earth splits a large lake across
/// several features, and they are one lake.
fn load_named_polygons(
    path: &Path,
    keep: impl Fn(&Props) -> bool,
    name_key: &str,
) -> Result<Vec<(String, Vec<Polygon<f64>>)>> {
    let mut grouped: std::collections::BTreeMap<String, Vec<Polygon<f64>>> =
        std::collections::BTreeMap::new();
    let mut unnamed = 0usize;
    for feature in collection(path)?.features {
        let Some(props) = feature.properties.as_ref() else { continue };
        if !keep(props) {
            continue;
        }
        let name = str_prop(props, name_key).unwrap_or_else(|| {
            unnamed += 1;
            format!("unnamed {unnamed}")
        });
        let Some(raw) = feature.geometry else { continue };
        let Ok(geometry) = geo::Geometry::<f64>::try_from(raw) else { continue };
        let entry = grouped.entry(name).or_default();
        match geometry {
            geo::Geometry::Polygon(p) => entry.push(p),
            geo::Geometry::MultiPolygon(mp) => entry.extend(mp),
            _ => {}
        }
    }
    Ok(grouped.into_iter().collect())
}

/// Load line strings, each tagged with its river's name.
fn load_named_lines(
    path: &Path,
    keep: impl Fn(&Props) -> bool,
) -> Result<Vec<(String, LineString<f64>)>> {
    let mut out = Vec::new();
    for feature in collection(path)?.features {
        let Some(props) = feature.properties.as_ref() else { continue };
        if !keep(props) {
            continue;
        }
        let name = str_prop(props, "name")
            .or_else(|| str_prop(props, "name_en"))
            .unwrap_or_default();
        let Some(raw) = feature.geometry else { continue };
        let Ok(geometry) = geo::Geometry::<f64>::try_from(raw) else { continue };
        match geometry {
            geo::Geometry::LineString(l) => out.push((name, l)),
            geo::Geometry::MultiLineString(ml) => {
                out.extend(ml.into_iter().map(|l| (name.clone(), l)))
            }
            _ => {}
        }
    }
    Ok(out)
}
