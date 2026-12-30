//! Placing the settlements.
//!
//! Every town in the game needs a fixed position on the map — for drawing, for
//! measuring, and so that where a place is stops being a matter of opinion.
//!
//! Most of them are real places and can simply be looked up. Natural Earth's
//! populated-places gazetteer knows roughly six in ten of the names, and a
//! match is only accepted if it lands inside the province the game puts it in:
//! there are a dozen Bostons and several Alexandrias, and a name match in the
//! wrong hemisphere is worse than no match at all.
//!
//! The rest have to be placed. They fall into two groups. Some are synthetic —
//! "Tripoli Fisheries" is a slot in the economy rather than a settlement. The
//! others are real and old: Ngazargamu, Oyo-Ile, Elmina, Musumba. A modern
//! gazetteer has forgotten them precisely because the period this game covers
//! is when they stopped mattering, which is not a good reason to leave them
//! off the map.
//!
//! So unmatched towns are placed by spreading them through their province:
//! each one goes as far as possible from the towns already placed, biased
//! toward low ground, and ports go on the coast. That gives a plausible
//! arrangement rather than a correct one, and `town_overrides.toml` is where a
//! correct one gets recorded as it is worked out.

use crate::elevation::ElevationGrid;
use crate::geo_util::{great_circle_km, Grid};
use crate::raster::{ProvinceRaster, UNASSIGNED};
use crate::seeds::{ProvinceFact, Seeds};
use anyhow::{bail, Context, Result};
use std::collections::BTreeMap;
use std::path::Path;

/// How many candidate positions to keep per province. Enough for a good spread
/// in a province with ten towns, small enough that the largest provinces do not
/// hold millions of them.
const CANDIDATES_PER_PROVINCE: usize = 3000;

/// Where a town's position came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// Looked up in the gazetteer and confirmed inside its province.
    Gazetteer,
    /// Hand-corrected in town_overrides.toml.
    Override,
    /// Spread through the province by the placement below.
    Derived,
}

impl Source {
    fn as_str(self) -> &'static str {
        match self {
            Source::Gazetteer => "gazetteer",
            Source::Override => "override",
            Source::Derived => "derived",
        }
    }
}

pub struct PlacedTown {
    pub province: String,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub is_port: bool,
    pub source: Source,
}

#[derive(Default)]
pub struct TownStats {
    pub gazetteer: usize,
    pub overridden: usize,
    pub derived: usize,
    /// Names the gazetteer knew, but only somewhere else entirely.
    pub matched_elsewhere: Vec<String>,
    /// Provinces with no land at all to put a town on.
    pub homeless: Vec<String>,
}

// ── Gazetteer ─────────────────────────────────────────────────────────────────

struct Gazetteer {
    /// normalised name → candidate positions, with their population.
    by_name: BTreeMap<String, Vec<(f64, f64, i64)>>,
}

