//! Province seed points, and the cross-check against the game's own province
//! list. A seed that names no province, or a province with no seed, is a hard
//! error: silently dropping either would produce a map that disagrees with the
//! simulation, which is far worse than a failed build.

use anyhow::{bail, Context, Result};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, Deserialize)]
struct SeedFile {
    seeds: BTreeMap<String, [f64; 2]>,
    /// Extra anchors for provinces that are not a single landmass, or are too
    /// large to cross from one seed.
    #[serde(default)]
    anchors: BTreeMap<String, Vec<[f64; 2]>>,
}

/// One province's anchor points, with the index it occupies in the raster.
#[derive(Debug, Clone)]
pub struct Seed {
    pub index: usize,
    pub id: String,
    /// Principal anchor — the province's capital or centre. Reported against.
    pub lat: f64,
    pub lon: f64,
    /// Every anchor including the principal one. A province spread over
    /// separate islands needs one on each: the assignment flood spreads
    /// outward from anchors, and an island with nothing to spread from
    /// would be left to whichever neighbour could reach across the water
    /// most cheaply.
    pub anchors: Vec<[f64; 2]>,
}

/// All seeds, ordered by province id so indices are stable across runs —
/// the raster's colours must not shuffle when a province is added.
#[derive(Debug, Clone)]
pub struct Seeds {
    pub list: Vec<Seed>,
}

impl Seeds {
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("reading seed file {}", path.display()))?;
        let parsed: SeedFile = toml::from_str(&text)
            .with_context(|| format!("parsing seed file {}", path.display()))?;

        let mut extra = parsed.anchors;
        let mut list = Vec::with_capacity(parsed.seeds.len());
        for (index, (id, [lat, lon])) in parsed.seeds.into_iter().enumerate() {
            let mut anchors = vec![[lat, lon]];
            anchors.extend(extra.remove(&id).unwrap_or_default());
            for a in &anchors {
                if !(-90.0..=90.0).contains(&a[0]) || !(-180.0..=180.0).contains(&a[1]) {
                    bail!("seed '{id}' has an out-of-range coordinate [{}, {}]", a[0], a[1]);
                }
            }
            list.push(Seed { index, id, lat, lon, anchors });
        }

        // A stray key in [anchors] is almost always a typo, and a silent
        // one would leave an island quietly annexed by its neighbour.
        if !extra.is_empty() {
            let keys: Vec<&str> = extra.keys().map(String::as_str).collect();
            bail!(
                "[anchors] names province(s) with no entry in [seeds]: {}",
                keys.join(", ")
            );
        }
        Ok(Seeds { list })
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    /// Fail unless the seed set and the province set are exactly the same.
    pub fn cross_check(&self, province_ids: &[String]) -> Result<()> {
        let seeded: std::collections::BTreeSet<&str> =
            self.list.iter().map(|s| s.id.as_str()).collect();
        let known: std::collections::BTreeSet<&str> =
            province_ids.iter().map(String::as_str).collect();

        let missing: Vec<&str> = known.difference(&seeded).copied().collect();
        let unknown: Vec<&str> = seeded.difference(&known).copied().collect();

        if !missing.is_empty() || !unknown.is_empty() {
            let mut msg = String::from("seeds.toml does not match the province data:\n");
            if !missing.is_empty() {
                msg.push_str(&format!(
                    "  {} province(s) have no seed: {}\n",
                    missing.len(),
                    missing.join(", ")
                ));
            }
            if !unknown.is_empty() {
                msg.push_str(&format!(
                    "  {} seed(s) name no province: {}\n",
                    unknown.len(),
                    unknown.join(", ")
                ));
            }
            bail!(msg);
        }
        Ok(())
    }
}

/// What the hand-authored province data claims, for cross-checking against
/// what the map actually shows.
pub struct ProvinceFact {
    pub id: String,
    pub has_coastline: bool,
    pub towns: Vec<TownFact>,
}

/// A settlement as the province data names it.
pub struct TownFact {
    pub name: String,
    /// Ports have to be placed on a coastline, which constrains where they go.
    pub is_port: bool,
}

