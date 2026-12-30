//! Deriving the adjacency graph and per-province geometry from the raster.
//!
//! Two provinces are neighbours exactly when their pixels share an edge, and
//! the length of that shared edge is the length of their border. That gives
//! adjacency a weight rather than a yes/no: the Rhine frontier and a single
//! Alpine pass stop being the same kind of connection, which is the difference
//! between an army front and a smuggling route.

use crate::features::{self, Features};
use crate::raster::{ProvinceRaster, UNASSIGNED};
use crate::seeds::Seeds;
use anyhow::{bail, Context, Result};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

/// Every pair of provinces whose pixels touch, and what lies along the join.
pub type Borders = BTreeMap<(u16, u16), Border>;

/// One shared frontier, measured off the raster.
#[derive(Debug, Default, Clone)]
pub struct Border {
    /// Total shared edge length in kilometres.
    pub km: f64,
    /// Of that, how much runs along a river.
    pub river_km: f64,
    /// How much runs through a mountain range.
    pub mountain_km: f64,
    /// How much runs through desert.
    pub desert_km: f64,
    /// Elevation sampled at every point along the frontier, in metres, so the
    /// shape of the ground can be read afterwards rather than guessed at.
    pub profile: Vec<(i16, f64)>,
    /// Named crossings supplied by hand, with surveyed heights. A frontier can
    /// have several — the Alps between Switzerland and Milan carry both the St
    /// Gotthard and the Simplon, and which one an army takes is a decision.
    pub passes: Vec<(String, i16)>,
}

/// How a frontier reads once its elevation profile has been measured.
#[derive(Debug, Clone, Copy, Default)]
pub struct Traverse {
    /// The lowest point along the frontier: its easiest crossing.
    pub saddle_m: i16,
    pub mean_m: i16,
    /// Share of the frontier lying within `EASY_GROUND_M` of its easiest
    /// tenth.
    ///
    /// This is the useful number, and it is a measure of *width* rather than
    /// height: how much of the frontier is as good as the best of it. A
    /// frontier across the Beauce is level throughout, so an army can cross on
    /// any bearing. A frontier along the Alps has a saddle or two and walls
    /// between them — the crossings exist, but an army has to file over them.
    ///
    /// The reference is the tenth percentile rather than the outright lowest
    /// point, because a frontier that touches the sea at one end has a minimum
    /// of zero, and measuring against that would call a perfectly level
    /// plateau impassable. What makes ground hard to cross is a wall, not
    /// altitude: Tibet is high and level, and the Balkans are low and broken.
    pub passability: f32,
}

/// How much higher than the easy ground can be and still be walkable. Roughly
/// the difference between a pass and the shoulders either side of it.
const EASY_GROUND_M: i16 = 300;

/// Where to take "the easy part of this frontier" from, as a share of length.
const EASY_PERCENTILE: f64 = 0.10;

impl Border {
    /// Read the shape of the ground along the frontier.
    pub fn traverse(&self) -> Traverse {
        if self.profile.is_empty() || self.km <= 0.0 {
            return Traverse { passability: 1.0, ..Traverse::default() };
        }
        let total: f64 = self.profile.iter().map(|&(_, km)| km).sum();
        if total <= 0.0 {
            return Traverse { passability: 1.0, ..Traverse::default() };
        }

        let saddle = self.profile.iter().map(|&(m, _)| m).min().unwrap_or(0);
        let weighted: f64 = self.profile.iter().map(|&(m, km)| m as f64 * km).sum();

        // Length-weighted low percentile: walk the profile from the bottom up
        // until a tenth of the frontier is behind us.
        let mut sorted = self.profile.clone();
        sorted.sort_by_key(|&(m, _)| m);
        let mut run = 0.0;
        let mut reference = saddle;
        for &(m, km) in &sorted {
            run += km;
            if run >= total * EASY_PERCENTILE {
                reference = m;
                break;
            }
        }

        let ceiling = reference.saturating_add(EASY_GROUND_M);
        let easy: f64 = self
            .profile
            .iter()
            .filter(|&&(m, _)| m <= ceiling)
            .map(|&(_, km)| km)
            .sum();

        Traverse {
            saddle_m: saddle,
            mean_m: (weighted / total) as i16,
            passability: (easy / total) as f32,
        }
    }
}

