//! Deriving the adjacency graph and per-province geometry from the raster.
//!
//! Two provinces are neighbours exactly when their pixels share an edge, and
//! the length of that shared edge is the length of their border. That gives
//! adjacency a weight rather than a yes/no: the Rhine frontier and a single
//! Alpine pass stop being the same kind of connection, which is the difference
//! between an army front and a smuggling route.

use crate::raster::{ProvinceRaster, UNASSIGNED};
use crate::seeds::Seeds;
use anyhow::{bail, Context, Result};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

/// Shared-edge length between a pair of provinces, in kilometres.
pub type Borders = BTreeMap<(u16, u16), f64>;

/// Per-province facts the raster is the only source of.
pub struct ProvinceGeometry {
    pub area_km2: f64,
    pub pixels: u64,
    pub centroid_lat: f64,
    pub centroid_lon: f64,
    pub min_lat: f64,
    pub max_lat: f64,
    pub min_lon: f64,
    pub max_lon: f64,
    /// Pixels with at least one unassigned 4-neighbour: coastline, or an edge
    /// against land left off the map.
    pub edge_pixels: u64,
}

/// Walk the raster once, accumulating borders and per-province geometry.
///
/// Only the east and south neighbours are examined: every shared edge in the
/// grid is the east or south edge of exactly one pixel, so this visits each
/// border segment precisely once. Diagonal contact is deliberately not
/// adjacency — at a four-province corner it would invent two crossings that
/// nothing can actually march across.
pub fn derive(raster: &ProvinceRaster) -> (Borders, BTreeMap<u16, ProvinceGeometry>) {
    let grid = raster.grid;
    let mut borders: Borders = BTreeMap::new();
    let mut accum: BTreeMap<u16, Accum> = BTreeMap::new();

    let pixel_height_km = grid.pixel_height_km();

    for y in 0..grid.height {
        let lat = grid.row_lat(y);
        let pixel_width_km = grid.pixel_width_km(y);
        let pixel_area = grid.pixel_area_km2(y);

        for x in 0..grid.width {
            let here = raster.cells[grid.index(x, y)];
            if here == UNASSIGNED {
                continue;
            }
            let lon = grid.col_lon(x);

            let entry = accum.entry(here).or_default();
            entry.add(lat, lon, pixel_area);

            // East neighbour, wrapping at the antimeridian so a province on
            // one edge of the image still borders its true neighbour on the
            // other. Chukotka and Alaska are not on opposite sides of Earth.
            let east_x = if x + 1 == grid.width { 0 } else { x + 1 };
            let east = raster.cells[grid.index(east_x, y)];
            note(&mut borders, here, east, pixel_height_km);
            if east == UNASSIGNED {
                entry.edge_pixels += 1;
            }

            // South neighbour.
            if y + 1 < grid.height {
                let south = raster.cells[grid.index(x, y + 1)];
                note(&mut borders, here, south, pixel_width_km);
                if south == UNASSIGNED {
                    accum.entry(here).or_default().edge_pixels += 1;
                }
            }
        }
    }

    let geometry = accum
        .into_iter()
        .map(|(id, a)| (id, a.finish()))
        .collect();
    (borders, geometry)
}

fn note(borders: &mut Borders, a: u16, b: u16, length_km: f64) {
    if a == b || a == UNASSIGNED || b == UNASSIGNED {
        return;
    }
    let key = if a < b { (a, b) } else { (b, a) };
    *borders.entry(key).or_insert(0.0) += length_km;
}

#[derive(Default)]
struct Accum {
    area: f64,
    pixels: u64,
    edge_pixels: u64,
    // Centroid is accumulated as a 3-D vector on the unit sphere and projected
    // back at the end. Averaging raw longitudes would put the centre of a
    // province straddling the antimeridian somewhere over Africa.
    vec: [f64; 3],
    min_lat: f64,
    max_lat: f64,
    min_lon: f64,
    max_lon: f64,
    seen: bool,
}

impl Accum {
    fn add(&mut self, lat: f64, lon: f64, area: f64) {
        let v = crate::geo_util::unit_vector(lat, lon);
        for i in 0..3 {
            self.vec[i] += v[i] * area;
        }
        self.area += area;
        self.pixels += 1;
        if !self.seen {
            self.min_lat = lat;
            self.max_lat = lat;
            self.min_lon = lon;
            self.max_lon = lon;
            self.seen = true;
        } else {
            self.min_lat = self.min_lat.min(lat);
            self.max_lat = self.max_lat.max(lat);
            self.min_lon = self.min_lon.min(lon);
            self.max_lon = self.max_lon.max(lon);
        }
    }

    fn finish(self) -> ProvinceGeometry {
        let norm = (self.vec[0].powi(2) + self.vec[1].powi(2) + self.vec[2].powi(2)).sqrt();
        let (lat, lon) = if norm > 0.0 {
            let v = [self.vec[0] / norm, self.vec[1] / norm, self.vec[2] / norm];
            (v[2].asin().to_degrees(), v[1].atan2(v[0]).to_degrees())
        } else {
            (0.0, 0.0)
        };
        ProvinceGeometry {
            area_km2: self.area,
            pixels: self.pixels,
            centroid_lat: lat,
            centroid_lon: lon,
            min_lat: self.min_lat,
            max_lat: self.max_lat,
            min_lon: self.min_lon,
            max_lon: self.max_lon,
            edge_pixels: self.edge_pixels,
        }
    }
}

