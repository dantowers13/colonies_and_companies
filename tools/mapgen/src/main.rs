//! mapgen — the offline map pipeline.
//!
//! Natural Earth admin-1 units are assigned to game provinces by nearest seed,
//! burned into an equirectangular raster, and the raster is then measured to
//! produce the adjacency graph and per-province geometry the simulation reads.
//!
//! Two commands, and the split between them is the point:
//!
//!   build   — rebuild the raster from the Natural Earth vectors and the seed
//!             points, then derive. Discards hand edits to the raster.
//!   derive  — re-measure the existing raster. Run this after painting a
//!             border correction; it never touches the raster itself.
//!
//! The simulation depends on neither. It reads the derived TOML, so a campaign
//! never opens an image and this crate stays out of the engine's dependency
//! tree entirely.

mod adjacency;
mod assign;
mod atoms;
mod elevation;
mod features;
mod hydrology;
mod geo_util;
mod preview;
mod raster;
mod relief;
mod seeds;
mod towns;
#[cfg(test)]
mod fixtures;

use anyhow::{bail, Context, Result};
use assign::AssignParams;
use clap::{Parser, Subcommand};
use geo_util::Grid;
use raster::ProvinceRaster;
use seeds::Seeds;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(name = "mapgen", about = "Province map pipeline for Colonies & Companies")]
struct Cli {
    /// Root of the game data directory.
    #[arg(long, default_value = "data")]
    data_dir: PathBuf,

    /// Directory holding the Natural Earth GeoJSON (see scripts/fetch_map_data.py).
    /// Both commands need it: `derive` reads the physical feature layers to
    /// classify what each border crosses.
    #[arg(long, default_value = "data/map/cache")]
    cache_dir: PathBuf,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Rebuild the province raster from Natural Earth, then derive everything.
    Build {
        /// Raster width in pixels; height is half, for a 2:1 equirectangular grid.
        #[arg(long, default_value_t = 8192)]
        width: u32,

        /// How much dearer a kilometre of sea is than a kilometre of land when
        /// measuring how far a province reaches.
        #[arg(long, default_value_t = 12.0)]
        sea_penalty: f64,

        /// How much dearer a kilometre of mountain range is than open country.
        /// Raising this pulls borders harder onto the ridges.
        #[arg(long, default_value_t = 3.0)]
        mountain_penalty: f64,

        /// Flat cost of fording a river, in kilometres. Raising this pulls
        /// borders harder onto the rivers.
        #[arg(long, default_value_t = 60.0)]
        river_crossing_km: f64,

        /// Reach limit in penalised kilometres. Land no seed can reach this
        /// cheaply is left off the map.
        #[arg(long, default_value_t = 3000.0)]
        max_cost_km: f64,

        /// Share of an administrative unit that must fall to one province
        /// before the whole unit snaps to it. Lower means borders follow
        /// administrative lines more often; higher means they follow terrain.
        #[arg(long, default_value_t = 0.75)]
        snap_share: f64,
    },

    /// Re-derive adjacency and geometry from the raster as it stands on disk.
    Derive,
}

/// Borders shorter than this are treated as rasterising artefacts at corners
/// rather than real frontiers.
const MIN_BORDER_KM: f64 = 8.0;