/// Fold a place name to something two spellings of it can agree on.
fn normalise(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for ch in name.chars() {
        // Strip the diacritics that differ between sources: Bogotá/Bogota,
        // Málaga/Malaga, Nizhny Novgorod/Nižnij Novgorod.
        let folded = match ch {
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'ā' => 'a',
            'é' | 'è' | 'ê' | 'ë' | 'ē' => 'e',
            'í' | 'ì' | 'î' | 'ï' | 'ī' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ō' | 'ø' => 'o',
            'ú' | 'ù' | 'û' | 'ü' | 'ū' => 'u',
            'ç' | 'č' | 'ć' => 'c',
            'ñ' | 'ń' => 'n',
            'ş' | 'š' | 'ś' => 's',
            'ž' | 'ź' | 'ż' => 'z',
            'ğ' => 'g',
            'ý' | 'ÿ' => 'y',
            'ł' => 'l',
            'đ' | 'ď' => 'd',
            'ř' => 'r',
            'ť' => 't',
            '\'' | '\u{2019}' | '`' | '.' => continue,
            '-' | '_' => ' ',
            c => c,
        };
        out.extend(folded.to_lowercase());
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Gazetteer {
    /// GeoNames' `cities500`: every settlement over 500 people, tab-separated.
    ///
    /// Natural Earth alone knows about six in ten of the game's towns — it has
    /// Dublin and Cork but not Kinsale or Dingle, and what it does not know has
    /// to be guessed at. The `alternatenames` column is the other half of the
    /// value: it is how a period name reaches a modern record, with Madras
    /// listed against Chennai and Batavia against Jakarta.
    fn add_geonames(&mut self, path: &Path) -> Result<usize> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("reading {}", path.display()))?;
        let mut rows = 0;
        for line in text.lines() {
            let f: Vec<&str> = line.split('\t').collect();
            if f.len() < 15 {
                continue;
            }
            let (Ok(lat), Ok(lon)) = (f[4].parse::<f64>(), f[5].parse::<f64>()) else {
                continue;
            };
            let population: i64 = f[14].parse().unwrap_or(0);
            rows += 1;

            let mut names: Vec<&str> = vec![f[1], f[2]];
            names.extend(f[3].split(','));
            for name in names {
                let key = normalise(name);
                // Single letters and stray codes in the alternate-names column
                // would match half the world.
                if key.len() < 3 {
                    continue;
                }
                self.by_name.entry(key).or_default().push((lat, lon, population));
            }
        }
        Ok(rows)
    }

    fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("reading {}", path.display()))?;
        let geojson: geojson::GeoJson = text
            .parse()
            .with_context(|| format!("parsing {} as GeoJSON", path.display()))?;
        let collection = match geojson {
            geojson::GeoJson::FeatureCollection(fc) => fc,
            _ => bail!("{} is not a GeoJSON FeatureCollection", path.display()),
        };

        let mut by_name: BTreeMap<String, Vec<(f64, f64, i64)>> = BTreeMap::new();
        for feature in collection.features {
            let Some(props) = feature.properties.as_ref() else { continue };
            let Some(geometry) = feature.geometry.as_ref() else { continue };
            let geojson::GeometryValue::Point { ref coordinates } = geometry.value else { continue };
            let (lon, lat) = (coordinates[0], coordinates[1]);
            let population = props
                .get("POP_MAX")
                .and_then(|v| v.as_i64())
                .unwrap_or(0);

            // Alternative names are pipe-separated, and are how a period name
            // reaches a modern record: Madras is in there under Chennai.
            for key in ["NAME", "NAMEASCII", "NAME_EN", "NAMEALT"] {
                let Some(raw) = props.get(key).and_then(|v| v.as_str()) else { continue };
                for part in raw.split('|') {
                    let key = normalise(part);
                    if !key.is_empty() {
                        by_name.entry(key).or_default().push((lat, lon, population));
                    }
                }
            }
        }
        Ok(Gazetteer { by_name })
    }
}

// ── Hand corrections ──────────────────────────────────────────────────────────

#[derive(Debug, Default, serde::Deserialize)]
struct Overrides {
    #[serde(default)]
    town: Vec<TownOverride>,
}

#[derive(Debug, serde::Deserialize)]
struct TownOverride {
    province: String,
    name: String,
    lat: f64,
    lon: f64,
    #[serde(default)]
    why: String,
}

// ── Placement ─────────────────────────────────────────────────────────────────

