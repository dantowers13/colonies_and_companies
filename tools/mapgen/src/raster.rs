//! The province raster: scanline fill of the atoms, and PNG round-tripping.
//!
//! The raster is the authoritative definition of where provinces are. Deriving
//! adjacency from pixels rather than from polygon topology is the Empire: Total
//! War approach, and it is chosen for the same reason: a raster cannot have
//! slivers, gaps, unclosed rings or self-intersections. Two provinces are
//! neighbours exactly when their pixels touch, and there is no third answer.
//!
//! It is also directly paintable. Correcting a border is a brush stroke rather
//! than an edit to a coordinate list, which matters because the automated
//! assignment will never be perfect on every one of 291 provinces.

use crate::geo_util::Grid;
use crate::seeds::Seeds;
use anyhow::{bail, Context, Result};
use geo::Polygon;
use std::collections::BTreeMap;
use std::path::Path;

/// Sentinel for "no province here" — ocean, or land outside the campaign.
pub const UNASSIGNED: u16 = 0;

pub struct ProvinceRaster {
    pub grid: Grid,
    /// One cell per pixel: `UNASSIGNED`, or a province index + 1.
    pub cells: Vec<u16>,
}

impl ProvinceRaster {
    pub fn new(grid: Grid) -> Self {
        ProvinceRaster { grid, cells: vec![UNASSIGNED; grid.len()] }
    }