/// What an army has to get across. The design data has wanted this since the
/// adjacency spreadsheet — it is now measured rather than asserted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Crossing {
    Open,
    River,
    Mountain,
    Desert,
}

impl Crossing {
    pub fn as_str(self) -> &'static str {
        match self {
            Crossing::Open => "open",
            Crossing::River => "river",
            Crossing::Mountain => "mountain",
            Crossing::Desert => "desert",
        }
    }
}

impl Border {
    /// Classify the frontier by whatever dominates it.
    ///
    /// Rivers win ties. A frontier that runs along a river for a quarter of
    /// its length is a river frontier in every way that matters to an army,
    /// even where the ground either side is unremarkable — the crossings are
    /// what the campaign turns on.
    pub fn crossing(&self) -> Crossing {
        if self.km <= 0.0 {
            return Crossing::Open;
        }
        let share = |part: f64| part / self.km;
        if share(self.river_km) >= 0.25 {
            Crossing::River
        } else if share(self.mountain_km) >= 0.35 {
            Crossing::Mountain
        } else if share(self.desert_km) >= 0.50 {
            Crossing::Desert
        } else {
            Crossing::Open
        }
    }
}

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
pub fn derive(
    raster: &ProvinceRaster,
    features: &Features,
    elevation: Option<&crate::elevation::ElevationGrid>,
) -> (Borders, BTreeMap<u16, ProvinceGeometry>) {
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
            let index = grid.index(x, y);
            let metres = elevation.and_then(|e| e.at(lat, lon));
            let east_x = if x + 1 == grid.width { 0 } else { x + 1 };
            let east_index = grid.index(east_x, y);
            let east = raster.cells[east_index];
            note(&mut borders, here, east, pixel_height_km, features, index, east_index, metres);
            if east == UNASSIGNED {
                entry.edge_pixels += 1;
            }

            // South neighbour.
            if y + 1 < grid.height {
                let south_index = grid.index(x, y + 1);
                let south = raster.cells[south_index];
                note(&mut borders, here, south, pixel_width_km, features, index, south_index, metres);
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

#[allow(clippy::too_many_arguments)]
fn note(
    borders: &mut Borders,
    a: u16,
    b: u16,
    length_km: f64,
    features: &Features,
    index_a: usize,
    index_b: usize,
    metres: Option<i16>,
) {
    if a == b || a == UNASSIGNED || b == UNASSIGNED {
        return;
    }
    let key = if a < b { (a, b) } else { (b, a) };
    let border = borders.entry(key).or_default();
    border.km += length_km;

    // A river need only be on one side: the watercourse is a single line of
    // pixels and the frontier sits against it, not on both banks at once.
    if features.has(index_a, features::RIVER) || features.has(index_b, features::RIVER) {
        border.river_km += length_km;
    }
    // Range and desert must be on both sides, or the mere edge of the Sahara
    // would make every border touching it a desert crossing.
    if features.has(index_a, features::MOUNTAIN) && features.has(index_b, features::MOUNTAIN) {
        border.mountain_km += length_km;
    }
    if features.has(index_a, features::DESERT) && features.has(index_b, features::DESERT) {
        border.desert_km += length_km;
    }
    if let Some(m) = metres {
        border.profile.push((m, length_km));
    }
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
         # that shared border, cosine-corrected for latitude.\n\
         #\n\
         # `crossing` is what an army has to get over, read off the physical\n\
         # feature layers along the frontier: open, river, mountain or desert.\n\
         #\n\
         # To change a border, paint the raster and regenerate — edits here are\n\
         # overwritten. To add or remove one, use border_overrides.toml.\n\n",
    );

    let mut written = 0;
    for (&(a, b), border) in borders {
        if border.km < min_km {
            continue;
        }
        let (Some(a_id), Some(b_id)) = (id_of(seeds, a), id_of(seeds, b)) else {
            continue;
        };
        writeln!(out, "[[borders]]").unwrap();
        writeln!(out, "a = \"{a_id}\"").unwrap();
        writeln!(out, "b = \"{b_id}\"").unwrap();
        let t = border.traverse();
        writeln!(out, "km = {:.1}", border.km).unwrap();
        writeln!(out, "crossing = \"{}\"", border.crossing().as_str()).unwrap();
        writeln!(out, "saddle_m = {}", t.saddle_m).unwrap();
        writeln!(out, "mean_m = {}", t.mean_m).unwrap();
        writeln!(out, "passability = {:.3}", t.passability).unwrap();
        if !border.passes.is_empty() {
            let listed: Vec<String> = border
                .passes
                .iter()
                .map(|(n, m)| format!("{{ name = \"{n}\", metres = {m} }}"))
                .collect();
            writeln!(out, "passes = [{}]", listed.join(", ")).unwrap();
        }
        out.push('\n');
        written += 1;
    }

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, out).with_context(|| format!("writing {}", path.display()))?;
    Ok(written)
}