fn main() -> Result<()> {
    let cli = Cli::parse();
    let map_dir = cli.data_dir.join("map");

    let seeds = Seeds::load(&map_dir.join("seeds.toml"))?;
    let province_facts = seeds::load_province_facts(&cli.data_dir.join("provinces"))?;
    let province_ids: Vec<String> = province_facts.iter().map(|f| f.id.clone()).collect();
    seeds.cross_check(&province_ids)?;
    println!("{} provinces, {} seeds — matched.", province_ids.len(), seeds.len());

    let raster_path = map_dir.join("provinces.png");

    let (raster, features) = match &cli.command {
        Command::Build {
            width,
            sea_penalty,
            mountain_penalty,
            river_crossing_km,
            max_cost_km,
            snap_share,
        } => {
            let params = AssignParams {
                sea_penalty: *sea_penalty,
                mountain_penalty: *mountain_penalty,
                river_crossing_km: *river_crossing_km,
                max_cost_km: *max_cost_km,
                snap_share: *snap_share,
            };
            let grid = Grid::new(*width, *width / 2);
            let features = load_features(&cli.cache_dir, grid)?;
            let raster = build(&map_dir, &cli.cache_dir, &seeds, grid, &features, &params)?;
            raster.save_png(&raster_path)?;
            println!("Wrote {}", raster_path.display());
            features.save_png(&map_dir.join("features.png"))?;
            (raster, features)
        }
        Command::Derive => {
            if !raster_path.exists() {
                bail!(
                    "{} does not exist — run `mapgen build` first",
                    raster_path.display()
                );
            }
            let raster = ProvinceRaster::load_png(&raster_path, &seeds)?;
            println!(
                "Read {} ({}×{})",
                raster_path.display(),
                raster.grid.width,
                raster.grid.height
            );
            // Feature layers are rasterised to whatever grid the map is on,
            // not to whatever the default width happens to be.
            let features = load_features(&cli.cache_dir, raster.grid)?;
            (raster, features)
        }
    };

    // Elevation is optional: without it the map still works, it simply has
    // nothing to say about how hard a frontier is to cross.
    let dem_path = cli.cache_dir.join("ETOPO2v2c_i2_LSB.bin");
    let elevation = if dem_path.exists() {
        println!("Loading elevation grid …");
        Some(elevation::ElevationGrid::load(&dem_path)?)
    } else {
        println!(
            "  !! {} not found — no relief, depths or passability.              Run: python scripts/fetch_map_data.py",
            dem_path.display()
        );
        None
    };

    let (mut borders, geometry) = adjacency::derive(&raster, &features, elevation.as_ref());

    let (relief, waters) = match elevation.as_ref() {
        Some(dem) => {
            println!("Measuring relief and coastal waters …");
            (
                relief::province_relief(&raster, dem),
                relief::coastal_waters(&raster, dem),
            )
        }
        None => Default::default(),
    };

    let overrides = adjacency::Overrides::load(&map_dir.join("border_overrides.toml"))?;
    let applied = overrides.apply(&mut borders, &seeds)?;
    for line in &applied {
        println!("  override: {line}");
    }

    let passes = adjacency::Passes::load(&map_dir.join("passes.toml"))?;
    let named_passes = passes.apply(&mut borders, &seeds)?;
    if named_passes > 0 {
        println!("  {named_passes} named passes attached");
    }

    let written = adjacency::write_adjacency(
        &map_dir.join("province_adjacency.toml"),
        &borders,
        &seeds,
        MIN_BORDER_KM,
    )?;
    adjacency::write_geometry(
        &map_dir.join("province_geometry.toml"),
        &geometry,
        &relief,
        &waters,
        &seeds,
    )?;

    // Settlements. Real names get looked up; the rest are spread through
    // their province.
    println!("Placing settlements …");
    let (placed, town_stats) = towns::place(
        &raster,
        elevation.as_ref(),
        &province_facts,
        &seeds,
        &cli.cache_dir,
        &map_dir.join("town_overrides.toml"),
    )?;
    towns::write(&map_dir.join("towns.toml"), &placed)?;
    println!(
        "  {} towns: {} looked up, {} hand-corrected, {} spread",
        placed.len(),
        town_stats.gazetteer,
        town_stats.overridden,
        town_stats.derived
    );
    if !town_stats.matched_elsewhere.is_empty() {
        // The gazetteer knew the name but only somewhere else. Usually a
        // colonial namesake resolving to its European original.
        println!(
            "  {} name(s) found only outside their province, so placed by spread",
            town_stats.matched_elsewhere.len()
        );
    }
    for homeless in &town_stats.homeless {
        println!("  !! nowhere to place {homeless}");
    }

    // Renders for the documentation. The raster itself is unreadable at a
    // glance, and a picture of the map that regenerates with it cannot drift.
    let images = preview::write_all(&raster, Path::new("docs/images"))?;
    println!("Wrote {images} preview renders to docs/images/");

    // Rivers and lakes as routes, not just as marks on the land.
    let rivers = hydrology::rivers(&raster, &features, elevation.as_ref());
    let lakes = hydrology::lakes(&raster, &features, elevation.as_ref());
    write_hydrology(&map_dir, &rivers, &lakes, &seeds)?;
    println!(
        "Traced {} rivers and {} lakes.",
        rivers.len(),
        lakes.len()
    );

    println!(
        "Derived {written} borders (of {} raw pairs) and geometry for {} provinces.",
        borders.len(),
        geometry.len()
    );

    let report = report(
        &seeds,
        &borders,
        &geometry,
        &waters,
        &province_facts,
        MIN_BORDER_KM,
        &applied,
    );
    let report_path = map_dir.join("map_report.txt");
    std::fs::write(&report_path, &report)
        .with_context(|| format!("writing {}", report_path.display()))?;
    println!("Report: {}", report_path.display());

    // Surface the problems on the terminal too — a report nobody opens is a
    // report that does not exist.
    for line in report.lines().filter(|l| l.starts_with("!!")) {
        println!("{line}");
    }
    Ok(())
}