/// Read the province ids and their claimed coastlines out of
/// data/provinces/*.toml.
pub fn load_province_facts(provinces_dir: &Path) -> Result<Vec<ProvinceFact>> {
    #[derive(Deserialize)]
    struct ProvinceFile {
        #[serde(default)]
        provinces: Vec<IdOnly>,
    }
    #[derive(Deserialize)]
    struct IdOnly {
        id: String,
        #[serde(default)]
        has_coastline: bool,
        #[serde(default)]
        towns: Vec<TownRaw>,
    }
    #[derive(Deserialize)]
    struct TownRaw {
        name: String,
        #[serde(default)]
        port: bool,
    }

    let mut ids = Vec::new();
    let mut entries: Vec<_> = std::fs::read_dir(provinces_dir)
        .with_context(|| format!("reading {}", provinces_dir.display()))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    entries.sort_by_key(|e| e.path());

    for entry in entries {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("toml") {
            continue;
        }
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("reading {}", path.display()))?;
        let parsed: ProvinceFile = toml::from_str(&text)
            .with_context(|| format!("parsing {}", path.display()))?;
        ids.extend(parsed.provinces.into_iter().map(|p| ProvinceFact {
            id: p.id,
            has_coastline: p.has_coastline,
            towns: p
                .towns
                .into_iter()
                .map(|t| TownFact { name: t.name, is_port: t.port })
                .collect(),
        }));
    }

    if ids.is_empty() {
        bail!("no provinces found in {}", provinces_dir.display());
    }
    Ok(ids)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::*;

    fn load(name: &str, text: &str) -> Result<Seeds> {
        let path = temp_file(name, text);
        let loaded = Seeds::load(&path);
        std::fs::remove_file(&path).unwrap();
        loaded
    }

    #[test]
    fn seeds_are_ordered_by_id_whatever_the_file_says() {
        let s = load("order.toml", "[seeds]\nzealand = [55.0, 12.0]\nalsace = [48.0, 7.5]\n").unwrap();
        let ids: Vec<_> = s.list.iter().map(|s| (s.index, s.id.as_str())).collect();
        assert_eq!(ids, [(0, "alsace"), (1, "zealand")]);
    }

    #[test]
    fn extra_anchors_follow_the_principal_one() {
        let s = load("anchors.toml", "[seeds]\nfiji = [-18.0, 178.0]\n[anchors]\nfiji = [[-16.5, 179.3]]\n").unwrap();
        assert_eq!(s.list[0].anchors, [[-18.0, 178.0], [-16.5, 179.3]]);
        assert_eq!((s.list[0].lat, s.list[0].lon), (-18.0, 178.0));
    }

    #[test]
    fn impossible_coordinates_and_orphan_anchors_are_refused() {
        let far = load("far.toml", "[seeds]\nmars = [95.0, 0.0]\n").unwrap_err().to_string();
        assert!(far.contains("mars") && far.contains("out-of-range"), "{far}");
        let orphan = load("orphan.toml", "[seeds]\na = [0.0, 0.0]\n[anchors]\nb = [[1.0, 1.0]]\n").unwrap_err();
        assert!(orphan.to_string().contains(": b"), "{orphan}");
    }

    #[test]
    fn seeds_and_provinces_must_match_exactly() {
        let s = seeds(&[("a", 0.0, 0.0), ("b", 0.0, 0.0)]);
        let check = |ids: &[&str]| s.cross_check(&ids.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        check(&["b", "a"]).unwrap();
        let error = check(&["b", "c"]).unwrap_err().to_string();
        assert!(error.contains("have no seed: c") && error.contains("name no province: a"), "{error}");
    }

    #[test]
    fn the_shipped_seeds_match_the_shipped_provinces() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let facts = load_province_facts(&root.join("provinces")).unwrap();
        let ids: Vec<String> = facts.iter().map(|f| f.id.clone()).collect();
        Seeds::load(&root.join("map/seeds.toml")).unwrap().cross_check(&ids).unwrap();
        assert!(facts.iter().all(|f| !f.towns.is_empty()));
    }
}