/// Write per-province geometry: area, centroid, extent, coastline pixels.
#[allow(clippy::too_many_arguments)]
pub fn write_geometry(
    path: &Path,
    geometry: &BTreeMap<u16, ProvinceGeometry>,
    relief: &BTreeMap<u16, crate::elevation::ProvinceRelief>,
    waters: &BTreeMap<u16, crate::elevation::CoastalWaters>,
    seeds: &Seeds,
) -> Result<()> {
    let mut out = String::new();
    out.push_str(
        "# Per-province geometry — DERIVED, do not hand-edit.\n\
         #\n\
         # Measured off data/map/provinces.png. Areas are cosine-corrected, so\n\
         # they are true ground areas rather than pixel counts. Centroids are\n\
         # averaged as vectors on the sphere and are safe across the\n\
         # antimeridian.\n\
         #\n\
         # Relief comes from the ETOPO2 elevation grid, sampled at its own two\n\
         # arc-minute resolution rather than the province raster's, so a small\n\
         # province is not measured off a handful of pixels. `ruggedness_m` is\n\
         # the standard deviation of elevation, and is the figure that actually\n\
         # says how hard ground is to cross: Tibet is high and level, the\n\
         # Balkans are low and broken.\n\
         #\n\
         # `shelf_km2` is nearby sea shallower than 200 m — the continental\n\
         # shelf, and so where the fishing is.\n\n",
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
        writeln!(out, "edge_pixels = {}", g.edge_pixels).unwrap();
        if let Some(r) = relief.get(&(seed.index as u16 + 1)) {
            writeln!(out, "elevation_mean_m = {:.0}", r.mean_m).unwrap();
            writeln!(out, "elevation_max_m = {}", r.max_m).unwrap();
            writeln!(out, "elevation_min_m = {}", r.min_m).unwrap();
            writeln!(out, "ruggedness_m = {:.0}", r.ruggedness_m).unwrap();
            writeln!(out, "highland_share = {:.3}", r.highland_share).unwrap();
        }
        if let Some(w) = waters.get(&(seed.index as u16 + 1)) {
            writeln!(out, "offshore_depth_m = {:.0}", w.mean_depth_m).unwrap();
            writeln!(out, "shelf_km2 = {:.0}", w.shelf_km2).unwrap();
        }
        out.push('\n');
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
            borders.insert(k, Border { km: o.km, ..Border::default() });
            log.push(format!("added {} | {} ({:.0} km) — {}", o.a, o.b, o.km, o.why));
        }
        Ok(log)
    }
}

/// Surveyed names and heights for crossings the elevation grid cannot resolve.
#[derive(Debug, Default, serde::Deserialize)]
pub struct Passes {
    #[serde(default)]
    pub pass: Vec<NamedPass>,
}

#[derive(Debug, serde::Deserialize)]
pub struct NamedPass {
    pub name: String,
    pub a: String,
    pub b: String,
    /// Surveyed height in metres.
    pub metres: i16,
}