/// Write the adjacency graph the simulation loads.
///
/// Borders shorter than `min_km` are dropped. A one-pixel touch between two
/// provinces is usually a rasterising artefact at a corner rather than a real
/// frontier, and left in it would let armies cross where no road ever ran.
pub fn write_adjacency(
    path: &Path,
    borders: &Borders,
    seeds: &Seeds,
    min_km: f64,
) -> Result<usize> {
    let mut out = String::new();
    out.push_str(
        "# Province land adjacency — DERIVED, do not hand-edit.\n\
         #\n\
         # Regenerate with:  cargo run --release -p mapgen -- derive\n\
         #\n\
         # Produced by walking data/map/provinces.png and recording where two\n\
         # provinces' pixels share an edge. `km` is the true ground length of\n\
         # that shared border, cosine-corrected for latitude. To change a\n\
         # border, paint the raster and regenerate — edits here are overwritten.\n\n",
    );

    let mut written = 0;
    for (&(a, b), &km) in borders {
        if km < min_km {
            continue;
        }
        let (Some(a_id), Some(b_id)) = (id_of(seeds, a), id_of(seeds, b)) else {
            continue;
        };
        writeln!(out, "[[borders]]").unwrap();
        writeln!(out, "a = \"{a_id}\"").unwrap();
        writeln!(out, "b = \"{b_id}\"").unwrap();
        writeln!(out, "km = {km:.1}\n").unwrap();
        written += 1;
    }

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, out).with_context(|| format!("writing {}", path.display()))?;
    Ok(written)
}

/// Write per-province geometry: area, centroid, extent, coastline pixels.
pub fn write_geometry(
    path: &Path,
    geometry: &BTreeMap<u16, ProvinceGeometry>,
    seeds: &Seeds,
) -> Result<()> {
    let mut out = String::new();
    out.push_str(
        "# Per-province geometry — DERIVED, do not hand-edit.\n\
         #\n\
         # Measured off data/map/provinces.png. Areas are cosine-corrected, so\n\
         # they are true ground areas rather than pixel counts. Centroids are\n\
         # averaged as vectors on the sphere and are safe across the\n\
         # antimeridian.\n\n",
    );

    for seed in &seeds.list {
        let Some(g) = geometry.get(&(seed.index as u16 + 1)) else {
            continue;
        };
        writeln!(out, "[[province]]").unwrap();
        writeln!(out, "id = \"{}\"", seed.id).unwrap();
        writeln!(out, "area_km2 = {:.0}", g.area_km2).unwrap();
        writeln!(out, "pixels = {}", g.pixels).unwrap();
        writeln!(out, "centroid = [{:.4}, {:.4}]", g.centroid_lat, g.centroid_lon).unwrap();
        writeln!(
            out,
            "bounds = [{:.4}, {:.4}, {:.4}, {:.4}]  # min_lat, min_lon, max_lat, max_lon",
            g.min_lat, g.min_lon, g.max_lat, g.max_lon
        )
        .unwrap();
        writeln!(out, "edge_pixels = {}\n", g.edge_pixels).unwrap();
    }

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, out).with_context(|| format!("writing {}", path.display()))?;
    Ok(())
}

/// Hand corrections to the derived graph, from data/map/border_overrides.toml.
#[derive(Debug, Default, serde::Deserialize)]
pub struct Overrides {
    #[serde(default)]
    pub remove: Vec<Override>,
    #[serde(default)]
    pub add: Vec<Override>,
}

#[derive(Debug, serde::Deserialize)]
pub struct Override {
    pub a: String,
    pub b: String,
    /// Border length for an added edge; ignored on removals.
    #[serde(default)]
    pub km: f64,
    /// Why the raster is wrong here. Required — an unexplained override is
    /// indistinguishable from a mistake six months later.
    pub why: String,
}

impl Overrides {
    pub fn load(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Overrides::default());
        }
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("reading {}", path.display()))?;
        toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))
    }

    /// Apply to a derived border set. Returns a line per applied override, and
    /// errors on any entry that names an unknown province or a border that is
    /// not there — a stale override is a silent lie about the map.
    pub fn apply(&self, borders: &mut Borders, seeds: &Seeds) -> Result<Vec<String>> {
        let index: std::collections::BTreeMap<&str, u16> = seeds
            .list
            .iter()
            .map(|s| (s.id.as_str(), s.index as u16 + 1))
            .collect();
        let mut log = Vec::new();

        let key = |o: &Override| -> Result<(u16, u16)> {
            let a = *index
                .get(o.a.as_str())
                .with_context(|| format!("override names unknown province '{}'", o.a))?;
            let b = *index
                .get(o.b.as_str())
                .with_context(|| format!("override names unknown province '{}'", o.b))?;
            Ok(if a < b { (a, b) } else { (b, a) })
        };

        for o in &self.remove {
            let k = key(o)?;
            if borders.remove(&k).is_none() {
                bail!(
                    "override removes the border {} | {}, but the raster does not \
                     produce one. Delete the override, or check whether the map \
                     changed under it.",
                    o.a,
                    o.b
                );
            }
            log.push(format!("removed {} | {} — {}", o.a, o.b, o.why));
        }
        for o in &self.add {
            let k = key(o)?;
            if borders.contains_key(&k) {
                bail!(
                    "override adds the border {} | {}, but the raster already \
                     produces one.",
                    o.a,
                    o.b
                );
            }
            borders.insert(k, o.km);
            log.push(format!("added {} | {} ({:.0} km) — {}", o.a, o.b, o.km, o.why));
        }
        Ok(log)
    }
}

fn id_of(seeds: &Seeds, raster_value: u16) -> Option<&str> {
    seeds
        .list
        .get(raster_value as usize - 1)
        .map(|s| s.id.as_str())
}
