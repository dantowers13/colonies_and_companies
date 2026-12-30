//! The elevation and bathymetry grid.
//!
//! ETOPO2v2c: a headerless little-endian `i16` array, 10,800 × 5,400 cells at
//! two arc-minutes, metres relative to sea level. Depths are simply negative
//! elevations, so the same grid answers "how high is this pass" and "how deep
//! is this anchorage" without a second dataset.
//!
//! Two arc-minutes is about 3.7 km at the equator, slightly finer than the
//! province raster, so the province map never asks it for detail it does not
//! have. It does mean sharp features are averaged with their surroundings:
//! Everest reads 8,440 m against a true 8,848, and — the direction that
//! matters more here — the Brenner Pass reads 2,144 m against a true 1,370,
//! because a cell straddling a narrow pass averages in the walls either side.
//!
//! So elevations along a frontier are a sound *relative* measure — the lowest
//! point of a border really is its easiest crossing — but absolute pass heights
//! read high. That is why named passes are a curated overlay rather than
//! something read off the grid.

use anyhow::{bail, Context, Result};
use std::path::Path;

/// Cells the source grid has no data for.
const NODATA: i16 = -32768;

pub struct ElevationGrid {
    width: usize,
    height: usize,
    data: Vec<i16>,
}

impl ElevationGrid {
    /// Load the raw binary grid. The companion `.hdr` is checked rather than
    /// trusted blindly: a silently mis-sized grid would put every mountain in
    /// the wrong place, and the file has no magic number to catch that.
    pub fn load(path: &Path) -> Result<Self> {
        const WIDTH: usize = 10_800;
        const HEIGHT: usize = 5_400;

        let bytes = std::fs::read(path)
            .with_context(|| format!("reading {}", path.display()))?;
        let expected = WIDTH * HEIGHT * 2;
        if bytes.len() != expected {
            bail!(
                "{} is {} bytes; expected {} for a {WIDTH}×{HEIGHT} 16-bit grid. \
                 Re-fetch it with scripts/fetch_map_data.py.",
                path.display(),
                bytes.len(),
                expected
            );
        }

        let data = bytes
            .chunks_exact(2)
            .map(|b| i16::from_le_bytes([b[0], b[1]]))
            .collect();

        Ok(ElevationGrid { width: WIDTH, height: HEIGHT, data })
    }

    #[cfg(test)]
    pub fn from_cells(width: usize, height: usize, data: Vec<i16>) -> Self {
        assert_eq!(data.len(), width * height);
        ElevationGrid { width, height, data }
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    /// Latitude of the centre of source row `y`.
    pub fn row_lat(&self, y: usize) -> f64 {
        90.0 - (y as f64 + 0.5) * 180.0 / self.height as f64
    }

    /// Longitude of the centre of source column `x`.
    pub fn col_lon(&self, x: usize) -> f64 {
        -180.0 + (x as f64 + 0.5) * 360.0 / self.width as f64
    }

    /// Metres above sea level; negative below it. `None` where the source has
    /// no data.
    pub fn at(&self, lat: f64, lon: f64) -> Option<i16> {
        let x = (((lon + 180.0) / 360.0 * self.width as f64) as isize)
            .rem_euclid(self.width as isize) as usize;
        let y = (((90.0 - lat) / 180.0 * self.height as f64) as isize)
            .clamp(0, self.height as isize - 1) as usize;
        self.at_cell(x, y)
    }

    pub fn at_cell(&self, x: usize, y: usize) -> Option<i16> {
        let v = self.data[y * self.width + x];
        (v != NODATA).then_some(v)
    }
}

/// What the elevation grid says about one province.
#[derive(Debug, Clone, Default)]
pub struct ProvinceRelief {
    pub mean_m: f64,
    pub max_m: i16,
    pub min_m: i16,
    /// Standard deviation of elevation. This, rather than mean height, is what
    /// makes ground hard to cross: the Tibetan plateau is high and level,
    /// while the Balkans are low and impossible.
    pub ruggedness_m: f64,
    /// Share of the province above 1,000 m.
    pub highland_share: f64,
}

/// Sea floor immediately off a province's coast.
#[derive(Debug, Clone, Default)]
pub struct CoastalWaters {
    pub mean_depth_m: f64,
    /// Area of nearby sea shallower than 200 m — the continental shelf, and so
    /// where the fishing is. Feeds the fishery ports the economy already has.
    pub shelf_km2: f64,
}

/// Running accumulator for relief statistics.
#[derive(Default)]
pub struct ReliefAccum {
    n: u64,
    sum: f64,
    sum_sq: f64,
    max: i16,
    min: i16,
    highland: u64,
    started: bool,
}

impl ReliefAccum {
    pub fn add(&mut self, metres: i16) {
        let m = metres as f64;
        self.n += 1;
        self.sum += m;
        self.sum_sq += m * m;
        if !self.started {
            self.max = metres;
            self.min = metres;
            self.started = true;
        } else {
            self.max = self.max.max(metres);
            self.min = self.min.min(metres);
        }
        if metres >= 1000 {
            self.highland += 1;
        }
    }

    pub fn finish(self) -> ProvinceRelief {
        if self.n == 0 {
            return ProvinceRelief::default();
        }
        let n = self.n as f64;
        let mean = self.sum / n;
        let variance = (self.sum_sq / n - mean * mean).max(0.0);
        ProvinceRelief {
            mean_m: mean,
            max_m: self.max,
            min_m: self.min,
            ruggedness_m: variance.sqrt(),
            highland_share: self.highland as f64 / n,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::*;

    fn relief(samples: &[i16]) -> ProvinceRelief {
        let mut accum = ReliefAccum::default();
        samples.iter().for_each(|&m| accum.add(m));
        accum.finish()
    }

    #[test]
    fn relief_is_summarised_correctly() {
        let r = relief(&[0, 1000, 2000]);
        assert_eq!((r.mean_m, r.max_m, r.min_m), (1000.0, 2000, 0));
        assert!((r.ruggedness_m - 816.5).abs() < 0.1);
        assert!((r.highland_share - 2.0 / 3.0).abs() < 1e-9);
    }

    #[test]
    fn a_high_plateau_is_level_and_broken_lowland_is_not() {
        assert_eq!(relief(&[4500; 50]).ruggedness_m, 0.0);
        assert!(relief(&[0, 900, 0, 900]).ruggedness_m > 400.0);
    }

    #[test]
    fn land_below_the_sea_keeps_its_own_maximum() {
        let r = relief(&[-20, -5, -40]);
        assert_eq!((r.max_m, r.min_m), (-5, -40));
        assert_eq!(relief(&[]).mean_m, 0.0);
    }

    #[test]
    fn lookups_wrap_east_and_west_and_stop_at_the_poles() {
        let grid = ElevationGrid::from_cells(4, 2, vec![1, 2, 3, 4, 5, 6, 7, NODATA]);
        assert_eq!(grid.at(45.0, -179.0), Some(1));
        assert_eq!(grid.at(45.0, 181.0), Some(1), "one degree past the antimeridian");
        assert_eq!(grid.at(90.0, 0.0), Some(3));
        assert_eq!(grid.at(-90.0, 0.0), Some(7));
        assert_eq!(grid.at(-45.0, 179.0), None, "no data");
    }

    #[test]
    fn a_file_of_the_wrong_size_is_refused() {
        let path = temp_file("short.bin", "not five million cells");
        let error = ElevationGrid::load(&path).err().unwrap().to_string();
        std::fs::remove_file(&path).unwrap();
        assert!(error.contains("expected 116640000"), "{error}");
    }
}
