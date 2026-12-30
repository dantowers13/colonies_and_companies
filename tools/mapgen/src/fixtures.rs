//! Hand-drawn maps small enough to check by eye.

use crate::elevation::ElevationGrid;
use crate::geo_util::Grid;
use crate::raster::{ProvinceRaster, UNASSIGNED};
use crate::seeds::{Seed, Seeds};
use std::path::PathBuf;

/// A raster from a picture: `.` is sea, `a` the first province, `b` the second.
pub fn draw(rows: &[&str]) -> ProvinceRaster {
    let grid = Grid::new(rows[0].len() as u32, rows.len() as u32);
    let mut raster = ProvinceRaster::new(grid);
    for (y, row) in rows.iter().enumerate() {
        for (x, c) in row.bytes().enumerate() {
            raster.cells[grid.index(x as u32, y as u32)] =
                if c == b'.' { UNASSIGNED } else { (c - b'a') as u16 + 1 };
        }
    }
    raster
}

/// The picture of a raster.
pub fn sketch(raster: &ProvinceRaster) -> Vec<String> {
    raster
        .cells
        .chunks(raster.grid.width as usize)
        .map(|row| {
            row.iter().map(|&v| if v == UNASSIGNED { '.' } else { (b'a' + v as u8 - 1) as char }).collect()
        })
        .collect()
}

/// Seeds in order: the first is province `a`.
pub fn seeds(list: &[(&str, f64, f64)]) -> Seeds {
    Seeds {
        list: list
            .iter()
            .enumerate()
            .map(|(index, &(id, lat, lon))| Seed {
                index,
                id: id.into(),
                lat,
                lon,
                anchors: vec![[lat, lon]],
            })
            .collect(),
    }
}

/// Ground of one height everywhere, except where `f(x, y)` says otherwise.
pub fn ground(grid: Grid, f: impl Fn(usize, usize) -> i16) -> ElevationGrid {
    let (w, h) = (grid.width as usize, grid.height as usize);
    ElevationGrid::from_cells(w, h, (0..w * h).map(|i| f(i % w, i / w)).collect())
}

/// A longitude/latitude rectangle.
pub fn rectangle(west: f64, south: f64, east: f64, north: f64) -> geo::Polygon<f64> {
    geo::Rect::new((west, south), (east, north)).to_polygon()
}

/// A file in the temporary directory, holding `text`.
pub fn temp_file(name: &str, text: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("mapgen-{}-{name}", std::process::id()));
    std::fs::write(&path, text).unwrap();
    path
}