/// Position every town in the game.
pub fn place(
    raster: &ProvinceRaster,
    elevation: Option<&ElevationGrid>,
    facts: &[ProvinceFact],
    seeds: &Seeds,
    cache_dir: &Path,
    overrides_path: &Path,
) -> Result<(Vec<PlacedTown>, TownStats)> {
    let mut stats = TownStats::default();
    let grid = raster.grid;

    let gazetteer_path = cache_dir.join("places.geojson");
    let geonames_path = cache_dir.join("cities500.txt");
    let mut gazetteer = if gazetteer_path.exists() {
        Some(Gazetteer::load(&gazetteer_path)?)
    } else {
        None
    };
    if geonames_path.exists() {
        let target = gazetteer.get_or_insert_with(|| Gazetteer { by_name: BTreeMap::new() });
        let rows = target.add_geonames(&geonames_path)?;
        println!("  gazetteer: {rows} settlements from GeoNames");
    }
    if gazetteer.is_none() {
        println!(
            "  !! no gazetteer in {} — every town will be placed by spread rather \
             than looked up. Run: python scripts/fetch_map_data.py",
            cache_dir.display()
        );
    }

    let overrides: Overrides = if overrides_path.exists() {
        let text = std::fs::read_to_string(overrides_path)
            .with_context(|| format!("reading {}", overrides_path.display()))?;
        toml::from_str(&text)
            .with_context(|| format!("parsing {}", overrides_path.display()))?
    } else {
        Overrides::default()
    };
    let by_override: BTreeMap<(&str, &str), &TownOverride> = overrides
        .town
        .iter()
        .map(|o| ((o.province.as_str(), o.name.as_str()), o))
        .collect();

    let index: BTreeMap<&str, u16> = seeds
        .list
        .iter()
        .map(|s| (s.id.as_str(), s.index as u16 + 1))
        .collect();

    // An override naming a town that no longer exists is a correction pointing
    // at nothing, which is worth an error rather than a silent skip.
    for o in &overrides.town {
        let known = facts
            .iter()
            .any(|f| f.id == o.province && f.towns.iter().any(|t| t.name == o.name));
        if !known {
            bail!(
                "town_overrides.toml places '{}' in '{}', but that province has no such town.",
                o.name,
                o.province
            );
        }
    }

    let candidates = collect_candidates(raster, elevation);
    let mut placed = Vec::new();

    for fact in facts {
        let Some(&value) = index.get(fact.id.as_str()) else { continue };
        let pool = candidates.get(&value);
        let mut already: Vec<(f64, f64)> = Vec::new();

        for town in &fact.towns {
            // 1. A hand correction wins outright.
            if let Some(o) = by_override.get(&(fact.id.as_str(), town.name.as_str())) {
                let _ = &o.why;
                placed.push(PlacedTown {
                    province: fact.id.clone(),
                    name: town.name.clone(),
                    lat: o.lat,
                    lon: o.lon,
                    is_port: town.is_port,
                    source: Source::Override,
                });
                already.push((o.lat, o.lon));
                stats.overridden += 1;
                continue;
            }

            // 2. The gazetteer, but only if it agrees about which province.
            let looked_up = gazetteer.as_ref().and_then(|g| {
                let hits = g.by_name.get(&normalise(&town.name))?;
                let mut inside: Vec<&(f64, f64, i64)> = hits
                    .iter()
                    .filter(|&&(lat, lon, _)| province_near(raster, grid, lat, lon, value))
                    .collect();
                if inside.is_empty() {
                    if !hits.is_empty() {
                        stats
                            .matched_elsewhere
                            .push(format!("{} ({})", town.name, fact.id));
                    }
                    return None;
                }
                // Several places of the same name inside one province: take the
                // largest, which is the one anybody means.
                inside.sort_by_key(|&&(_, _, pop)| std::cmp::Reverse(pop));
                Some((inside[0].0, inside[0].1))
            });

            if let Some((lat, lon)) = looked_up {
                placed.push(PlacedTown {
                    province: fact.id.clone(),
                    name: town.name.clone(),
                    lat,
                    lon,
                    is_port: town.is_port,
                    source: Source::Gazetteer,
                });
                already.push((lat, lon));
                stats.gazetteer += 1;
                continue;
            }

            // 3. Spread it through the province.
            let Some(pool) = pool else {
                stats.homeless.push(format!("{} ({})", town.name, fact.id));
                continue;
            };
            let Some((lat, lon)) = spread(pool, &already, town.is_port) else {
                stats.homeless.push(format!("{} ({})", town.name, fact.id));
                continue;
            };
            placed.push(PlacedTown {
                province: fact.id.clone(),
                name: town.name.clone(),
                lat,
                lon,
                is_port: town.is_port,
                source: Source::Derived,
            });
            already.push((lat, lon));
            stats.derived += 1;
        }
    }

    Ok((placed, stats))
}

/// A place a town could go: where it is, whether it is on the coast, and how
/// welcoming the ground is.
struct Candidate {
    lat: f64,
    lon: f64,
    coastal: bool,
    /// Higher is better. People settle low ground, not ridges.
    desirability: f64,
}