impl Passes {
    pub fn load(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Passes::default());
        }
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("reading {}", path.display()))?;
        toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))
    }

    /// Attach names to the borders they cross.
    ///
    /// A pass naming a frontier that does not exist is a hard error. It means
    /// either the two provinces stopped touching or the names are wrong, and
    /// both are worth knowing about — a silently dropped pass is a road that
    /// vanishes from the map without anyone noticing.
    pub fn apply(&self, borders: &mut Borders, seeds: &Seeds) -> Result<usize> {
        let index: BTreeMap<&str, u16> = seeds
            .list
            .iter()
            .map(|s| (s.id.as_str(), s.index as u16 + 1))
            .collect();
        let mut applied = 0;
        for pass in &self.pass {
            let a = *index
                .get(pass.a.as_str())
                .with_context(|| format!("pass '{}' names unknown province '{}'", pass.name, pass.a))?;
            let b = *index
                .get(pass.b.as_str())
                .with_context(|| format!("pass '{}' names unknown province '{}'", pass.name, pass.b))?;
            let key = if a < b { (a, b) } else { (b, a) };
            let Some(border) = borders.get_mut(&key) else {
                bail!(
                    "pass '{}' sits on the frontier {} | {}, but those provinces do                      not share a border on the map.",
                    pass.name,
                    pass.a,
                    pass.b
                );
            };
            border.passes.push((pass.name.clone(), pass.metres));
            applied += 1;
        }
        Ok(applied)
    }
}

