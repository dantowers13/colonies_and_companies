//! Presentable renders of the province raster.
//!
//! `provinces.png` is 8192×4096 of flat identifier colours: correct, and no use
//! at all for showing anyone. These are the same data drawn to be looked at —
//! scaled down, with the province boundaries picked out.
//!
//! Borders are found by asking whether every source pixel behind an output
//! pixel belongs to the same province. That is the right test at any scale: it
//! keeps a coastline one pixel wide however far the map is reduced, where
//! averaging the colours would smear neighbouring provinces into a third one
//! that does not exist.
//!
//! Regenerated with the rest of the map, so the picture in the README cannot
//! drift away from the thing it is a picture of.

use crate::raster::{colour_for, ProvinceRaster, UNASSIGNED};
use anyhow::{Context, Result};
use std::path::Path;

/// Sea, and land the campaign does not reach.
const OCEAN: [u8; 3] = [16, 24, 40];

/// How much of the province colour survives in its outline.
const BORDER_SHADE: f32 = 0.30;

/// A window on the world to draw.
pub struct View {
    pub file: &'static str,
    /// Degrees: west, east, south, north.
    pub bounds: [f64; 4],
    /// Output width in pixels; height follows from the aspect.
    pub width: u32,
}

/// The renders the documentation uses.
pub const VIEWS: &[View] = &[
    View { file: "world.png", bounds: [-180.0, 180.0, -58.0, 84.0], width: 2048 },
    // Europe is where the administrative snapping shows: these borders sit on
    // real county and department lines, and at this scale you can see it.
    View { file: "europe.png", bounds: [-11.0, 31.0, 35.0, 60.0], width: 1400 },
];

pub fn write_all(raster: &ProvinceRaster, dir: &Path) -> Result<usize> {
    std::fs::create_dir_all(dir)
        .with_context(|| format!("creating {}", dir.display()))?;
    for view in VIEWS {
        render(raster, &dir.join(view.file), view)?;
    }
    Ok(VIEWS.len())
}

fn render(raster: &ProvinceRaster, path: &Path, view: &View) -> Result<()> {
    let grid = raster.grid;
    let [west, east, south, north] = view.bounds;

    // The source window, in raster pixels.
    let x0 = grid.col_of(west).round().max(0.0) as u32;
    let x1 = (grid.col_of(east).round() as u32).min(grid.width - 1);
    let y0 = grid.row_of(north).round().max(0.0) as u32;
    let y1 = (grid.row_of(south).round() as u32).min(grid.height - 1);
    let (src_w, src_h) = ((x1 - x0).max(1), (y1 - y0).max(1));

    let width = view.width;
    let height = ((src_h as f64 / src_w as f64) * width as f64).round().max(1.0) as u32;
    let mut img = image::RgbImage::new(width, height);

    for oy in 0..height {
        // Source rows this output row stands for.
        let sy0 = y0 + (oy as u64 * src_h as u64 / height as u64) as u32;
        let sy1 = (y0 + ((oy + 1) as u64 * src_h as u64 / height as u64) as u32).max(sy0 + 1);

        for ox in 0..width {
            let sx0 = x0 + (ox as u64 * src_w as u64 / width as u64) as u32;
            let sx1 = (x0 + ((ox + 1) as u64 * src_w as u64 / width as u64) as u32).max(sx0 + 1);

            // The province at the centre decides the colour; any disagreement
            // among the pixels behind it means a boundary runs through here.
            let centre = raster.cells[grid.index(
                (sx0 + sx1) / 2,
                ((sy0 + sy1) / 2).min(grid.height - 1),
            )];
            let mut boundary = false;
            'scan: for sy in sy0..sy1.min(grid.height) {
                for sx in sx0..sx1.min(grid.width) {
                    if raster.cells[grid.index(sx, sy)] != centre {
                        boundary = true;
                        break 'scan;
                    }
                }
            }

            let rgb = if centre == UNASSIGNED {
                OCEAN
            } else {
                let base = colour_for(centre as usize - 1);
                if boundary {
                    // Shade the province's own colour rather than drawing a
                    // black line, so a border reads as an edge of something
                    // rather than as a crack in the map.
                    base.map(|c| (c as f32 * BORDER_SHADE) as u8)
                } else {
                    base
                }
            };
            img.put_pixel(ox, oy, image::Rgb(rgb));
        }
    }

    img.save(path)
        .with_context(|| format!("writing {}", path.display()))?;
    Ok(())
}