/// Gather candidate positions for every province in one pass over the raster.
fn collect_candidates(
    raster: &ProvinceRaster,
    elevation: Option<&ElevationGrid>,
) -> BTreeMap<u16, Vec<Candidate>> {
    let grid = raster.grid;
    let mut counts: BTreeMap<u16, u64> = BTreeMap::new();
    for &cell in &raster.cells {
        if cell != UNASSIGNED {
            *counts.entry(cell).or_insert(0) += 1;
        }
    }
    // Stride each province so the sample is spread over the whole of it rather
    // than crowded into whichever corner the scan reaches first.
    let strides: BTreeMap<u16, u64> = counts
        .iter()
        .map(|(&k, &n)| (k, (n / CANDIDATES_PER_PROVINCE as u64).max(1)))
        .collect();

    let mut seen: BTreeMap<u16, u64> = BTreeMap::new();
    let mut out: BTreeMap<u16, Vec<Candidate>> = BTreeMap::new();

    for y in 0..grid.height {
        let lat = grid.row_lat(y);
        for x in 0..grid.width {
            let index = grid.index(x, y);
            let value = raster.cells[index];
            if value == UNASSIGNED {
                continue;
            }
            let n = seen.entry(value).or_insert(0);
            *n += 1;
            let coastal = is_coastal(raster, grid, x, y);
            // Coastal pixels are always kept: ports need them, and a province
            // whose stride happens to skip its whole shoreline would have
            // nowhere to put a harbour.
            if !coastal && !(*n).is_multiple_of(strides[&value]) {
                continue;
            }
            let lon = grid.col_lon(x);
            let metres = elevation.and_then(|e| e.at(lat, lon)).unwrap_or(0);
            out.entry(value).or_default().push(Candidate {
                lat,
                lon,
                coastal,
                // Low ground is preferred, and steeply: the difference between
                // 100 m and 400 m matters more than between 3,000 and 3,300.
                desirability: 1.0 / (1.0 + (metres.max(0) as f64 / 400.0)),
            });
        }
    }
    out
}

fn is_coastal(raster: &ProvinceRaster, grid: Grid, x: u32, y: u32) -> bool {
    let east = if x + 1 == grid.width { 0 } else { x + 1 };
    let west = if x == 0 { grid.width - 1 } else { x - 1 };
    let mut neighbours = vec![(east, y), (west, y)];
    if y + 1 < grid.height {
        neighbours.push((x, y + 1));
    }
    if y > 0 {
        neighbours.push((x, y - 1));
    }
    neighbours
        .into_iter()
        .any(|(nx, ny)| raster.cells[grid.index(nx, ny)] == UNASSIGNED)
}

/// Choose the candidate furthest from the towns already placed.
///
/// Spreading rather than clustering is the whole trick: it puts the second town
/// of a province at the other end of it, which is where the second town of a
/// province usually is.
fn spread(pool: &[Candidate], taken: &[(f64, f64)], needs_coast: bool) -> Option<(f64, f64)> {
    let mut best: Option<(f64, f64, f64)> = None;
    for c in pool {
        if needs_coast && !c.coastal {
            continue;
        }
        let nearest = taken
            .iter()
            .map(|&(lat, lon)| great_circle_km(c.lat, c.lon, lat, lon))
            .fold(f64::MAX, f64::min);
        // First town of a province: distance is meaningless, so go on ground.
        let room = if taken.is_empty() { 1.0 } else { nearest };
        let score = room * c.desirability;
        if best.is_none_or(|(_, _, s)| score > s) {
            best = Some((c.lat, c.lon, score));
        }
    }
    // A port in a province the raster gives no coastline falls back to dry land
    // rather than vanishing.
    if best.is_none() && needs_coast {
        return spread(pool, taken, false);
    }
    best.map(|(lat, lon, _)| (lat, lon))
}

/// How far from a coordinate to look for the province it is supposed to be in.
/// Three pixels is about fifteen kilometres — tight enough that it cannot
/// confuse two provinces, wide enough to cover the two ways an exact
/// coordinate misses.
const MEMBERSHIP_SLACK_PX: i64 = 3;