fn id_of(seeds: &Seeds, raster_value: u16) -> Option<&str> {
    seeds
        .list
        .get(raster_value as usize - 1)
        .map(|s| s.id.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::*;

    fn touching(rows: &[&str]) -> Vec<(u16, u16)> {
        let raster = draw(rows);
        derive(&raster, &Features::empty(raster.grid), None).0.into_keys().collect()
    }

    #[test]
    fn provinces_are_neighbours_when_their_pixels_share_an_edge() {
        assert_eq!(touching(&["ab.c", "ab.c", "...."]), [(1, 2), (1, 3)], "c wraps round to a");
        assert_eq!(touching(&["a...", "b...", "...."]), [(1, 2)]);
        assert!(touching(&["a.b.", "a.b.", "...."]).is_empty(), "a strait is not a border");
    }

    #[test]
    fn corners_are_not_borders() {
        assert!(touching(&["a...", ".b..", "...."]).is_empty());
    }

    #[test]
    fn border_length_is_the_true_ground_length() {
        let raster = draw(&["ab..", "ab..", "ab.."]);
        let grid = raster.grid;
        let (borders, _) = derive(&raster, &Features::empty(grid), None);
        assert!((borders[&(1, 2)].km - 3.0 * grid.pixel_height_km()).abs() < 1e-6);

        let raster = draw(&["aa..", "bb..", "...."]);
        let (borders, _) = derive(&raster, &Features::empty(grid), None);
        assert!((borders[&(1, 2)].km - 2.0 * grid.pixel_width_km(0)).abs() < 1e-6);
    }

    #[test]
    fn geometry_counts_area_and_coast() {
        let raster = draw(&["....", ".aa.", "...."]);
        let (_, geometry) = derive(&raster, &Features::empty(raster.grid), None);
        let a = &geometry[&1];
        assert_eq!(a.pixels, 2);
        assert!((a.area_km2 - 2.0 * raster.grid.pixel_area_km2(1)).abs() < 1e-6);
        assert!(a.centroid_lat.abs() < 1e-6 && a.centroid_lon.abs() < 1e-6);
    }

    #[test]
    fn a_province_across_the_antimeridian_is_centred_there() {
        let raster = draw(&["........", "a......a", "........"]);
        let (_, geometry) = derive(&raster, &Features::empty(raster.grid), None);
        assert!(geometry[&1].centroid_lon.abs() > 179.0, "not Africa: {}", geometry[&1].centroid_lon);
    }

    fn border(km: f64, river: f64, mountain: f64, desert: f64) -> Border {
        Border { km, river_km: river, mountain_km: mountain, desert_km: desert, ..Border::default() }
    }

    #[test]
    fn a_frontier_is_what_dominates_it_and_rivers_win_ties() {
        assert_eq!(border(100.0, 0.0, 0.0, 0.0).crossing(), Crossing::Open);
        assert_eq!(border(100.0, 25.0, 90.0, 0.0).crossing(), Crossing::River);
        assert_eq!(border(100.0, 24.0, 35.0, 0.0).crossing(), Crossing::Mountain);
        assert_eq!(border(100.0, 0.0, 34.0, 50.0).crossing(), Crossing::Desert);
        assert_eq!(border(0.0, 0.0, 0.0, 0.0).crossing(), Crossing::Open);
    }

    #[test]
    fn a_plain_is_passable_everywhere_and_a_range_at_its_pass() {
        let along = |heights: &[i16]| {
            let profile = heights.iter().map(|&m| (m, 10.0)).collect();
            Border { km: heights.len() as f64 * 10.0, profile, ..Border::default() }.traverse()
        };
        assert_eq!(along(&[100; 10]).passability, 1.0);
        assert_eq!(along(&[4500; 10]).passability, 1.0, "high and level is still level");
        let alps = along(&[1400, 3000, 3100, 3000, 3200, 3000, 3100, 3000, 3000, 3000]);
        assert_eq!(alps.saddle_m, 1400);
        assert!((alps.passability - 0.1).abs() < 1e-6);
        assert_eq!(along(&[]).passability, 1.0, "nothing known, nothing in the way");
    }

    fn overrides(text: &str) -> Overrides {
        toml::from_str(text).unwrap()
    }

    #[test]
    fn overrides_add_and_remove_borders() {
        let s = seeds(&[("a", 0.0, 0.0), ("b", 0.0, 0.0), ("c", 0.0, 0.0)]);
        let mut borders = Borders::from([((1, 2), border(50.0, 0.0, 0.0, 0.0))]);
        let o = overrides(
            "[[remove]]\na = 'b'\nb = 'a'\nwhy = 'a strait'\n[[add]]\na = 'c'\nb = 'a'\nkm = 12.0\nwhy = 'a causeway'\n",
        );
        assert_eq!(o.apply(&mut borders, &s).unwrap().len(), 2);
        assert_eq!(borders.keys().collect::<Vec<_>>(), [&(1, 3)]);
        assert_eq!(borders[&(1, 3)].km, 12.0);
    }

    #[test]
    fn overrides_that_no_longer_apply_are_errors() {
        let s = seeds(&[("a", 0.0, 0.0), ("b", 0.0, 0.0), ("c", 0.0, 0.0)]);
        for (text, reason) in [
            ("[[remove]]\na = 'a'\nb = 'c'\nwhy = ''\n", "does not"),
            ("[[add]]\na = 'a'\nb = 'b'\nwhy = ''\n", "already"),
            ("[[remove]]\na = 'a'\nb = 'atlantis'\nwhy = ''\n", "unknown province 'atlantis'"),
        ] {
            let mut borders = Borders::from([((1, 2), border(50.0, 0.0, 0.0, 0.0))]);
            let error = overrides(text).apply(&mut borders, &s).unwrap_err().to_string();
            assert!(error.contains(reason), "{error}");
        }
    }

    #[test]
    fn a_pass_needs_a_frontier_to_sit_on() {
        let s = seeds(&[("tyrol", 0.0, 0.0), ("venice", 0.0, 0.0), ("wales", 0.0, 0.0)]);
        let mut borders = Borders::from([((1, 2), border(50.0, 0.0, 0.0, 0.0))]);
        let pass = |b: &str| Passes {
            pass: vec![NamedPass { name: "Brenner".into(), a: "tyrol".into(), b: b.into(), metres: 1370 }],
        };
        assert_eq!(pass("venice").apply(&mut borders, &s).unwrap(), 1);
        assert_eq!(borders[&(1, 2)].passes, [("Brenner".to_string(), 1370)]);
        assert!(pass("wales").apply(&mut borders, &s).is_err());
    }

    #[test]
    fn trivial_touches_are_left_out_of_the_written_graph() {
        let s = seeds(&[("a", 0.0, 0.0), ("b", 0.0, 0.0), ("c", 0.0, 0.0)]);
        let borders = Borders::from([
            ((1, 2), border(200.0, 100.0, 0.0, 0.0)),
            ((2, 3), border(3.0, 0.0, 0.0, 0.0)),
        ]);
        let path = temp_file("borders.toml", "");
        let written = write_adjacency(&path, &borders, &s, 8.0).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(written, 1);
        let parsed: toml::Value = toml::from_str(&text).expect("what is written can be read");
        assert_eq!(parsed["borders"][0]["b"].as_str(), Some("b"));
        assert_eq!(parsed["borders"][0]["crossing"].as_str(), Some("river"));
    }
}
