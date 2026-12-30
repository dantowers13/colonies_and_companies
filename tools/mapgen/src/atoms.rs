//! Natural Earth admin-1 units — the atoms the province map is built from.
//!
//! Using real administrative units as the building blocks is the whole trick:
//! a province assembled from them inherits real coastlines, river boundaries
//! and watershed divides for free. A province assembled from raw geometry
//! would have borders on straight bisectors, which look obviously synthetic
//! anywhere the map is dense.

use anyhow::{bail, Context, Result};
use geo::MultiPolygon;
use std::path::Path;

/// One Natural Earth admin-1 unit.
pub struct Atom {
    /// Natural Earth's own `adm1_code`, e.g. "FRA-2032". Stable upstream, so
    /// exclusions and overrides can be written against it.
    pub code: String,
    /// Unit name, e.g. "Nord".
    pub name: String,
    pub geometry: MultiPolygon<f64>,
}

/// Load an admin-1 GeoJSON file, dropping units named in `excluded`.
///
/// `excluded` may hold either an `adm1_code` or a whole `adm0_a3` country code;
/// the latter drops every unit of that country, which is how landmasses outside
/// the campaign (Greenland, Antarctica) leave the map.
pub fn load_admin1(path: &Path, excluded: &[String]) -> Result<Vec<Atom>> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("reading {}", path.display()))?;
    let geojson: geojson::GeoJson = text
        .parse()
        .with_context(|| format!("parsing {} as GeoJSON", path.display()))?;

    let collection = match geojson {
        geojson::GeoJson::FeatureCollection(fc) => fc,
        _ => bail!("{} is not a GeoJSON FeatureCollection", path.display()),
    };

    let excluded: std::collections::BTreeSet<&str> =
        excluded.iter().map(String::as_str).collect();

    let mut atoms = Vec::with_capacity(collection.features.len());
    for feature in collection.features {
        let code = string_prop(&feature, "adm1_code").unwrap_or_default();
        let country = string_prop(&feature, "adm0_a3").unwrap_or_default();
        if excluded.contains(code.as_str()) || excluded.contains(country.as_str()) {
            continue;
        }
        let name = string_prop(&feature, "name")
            .or_else(|| string_prop(&feature, "name_local"))
            .unwrap_or_else(|| code.clone());

        let Some(raw) = feature.geometry else { continue };
        let geometry: geo::Geometry<f64> = raw
            .try_into()
            .with_context(|| format!("converting geometry of {code} ({name})"))?;

        // Everything else (stray points, lines) is not a landmass we can fill.
        let geometry: MultiPolygon<f64> = match geometry {
            geo::Geometry::Polygon(p) => MultiPolygon::new(vec![p]),
            geo::Geometry::MultiPolygon(mp) => mp,
            _ => continue,
        };
        if geometry.0.is_empty() {
            continue;
        }

        atoms.push(Atom { code, name, geometry });
    }

    if atoms.is_empty() {
        bail!("no usable polygons found in {}", path.display());
    }
    Ok(atoms)
}

/// Load every polygon out of a GeoJSON file, ignoring attributes. Used for the
/// landmass layer, whose only job is to say where land is.
pub fn load_polygons(path: &Path) -> Result<Vec<geo::Polygon<f64>>> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("reading {}", path.display()))?;
    let geojson: geojson::GeoJson = text
        .parse()
        .with_context(|| format!("parsing {} as GeoJSON", path.display()))?;

    let collection = match geojson {
        geojson::GeoJson::FeatureCollection(fc) => fc,
        _ => bail!("{} is not a GeoJSON FeatureCollection", path.display()),
    };

    let mut polygons = Vec::new();
    for feature in collection.features {
        let Some(raw) = feature.geometry else { continue };
        let Ok(geometry) = geo::Geometry::<f64>::try_from(raw) else { continue };
        match geometry {
            geo::Geometry::Polygon(p) => polygons.push(p),
            geo::Geometry::MultiPolygon(mp) => polygons.extend(mp),
            _ => {}
        }
    }
    Ok(polygons)
}

fn string_prop(feature: &geojson::Feature, key: &str) -> Option<String> {
    feature
        .properties
        .as_ref()?
        .get(key)?
        .as_str()
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::*;

    fn units(name: &str, excluded: &[&str]) -> Result<Vec<String>> {
        let unit = |code: &str, country: &str| {
            format!(
                r#"{{"type":"Feature","properties":{{"adm1_code":"{code}","adm0_a3":"{country}","name":"{code}"}},
                "geometry":{{"type":"Polygon","coordinates":[[[0,0],[1,0],[1,1],[0,0]]]}}}}"#
            )
        };
        let point = r#"{"type":"Feature","properties":{"adm1_code":"DOT"},"geometry":{"type":"Point","coordinates":[0,0]}}"#;
        let text = format!(
            r#"{{"type":"FeatureCollection","features":[{},{},{},{point}]}}"#,
            unit("FRA-1", "FRA"), unit("FRA-2", "FRA"), unit("ATA-1", "ATA")
        );
        let path = temp_file(name, &text);
        let excluded: Vec<String> = excluded.iter().map(|s| s.to_string()).collect();
        let atoms = load_admin1(&path, &excluded);
        std::fs::remove_file(&path).unwrap();
        Ok(atoms?.into_iter().map(|a| a.code).collect())
    }

    #[test]
    fn units_leave_the_map_singly_or_by_country() {
        assert_eq!(units("all.geojson", &[]).unwrap(), ["FRA-1", "FRA-2", "ATA-1"], "a point is not land");
        assert_eq!(units("unit.geojson", &["FRA-2"]).unwrap(), ["FRA-1", "ATA-1"]);
        assert_eq!(units("country.geojson", &["ATA"]).unwrap(), ["FRA-1", "FRA-2"]);
    }

    #[test]
    fn a_map_with_nothing_left_on_it_is_an_error() {
        assert!(units("none.geojson", &["FRA", "ATA"]).is_err());
    }
}