fn load_features(cache_dir: &Path, grid: Grid) -> Result<features::Features> {
    println!("Rasterising physical features …");
    let (features, stats) = features::Features::load(cache_dir, grid)?;
    println!(
        "  {} lakes, {} rivers, {} ranges, {} deserts, {} wetlands",
        stats.lakes, stats.rivers, stats.ranges, stats.deserts, stats.wetlands
    );
    println!(
        "  covering {} lake, {} river and {} mountain pixels",
        stats.lake_pixels, stats.river_pixels, stats.mountain_pixels
    );
    if stats.lakes == 0 && stats.rivers == 0 && stats.ranges == 0 {
        println!(
            "  !! no feature layers found in {} — borders will fall on geometric              bisectors and every crossing will read as open.              Run: python scripts/fetch_map_data.py",
            cache_dir.display()
        );
    }
    Ok(features)
}

fn build(
    map_dir: &Path,
    cache_dir: &Path,
    seeds: &Seeds,
    grid: Grid,
    features: &features::Features,
    params: &AssignParams,
) -> Result<ProvinceRaster> {
    let admin1 = cache_dir.join("admin1.geojson");
    if !admin1.exists() {
        bail!(
            "{} not found — run `python scripts/fetch_map_data.py` to download \
             the Natural Earth vectors",
            admin1.display()
        );
    }

    let excluded = load_exclusions(&map_dir.join("exclusions.toml"))?;
    println!("Loading Natural Earth admin-1 …");
    let atoms = atoms::load_admin1(&admin1, &excluded)?;
    println!("  {} units after exclusions", atoms.len());

    // The landmass layer resolves coastline and small islands that the admin-1
    // layer misses. Without it those pixels are sea, and an island province
    // with no land under its anchor would come out empty.
    let land_path = cache_dir.join("land.geojson");
    let extra_land = if land_path.exists() {
        println!("Loading landmass outlines …");
        atoms::load_polygons(&land_path)?
    } else {
        println!("  (no land.geojson in cache — small islands will be missing)");
        Vec::new()
    };

    println!(
        "Assigning {}×{} (sea ×{:.0}, mountain ×{:.0}, ford {:.0} km, reach {:.0} km, snap {:.0}%) …",
        grid.width,
        grid.height,
        params.sea_penalty,
        params.mountain_penalty,
        params.river_crossing_km,
        params.max_cost_km,
        params.snap_share * 100.0
    );
    let (raster, stats) = assign::assign(grid, &atoms, &extra_land, features, seeds, params);
    println!(
        "  {} land pixels, {} assigned ({:.1}% — the rest is out of reach)",
        stats.land_pixels,
        stats.assigned_pixels,
        100.0 * stats.assigned_pixels as f64 / stats.land_pixels.max(1) as f64
    );
    if stats.lake_pixels_cut > 0 {
        println!("  {} pixels cut back to lake", stats.lake_pixels_cut);
    }
    if stats.wrapped_polygons > 0 {
        // Shapes listed from -179 to +179 cross the antimeridian rather than
        // girdling the planet, and a scanline fill cannot tell the difference.
        println!(
            "  {} polygon(s) skipped for spanning the antimeridian",
            stats.wrapped_polygons
        );
    }
    println!(
        "  {} units snapped whole to one province, {} divided per pixel, {} unreached",
        stats.atoms_snapped,
        stats.atoms_per_pixel,
        stats.unreached_atoms.len()
    );

    Ok(raster)
}