    pub fn save_png(&self, path: &Path) -> Result<()> {
        let mut img = image::RgbImage::new(self.grid.width, self.grid.height);
        for y in 0..self.grid.height {
            for x in 0..self.grid.width {
                let v = self.cells[self.grid.index(x, y)];
                let rgb = if v == UNASSIGNED {
                    [0, 0, 0]
                } else {
                    colour_for(v as usize - 1)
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

    /// Read a raster back, resolving colours through the province palette.
    ///
    /// This is what makes hand-editing a first-class workflow rather than a
    /// one-way export: paint the PNG, read it back here, re-derive adjacency.
    /// An unrecognised colour is an error — it almost always means a brush
    /// with anti-aliasing enabled, which would otherwise seed a phantom
    /// province along every stroke.
    pub fn load_png(path: &Path, seeds: &Seeds) -> Result<Self> {
        let img = image::open(path)
            .with_context(|| format!("reading {}", path.display()))?
            .to_rgb8();
        let grid = Grid::new(img.width(), img.height());

        let mut palette: BTreeMap<[u8; 3], u16> = BTreeMap::new();
        for seed in &seeds.list {
            palette.insert(colour_for(seed.index), seed.index as u16 + 1);
        }

        let mut cells = vec![UNASSIGNED; grid.len()];
        let mut unknown: BTreeMap<[u8; 3], u64> = BTreeMap::new();
        for (x, y, px) in img.enumerate_pixels() {
            let rgb = px.0;
            if rgb == [0, 0, 0] {
                continue;
            }
            match palette.get(&rgb) {
                Some(&v) => cells[grid.index(x, y)] = v,
                None => *unknown.entry(rgb).or_insert(0) += 1,
            }
        }

        if !unknown.is_empty() {
            let sample: Vec<String> = unknown
                .iter()
                .take(8)
                .map(|(c, n)| format!("#{:02X}{:02X}{:02X} ({n} px)", c[0], c[1], c[2]))
                .collect();
            bail!(
                "{} colour(s) in {} match no province — {}. \
                 Paint with a hard-edged brush and no anti-aliasing, and pick \
                 colours with the eyedropper.",
                unknown.len(),
                path.display(),
                sample.join(", ")
            );
        }

        Ok(ProvinceRaster { grid, cells })
    }
}

/// The palette. Multiplying by an odd constant modulo 2^24 is a bijection, so
/// every province gets a distinct colour and none of them can land on the
/// black reserved for ocean. Colours are spread across the space rather than
/// sequential so that neighbouring provinces are told apart at a glance.
pub fn colour_for(index: usize) -> [u8; 3] {
    let c = ((index as u32 + 1).wrapping_mul(0x9E_3779)) & 0x00FF_FFFF;
    [(c >> 16) as u8, (c >> 8) as u8, c as u8]
}

// ── Scanline fill ─────────────────────────────────────────────────────────────

struct Edge {
    r_min: f64,
    r_max: f64,
    /// Column where the edge sits at `r_min`.
    c_at_min: f64,
    /// Columns travelled per row.
    dc_dr: f64,
}

/// Even-odd scanline fill of a polygon, in raster pixel-centre space.
///
/// Interior rings go into the same edge list as the exterior: under the
/// even-odd rule that is all it takes for holes to punch through correctly,
/// with no separate hole-handling pass to get wrong.
pub fn fill_polygon(grid: Grid, polygon: &Polygon<f64>, mut write: impl FnMut(u32, u32)) {
    let mut edges: Vec<Edge> = Vec::new();
    let rings = std::iter::once(polygon.exterior()).chain(polygon.interiors());

    for ring in rings {
        let coords = &ring.0;
        for pair in coords.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let (r0, r1) = (grid.row_of(a.y), grid.row_of(b.y));
            if r0 == r1 {
                continue; // horizontal edges contribute no crossings
            }
            let (c0, c1) = (grid.col_of(a.x), grid.col_of(b.x));
            let dc_dr = (c1 - c0) / (r1 - r0);
            let (r_min, r_max, c_at_min) = if r0 < r1 {
                (r0, r1, c0)
            } else {
                (r1, r0, c1)
            };
            edges.push(Edge { r_min, r_max, c_at_min, dc_dr });
        }
    }
    if edges.is_empty() {
        return;
    }

    let row_lo = edges.iter().fold(f64::MAX, |m, e| m.min(e.r_min)).ceil();
    let row_hi = edges.iter().fold(f64::MIN, |m, e| m.max(e.r_max)).floor();
    let row_lo = row_lo.max(0.0) as i64;
    let row_hi = row_hi.min(grid.height as f64 - 1.0) as i64;
    if row_hi < row_lo {
        return;
    }

    // Bucket each edge by the first row it can cross, so the sweep touches an
    // edge only while it is actually active. Without this a single 50,000-vertex
    // coastline would be rescanned for every row of its bounding box.
    let mut buckets: BTreeMap<i64, Vec<usize>> = BTreeMap::new();
    for (i, e) in edges.iter().enumerate() {
        let start = (e.r_min.ceil() as i64).max(row_lo);
        if start <= row_hi {
            buckets.entry(start).or_default().push(i);
        }
    }

    let mut active: Vec<usize> = Vec::new();
    let mut crossings: Vec<f64> = Vec::new();

    for row in row_lo..=row_hi {
        if let Some(entering) = buckets.remove(&row) {
            active.extend(entering);
        }
        let r = row as f64;
        active.retain(|&i| edges[i].r_max > r);
        if active.is_empty() {
            continue;
        }

        crossings.clear();
        for &i in &active {
            let e = &edges[i];
            crossings.push(e.c_at_min + (r - e.r_min) * e.dc_dr);
        }
        crossings.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

        for span in crossings.chunks_exact(2) {
            let x_start = span[0].ceil().max(0.0) as i64;
            let x_end = span[1].floor().min(grid.width as f64 - 1.0) as i64;
            for x in x_start..=x_end {
                write(x as u32, row as u32);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::*;

    use std::collections::BTreeSet;

    #[test]
    fn every_province_gets_its_own_colour_and_none_is_sea() {
        let colours: BTreeSet<[u8; 3]> = (0..2000).map(colour_for).collect();
        assert_eq!(colours.len(), 2000);
        assert!(!colours.contains(&[0, 0, 0]));
    }

    fn filled(polygon: &Polygon<f64>) -> Vec<String> {
        let mut raster = ProvinceRaster::new(Grid::new(12, 6)); // 30° pixels
        let grid = raster.grid;
        fill_polygon(grid, polygon, |x, y| raster.cells[grid.index(x, y)] = 1);
        sketch(&raster)
    }

    #[test]
    fn a_rectangle_fills_exactly_the_pixels_it_covers() {
        assert_eq!(
            filled(&rectangle(-60.0, 0.0, 60.0, 60.0)),
            ["............", "....aaaa....", "....aaaa....", "............", "............", "............"]
        );
    }

    #[test]
    fn holes_punch_through() {
        let outer = rectangle(-90.0, -60.0, 90.0, 60.0).exterior().clone();
        let hole = rectangle(-30.0, -30.0, 30.0, 30.0).exterior().clone();
        let rows = filled(&Polygon::new(outer, vec![hole]));
        assert_eq!(rows[1], "...aaaaaa...");
        assert_eq!(rows[2], "...aa..aa...");
    }

    #[test]
    fn shapes_off_the_edge_or_without_area_are_harmless() {
        assert!(filled(&rectangle(170.0, 80.0, 400.0, 200.0)).iter().all(|r| r.len() == 12));
        assert!(filled(&rectangle(0.0, 10.0, 90.0, 10.0)).iter().all(|r| !r.contains('a')));
    }

    #[test]
    fn a_painted_map_reads_back_as_it_was() {
        let raster = draw(&["..aab", ".aabb", "...b."]);
        let path = temp_file("roundtrip.png", "");
        raster.save_png(&path).unwrap();
        let loaded = ProvinceRaster::load_png(&path, &seeds(&[("a", 0.0, 0.0), ("b", 0.0, 0.0)])).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(sketch(&loaded), sketch(&raster));
    }

    #[test]
    fn a_stray_colour_is_refused() {
        let path = temp_file("stray.png", "");
        draw(&["ab"]).save_png(&path).unwrap();
        let error = ProvinceRaster::load_png(&path, &seeds(&[("a", 0.0, 0.0)])).err().unwrap().to_string();
        std::fs::remove_file(&path).unwrap();
        assert!(error.contains("match no province") && error.contains("anti-aliasing"), "{error}");
    }
}