/// Is this coordinate in, or near enough to, the province it claims?
///
/// An exact hit fails in two ordinary ways, and neither means the gazetteer is
/// wrong. A harbour town sits on the waterline, and at four kilometres to the
/// pixel the raster calls that sea — Kinsale and Wexford both read as ocean. A
/// town near a frontier lands a pixel the other side of it; Dundalk is in
/// Leinster and the raster puts its pixel in Ulster.
///
/// In both cases the gazetteer coordinate is the accurate one and the raster is
/// the approximation, so the coordinate is kept as it stands and only the
/// check is loosened.
fn province_near(raster: &ProvinceRaster, grid: Grid, lat: f64, lon: f64, want: u16) -> bool {
    let row = grid.row_of(lat).round();
    if row < 0.0 || row >= grid.height as f64 {
        return false;
    }
    let (row, col) = (row as i64, grid.col_of(lon).round() as i64);
    for dy in -MEMBERSHIP_SLACK_PX..=MEMBERSHIP_SLACK_PX {
        let y = row + dy;
        if y < 0 || y >= grid.height as i64 {
            continue;
        }
        for dx in -MEMBERSHIP_SLACK_PX..=MEMBERSHIP_SLACK_PX {
            let x = (col + dx).rem_euclid(grid.width as i64);
            if raster.cells[grid.index(x as u32, y as u32)] == want {
                return true;
            }
        }
    }
    false
}