fn load_exclusions(path: &Path) -> Result<Vec<String>> {
    #[derive(serde::Deserialize)]
    struct Exclusions {
        #[serde(default)]
        excluded: Vec<String>,
    }
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("reading {}", path.display()))?;
    let parsed: Exclusions = toml::from_str(&text)
        .with_context(|| format!("parsing {}", path.display()))?;
    Ok(parsed.excluded)
}

/// Everything that might be wrong with the map, in one place.
///
/// Lines beginning `!!` are problems the operator has to look at; the rest is
/// context for judging whether a border landed where it should.
#[allow(clippy::too_many_arguments)]
fn report(
    seeds: &Seeds,
    borders: &adjacency::Borders,
    geometry: &std::collections::BTreeMap<u16, adjacency::ProvinceGeometry>,
    waters: &std::collections::BTreeMap<u16, elevation::CoastalWaters>,
    facts: &[seeds::ProvinceFact],
    min_km: f64,
    applied_overrides: &[String],
) -> String {
    use std::collections::{BTreeMap, BTreeSet};

    let mut out = String::new();
    out.push_str("Province map report\n===================\n\n");

    let mut neighbours: BTreeMap<u16, BTreeSet<u16>> = BTreeMap::new();
    for (&(a, b), border) in borders {
        if border.km < min_km {
            continue;
        }
        neighbours.entry(a).or_default().insert(b);
        neighbours.entry(b).or_default().insert(a);
    }

    let total_area: f64 = geometry.values().map(|g| g.area_km2).sum();
    writeln!(out, "Total mapped land: {:.0} km²", total_area).unwrap();
    writeln!(out, "Provinces mapped:  {} of {}", geometry.len(), seeds.len()).unwrap();
    writeln!(out, "Border pairs:      {}\n", neighbours.values().map(BTreeSet::len).sum::<usize>() / 2).unwrap();

    // A province with no pixels exists in the simulation but nowhere on Earth.
    for seed in &seeds.list {
        if !geometry.contains_key(&(seed.index as u16 + 1)) {
            writeln!(out, "!! {} has no pixels — its seed claimed no land", seed.id).unwrap();
        }
    }

    // Islands are legitimate; a landlocked province with no neighbours is not.
    let mut isolated: Vec<&str> = Vec::new();
    for seed in &seeds.list {
        let key = seed.index as u16 + 1;
        if geometry.contains_key(&key) && !neighbours.contains_key(&key) {
            isolated.push(&seed.id);
        }
    }
    if !isolated.is_empty() {
        writeln!(
            out,
            "\nNo land neighbours ({} — expected for islands, suspect otherwise):\n  {}",
            isolated.len(),
            isolated.join(", ")
        )
        .unwrap();
    }

    // Tiny provinces are usually a seed that lost its territory to a neighbour.
    let mut by_area: Vec<(&str, f64, u64)> = seeds
        .list
        .iter()
        .filter_map(|s| {
            geometry
                .get(&(s.index as u16 + 1))
                .map(|g| (s.id.as_str(), g.area_km2, g.pixels))
        })
        .collect();
    by_area.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap());

    writeln!(out, "\nSmallest 25 provinces by area:").unwrap();
    for (id, area, pixels) in by_area.iter().take(25) {
        writeln!(out, "  {area:>12.0} km²  {pixels:>7} px  {id}").unwrap();
    }
    writeln!(out, "\nLargest 15 provinces by area:").unwrap();
    for (id, area, pixels) in by_area.iter().rev().take(15) {
        writeln!(out, "  {area:>12.0} km²  {pixels:>7} px  {id}").unwrap();
    }

    // Where a seed sits far from the centre of what it was given, the
    // assignment probably went somewhere unintended.
    let mut drift: Vec<(f64, &str)> = seeds
        .list
        .iter()
        .filter_map(|s| {
            let g = geometry.get(&(s.index as u16 + 1))?;
            Some((
                geo_util::great_circle_km(s.lat, s.lon, g.centroid_lat, g.centroid_lon),
                s.id.as_str(),
            ))
        })
        .collect();
    drift.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());

    writeln!(out, "\nLargest 25 seed-to-centroid drifts:").unwrap();
    for (km, id) in drift.iter().take(25) {
        writeln!(out, "  {km:>8.0} km  {id}").unwrap();
    }

    // Short borders are where the raster is least trustworthy: a channel one
    // pixel wide closes up, and a four-province corner opens a crossing that
    // is not there. These are the entries to check against an atlas.
    let mut short: Vec<(f64, &str, &str)> = borders
        .iter()
        .filter(|(_, b)| b.km >= min_km && b.km < 60.0)
        .filter_map(|(&(a, b), border)| Some((border.km, id_of(seeds, a)?, id_of(seeds, b)?)))
        .collect();
    short.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    writeln!(
        out,
        "\nBorders under 60 km ({} — verify each is a frontier and not a strait):",
        short.len()
    )
    .unwrap();
    for (km, a, b) in &short {
        writeln!(out, "  {km:>7.1} km  {a} | {b}").unwrap();
    }

    let mut by_crossing: BTreeMap<&str, (usize, f64)> = BTreeMap::new();
    for border in borders.values() {
        if border.km < min_km {
            continue;
        }
        let e = by_crossing.entry(border.crossing().as_str()).or_insert((0, 0.0));
        e.0 += 1;
        e.1 += border.km;
    }
    writeln!(out, "
What borders cross:").unwrap();
    for (kind, (count, km)) in &by_crossing {
        writeln!(out, "  {count:>4} borders  {km:>9.0} km total  {kind}").unwrap();
    }

    // The longest frontier of each kind is the one to sanity-check against an
    // atlas: a river border should name two provinces a real river separates.
    for kind in ["river", "mountain", "desert"] {
        let mut longest: Vec<(f64, &str, &str)> = borders
            .iter()
            .filter(|(_, b)| b.km >= min_km && b.crossing().as_str() == kind)
            .filter_map(|(&(a, b), border)| Some((border.km, id_of(seeds, a)?, id_of(seeds, b)?)))
            .collect();
        if longest.is_empty() {
            continue;
        }
        longest.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
        writeln!(out, "
Longest {kind} frontiers:").unwrap();
        for (km, a, b) in longest.iter().take(10) {
            writeln!(out, "  {km:>8.0} km  {a} | {b}").unwrap();
        }
    }

    if !applied_overrides.is_empty() {
        writeln!(out, "\nHand corrections applied ({}):", applied_overrides.len()).unwrap();
        for line in applied_overrides {
            writeln!(out, "  {line}").unwrap();
        }
    }

    // Where the raster and the hand-authored province data disagree about
    // whether a province reaches the sea.
    //
    // The map is usually the one to believe: Yakutia really does have an Arctic
    // coastline. But `has_coastline` drives ports, sea zones and trade, so
    // changing it is a decision about the simulation rather than about the map,
    // and is left to whoever is making it.
    let claimed: BTreeMap<&str, bool> = facts
        .iter()
        .map(|f| (f.id.as_str(), f.has_coastline))
        .collect();
    let mut map_only: Vec<(f64, &str)> = Vec::new();
    let mut data_only: Vec<&str> = Vec::new();
    for seed in &seeds.list {
        let shelf = waters
            .get(&(seed.index as u16 + 1))
            .map_or(0.0, |w| w.shelf_km2);
        match claimed.get(seed.id.as_str()) {
            Some(true) if shelf <= 0.0 => data_only.push(&seed.id),
            Some(false) if shelf > 0.0 => map_only.push((shelf, &seed.id)),
            _ => {}
        }
    }
    map_only.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());

    if !map_only.is_empty() || !data_only.is_empty() {
        writeln!(
            out,
            "\nCoastline disagreements ({} the map finds, {} the data claims):",
            map_only.len(),
            data_only.len()
        )
        .unwrap();
        writeln!(
            out,
            "  The map finds sea against these but data/provinces/*.toml says\n  \
             has_coastline = false. Changing that flag moves ports, sea zones and\n  \
             trade, so it is not done here."
        )
        .unwrap();
        for (shelf, id) in map_only.iter().take(25) {
            writeln!(out, "    {shelf:>10.0} km² shelf   {id}").unwrap();
        }
        for id in &data_only {
            writeln!(out, "    claims a coast the map does not find   {id}").unwrap();
        }
    }

    writeln!(out, "\nNeighbour counts:").unwrap();
    let mut counts: Vec<(usize, &str)> = seeds
        .list
        .iter()
        .map(|s| {
            (
                neighbours
                    .get(&(s.index as u16 + 1))
                    .map_or(0, BTreeSet::len),
                s.id.as_str(),
            )
        })
        .collect();
    counts.sort_by(|a, b| b.0.cmp(&a.0));
    for (n, id) in counts.iter().take(15) {
        writeln!(out, "  {n:>3}  {id}").unwrap();
    }

    out
}