/// Write the town positions the engine loads.
pub fn write(path: &Path, towns: &[PlacedTown]) -> Result<()> {
    use std::fmt::Write as _;
    let mut out = String::from(
        "# Settlement positions — DERIVED, do not hand-edit.\n\
         #\n\
         # Regenerate with:  cargo run --release -p mapgen -- derive\n\
         #\n\
         # `source` says how much to trust the coordinate:\n\
         #   gazetteer  looked up in Natural Earth and confirmed to fall inside\n\
         #              this province — a real position\n\
         #   override   corrected by hand in town_overrides.toml\n\
         #   derived    spread through the province, low ground preferred and\n\
         #              ports on the coast. Plausible, not correct.\n\
         #\n\
         # To fix one, add it to town_overrides.toml and re-derive.\n\n",
    );
    for town in towns {
        writeln!(out, "[[towns]]").unwrap();
        writeln!(out, "province = \"{}\"", town.province).unwrap();
        writeln!(out, "name = \"{}\"", town.name.replace('"', "'")).unwrap();
        writeln!(out, "lat = {:.4}", town.lat).unwrap();
        writeln!(out, "lon = {:.4}", town.lon).unwrap();
        if town.is_port {
            writeln!(out, "port = true").unwrap();
        }
        writeln!(out, "source = \"{}\"\n", town.source.as_str()).unwrap();
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, out).with_context(|| format!("writing {}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::*;

    #[test]
    fn spellings_meet_in_the_middle() {
        for (a, b) in [
            ("Bogotá", "Bogota"),
            ("Málaga", "malaga"),
            ("Port-au-Prince", "port au  prince"),
            ("St. John's", "St Johns"),
            ("Tromsø", "Tromso"),
        ] {
            assert_eq!(normalise(a), normalise(b), "{a} / {b}");
        }
        assert_ne!(normalise("York"), normalise("New York"));
    }

    fn candidate(lon: f64, coastal: bool, desirability: f64) -> Candidate {
        Candidate { lat: 0.0, lon, coastal, desirability }
    }

    #[test]
    fn towns_spread_out_and_ports_seek_the_coast() {
        let pool = [candidate(0.0, false, 1.0), candidate(1.0, false, 0.9), candidate(9.0, true, 0.8)];
        assert_eq!(spread(&pool, &[], false), Some((0.0, 0.0)), "the first takes the best ground");
        assert_eq!(spread(&pool, &[(0.0, 0.0)], false), Some((0.0, 9.0)), "the second goes far away");
        assert_eq!(spread(&pool, &[], true), Some((0.0, 9.0)));
        assert_eq!(spread(&pool[..2], &[], true), Some((0.0, 0.0)), "a port with no coast lands inland");
        assert_eq!(spread(&[], &[], false), None);
    }

    #[test]
    fn coastal_pixels_are_those_beside_the_sea() {
        let raster = draw(&[".....", ".aaa.", ".aaa.", ".aaa.", "....."]);
        assert!(is_coastal(&raster, raster.grid, 1, 1));
        assert!(!is_coastal(&raster, raster.grid, 2, 2));
    }

    #[test]
    fn a_harbour_just_offshore_still_counts() {
        let mut rows = vec![String::from("aaaa") + &".".repeat(60)];
        rows.extend(std::iter::repeat_n(rows[0].clone(), 31));
        let raster = draw(&rows.iter().map(String::as_str).collect::<Vec<_>>());
        let grid = raster.grid;
        let near = |x: u32| province_near(&raster, grid, grid.row_lat(16), grid.col_lon(x), 1);
        assert!(near(2) && near(6), "three pixels out");
        assert!(!near(7), "four is another country");
    }

    /// Two provinces, `a` with three towns, and whatever help the files give.
    fn placed(name: &str, gazetteer: Option<&str>, overrides: &str) -> Result<(Vec<PlacedTown>, TownStats)> {
        let raster = draw(&["............", ".aaaa..bbbb.", ".aaaa..bbbb.", "............"]);
        let town = |name: &str, is_port| crate::seeds::TownFact { name: name.into(), is_port };
        let facts = [ProvinceFact {
            id: "a".into(),
            has_coastline: true,
            towns: vec![town("Bogotá", false), town("Harbour", true), town("Mine", false)],
        }];
        let dir = std::env::temp_dir().join(format!("mapgen-towns-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        if let Some(rows) = gazetteer {
            std::fs::write(dir.join("cities500.txt"), rows).unwrap();
        }
        std::fs::write(dir.join("overrides.toml"), overrides).unwrap();
        let out = place(
            &raster,
            None,
            &facts,
            &seeds(&[("a", 0.0, 0.0), ("b", 0.0, 0.0)]),
            &dir,
            &dir.join("overrides.toml"),
        );
        std::fs::remove_dir_all(&dir).unwrap();
        out
    }

    fn geonames(name: &str, lat: f64, lon: f64, population: i64) -> String {
        format!("1\t{name}\t{name}\t\t{lat}\t{lon}\tP\tPPL\tX\t\t\t\t\t\t{population}\t\t\t\t\n")
    }

    #[test]
    fn without_a_gazetteer_every_town_is_still_placed() {
        let (towns, stats) = placed("none", None, "").unwrap();
        assert_eq!((towns.len(), stats.derived), (3, 3));
        let spots: std::collections::BTreeSet<String> =
            towns.iter().map(|t| format!("{},{}", t.lat, t.lon)).collect();
        assert_eq!(spots.len(), 3, "and none on top of another");
    }

    #[test]
    fn the_gazetteer_is_believed_and_the_larger_namesake_wins() {
        let rows = geonames("Bogota", 20.0, -100.0, 900) + &geonames("Bogota", 21.0, -99.0, 8_000_000);
        let (towns, stats) = placed("known", Some(&rows), "").unwrap();
        assert_eq!(stats.gazetteer, 1);
        assert_eq!((towns[0].lat, towns[0].lon, towns[0].source), (21.0, -99.0, Source::Gazetteer));
    }

    #[test]
    fn a_hand_correction_beats_the_gazetteer() {
        let rows = geonames("Bogota", 20.0, -100.0, 900);
        let fix = "[[town]]\nprovince = 'a'\nname = 'Bogotá'\nlat = 1.5\nlon = 2.5\nwhy = 'moved'\n";
        let (towns, _) = placed("fixed", Some(&rows), fix).unwrap();
        assert_eq!((towns[0].lat, towns[0].lon, towns[0].source), (1.5, 2.5, Source::Override));
    }

    #[test]
    fn a_correction_to_a_town_that_is_gone_is_an_error() {
        let fix = "[[town]]\nprovince = 'a'\nname = 'Troy'\nlat = 0.0\nlon = 0.0\n";
        assert!(placed("gone", None, fix).err().unwrap().to_string().contains("Troy"));
    }
}