fn id_of(seeds: &Seeds, raster_value: u16) -> Option<&str> {
    seeds
        .list
        .get(raster_value as usize - 1)
        .map(|s| s.id.as_str())
}

/// Write the rivers and lakes the engine loads as routes.
fn write_hydrology(
    map_dir: &Path,
    rivers: &[hydrology::River],
    lakes: &[hydrology::Lake],
    seeds: &Seeds,
) -> Result<()> {
    let name = |v: u16| id_of(seeds, v).unwrap_or("?");

    let mut out = String::from(
        "# Rivers — DERIVED, do not hand-edit.\n\
         #\n\
         # `provinces` runs source to mouth, ordered by the elevation at which\n\
         # the river passes through each — water runs downhill, which is a more\n\
         # dependable guide than the order the source data lists its segments\n\
         # in.\n\
         #\n\
         # `navigable_provinces` counts back from the mouth: how far up a boat\n\
         # gets. It is derived from a 200 m ceiling standing in for the fall\n\
         # line, there being no discharge or gradient data behind it. The shape\n\
         # is right — the Rhine reaches Basel, no river climbs a mountain — but\n\
         # the exact head of navigation is an estimate.\n\n",
    );
    for river in rivers {
        writeln!(out, "[[rivers]]").unwrap();
        writeln!(out, "name = \"{}\"", river.name.replace('"', "'")).unwrap();
        writeln!(out, "length_km = {:.0}", river.length_km).unwrap();
        writeln!(out, "source_m = {}", river.source_m).unwrap();
        let chain: Vec<String> = river
            .provinces
            .iter()
            .map(|&p| format!("\"{}\"", name(p)))
            .collect();
        writeln!(out, "provinces = [{}]", chain.join(", ")).unwrap();
        writeln!(out, "navigable_provinces = {}", river.navigable_provinces).unwrap();
        if let Some(m) = river.mouth {
            writeln!(out, "mouth = \"{}\"", name(m)).unwrap();
        }
        out.push('\n');
    }
    std::fs::write(map_dir.join("rivers.toml"), out)
        .with_context(|| "writing rivers.toml")?;

    let mut out = String::from(
        "# Lakes — DERIVED, do not hand-edit.\n\
         #\n\
         # Reservoirs are excluded upstream: they are twentieth-century dams.\n\
         # `shore` lists every province with land against the water. Two of\n\
         # them are connected by the lake whether or not they share a land\n\
         # border, which is the whole point of recording it.\n\n",
    );
    for lake in lakes {
        writeln!(out, "[[lakes]]").unwrap();
        writeln!(out, "name = \"{}\"", lake.name.replace('"', "'")).unwrap();
        writeln!(out, "area_km2 = {:.0}", lake.area_km2).unwrap();
        writeln!(out, "surface_m = {}", lake.surface_m).unwrap();
        let shore: Vec<String> = lake
            .shore
            .iter()
            .map(|&p| format!("\"{}\"", name(p)))
            .collect();
        writeln!(out, "shore = [{}]\n", shore.join(", ")).unwrap();
    }
    std::fs::write(map_dir.join("lakes.toml"), out)
        .with_context(|| "writing lakes.toml")?;

    Ok(())
}
