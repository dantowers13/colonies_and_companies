//! Physical geography: what the ground and the water are actually like.
//!
//! All of it is derived from the map by `mapgen` (see docs/MAP.md) rather than
//! authored, so it stays true when a border moves. The engine reads it; nothing
//! writes it.

use crate::model::province::ProvinceId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

// ── Relief ────────────────────────────────────────────────────────────────────

/// The shape of the land inside a province, in metres.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Relief {
    pub mean_m: i32,
    pub max_m: i32,
    pub min_m: i32,
    /// Standard deviation of elevation.
    ///
    /// This, and not mean height, is what makes ground hard to move through.
    /// Tibet is the highest place on Earth and largely level; the Balkans are
    /// low and impossible. An army feels the second one.
    pub ruggedness_m: i32,
    /// Share of the province above 1,000 m.
    pub highland_share: f32,
}

impl Relief {
    /// Rough movement penalty from terrain, 1.0 being open country.
    ///
    /// Ruggedness rather than altitude, for the reason above. The scale is
    /// deliberately gentle: this is the ground, not the weather, the season or
    /// the enemy.
    pub fn movement_cost(&self) -> f32 {
        1.0 + (self.ruggedness_m as f32 / 600.0).clamp(0.0, 1.5)
    }
}

/// The sea immediately off a province's coast.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct CoastalWaters {
    /// Mean depth of nearby sea, negative metres.
    pub mean_depth_m: i32,
    /// Nearby sea shallower than 200 m: the continental shelf, and so the
    /// fishing grounds. A fishery port with no shelf behind it is a fishery in
    /// name only.
    pub shelf_km2: f64,
}

/// Everything the map knows about one province's physical form.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProvinceGeography {
    pub area_km2: f64,
    pub centroid_lat: f64,
    pub centroid_lon: f64,
    pub relief: Relief,
    pub waters: CoastalWaters,
}

// ── Fresh water ───────────────────────────────────────────────────────────────

/// A river, as a route rather than as a line on the ground.
///
/// Rivers were the cheapest way to move goods inland in this period, and how
/// far a power could get up one is very often the whole story of its interior:
/// the St Lawrence made New France, the Hudson made New York, and the reach of
/// the Company up the Ganges made Bengal.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct River {
    pub name: String,
    pub length_km: f64,
    /// Provinces the river runs through, ordered source to mouth.
    pub provinces: Vec<ProvinceId>,
    /// How many of those, counting back from the mouth, a boat can reach.
    pub navigable_provinces: usize,
    pub mouth: Option<ProvinceId>,
    pub source_m: i32,
}

impl River {
    /// The provinces a boat can reach from the sea, mouth first.
    pub fn navigable(&self) -> impl Iterator<Item = &ProvinceId> {
        self.provinces
            .iter()
            .rev()
            .take(self.navigable_provinces)
    }

    pub fn is_navigable_at(&self, province: &ProvinceId) -> bool {
        self.navigable().any(|p| p == province)
    }

    pub fn flows_through(&self, province: &ProvinceId) -> bool {
        self.provinces.contains(province)
    }
}

/// A lake, which joins the provinces on its shore whether or not they share a
/// land border.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Lake {
    pub name: String,
    pub area_km2: f64,
    pub surface_m: i32,
    pub shore: Vec<ProvinceId>,
}

/// The fresh water of the world, with the lookups the simulation wants.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Hydrology {
    pub rivers: Vec<River>,
    pub lakes: Vec<Lake>,
    /// province → indices into `rivers`.
    #[serde(default)]
    river_index: BTreeMap<ProvinceId, Vec<usize>>,
    /// province → indices into `lakes`.
    #[serde(default)]
    lake_index: BTreeMap<ProvinceId, Vec<usize>>,
}

impl Hydrology {
    pub fn new(rivers: Vec<River>, lakes: Vec<Lake>) -> Self {
        let mut river_index: BTreeMap<ProvinceId, Vec<usize>> = BTreeMap::new();
        for (i, river) in rivers.iter().enumerate() {
            for province in &river.provinces {
                river_index.entry(province.clone()).or_default().push(i);
            }
        }
        let mut lake_index: BTreeMap<ProvinceId, Vec<usize>> = BTreeMap::new();
        for (i, lake) in lakes.iter().enumerate() {
            for province in &lake.shore {
                lake_index.entry(province.clone()).or_default().push(i);
            }
        }
        Hydrology { rivers, lakes, river_index, lake_index }
    }

    pub fn rivers_through(&self, province: &ProvinceId) -> impl Iterator<Item = &River> {
        self.river_index
            .get(province)
            .map(Vec::as_slice)
            .unwrap_or(&[])
            .iter()
            .map(|&i| &self.rivers[i])
    }

    pub fn lakes_on_shore(&self, province: &ProvinceId) -> impl Iterator<Item = &Lake> {
        self.lake_index
            .get(province)
            .map(Vec::as_slice)
            .unwrap_or(&[])
            .iter()
            .map(|&i| &self.lakes[i])
    }

    /// True if a boat can reach this province from the sea up a river.
    ///
    /// This is what makes an inland province a port. Rouen and Nantes were
    /// seaports a long way from the sea, and Bordeaux, Hamburg, Canton and
    /// Calcutta all worked the same way.
    pub fn has_river_access_to_sea(&self, province: &ProvinceId) -> bool {
        self.rivers_through(province)
            .any(|r| r.is_navigable_at(province))
    }

    /// True if two provinces share fresh water they could move goods across —
    /// the same navigable river, or the same lake shore.
    pub fn linked_by_water(&self, a: &ProvinceId, b: &ProvinceId) -> bool {
        if a == b {
            return false;
        }
        let by_river = self
            .rivers_through(a)
            .any(|r| r.is_navigable_at(a) && r.is_navigable_at(b));
        by_river
            || self
                .lakes_on_shore(a)
                .any(|l| l.shore.contains(b))
    }

    pub fn is_empty(&self) -> bool {
        self.rivers.is_empty() && self.lakes.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> ProvinceId {
        ProvinceId(s.into())
    }

    fn sample() -> Hydrology {
        Hydrology::new(
            vec![River {
                name: "Rhine".into(),
                length_km: 1230.0,
                // Source to mouth.
                provinces: vec![p("swiss_confederation"), p("alsace"), p("rhineland"), p("holland")],
                navigable_provinces: 3,
                mouth: Some(p("holland")),
                source_m: 2200,
            }],
            vec![Lake {
                name: "Lake Superior".into(),
                area_km2: 82_000.0,
                surface_m: 183,
                shore: vec![p("hudson_bay_territory"), p("great_plains_nations")],
            }],
        )
    }

    #[test]
    fn navigable_runs_back_from_the_mouth() {
        let h = sample();
        let river = &h.rivers[0];
        let reach: Vec<String> = river.navigable().map(|p| p.0.clone()).collect();
        assert_eq!(reach, vec!["holland", "rhineland", "alsace"]);
        assert!(!river.is_navigable_at(&p("swiss_confederation")), "boats stop below the Alps");
    }

    #[test]
    fn river_access_makes_an_inland_province_reachable() {
        let h = sample();
        assert!(h.has_river_access_to_sea(&p("alsace")));
        assert!(!h.has_river_access_to_sea(&p("swiss_confederation")));
    }

    #[test]
    fn a_navigable_river_links_the_provinces_along_it() {
        let h = sample();
        assert!(h.linked_by_water(&p("alsace"), &p("holland")));
        assert!(
            !h.linked_by_water(&p("swiss_confederation"), &p("holland")),
            "the unnavigable headwaters link nothing"
        );
    }

    #[test]
    fn a_lake_links_its_shores() {
        let h = sample();
        assert!(h.linked_by_water(&p("hudson_bay_territory"), &p("great_plains_nations")));
    }

    #[test]
    fn nothing_is_linked_to_itself() {
        let h = sample();
        assert!(!h.linked_by_water(&p("alsace"), &p("alsace")));
    }

    #[test]
    fn ruggedness_drives_movement_cost_not_altitude() {
        let plateau = Relief { mean_m: 4500, ruggedness_m: 200, ..Relief::default() };
        let broken = Relief { mean_m: 800, ruggedness_m: 900, ..Relief::default() };
        assert!(
            broken.movement_cost() > plateau.movement_cost(),
            "low broken ground should cost more than a high level plateau"
        );
    }

    #[test]
    fn a_province_off_the_water_has_no_rivers_or_lakes() {
        let h = sample();
        let inland = p("tibet");
        assert_eq!(h.rivers_through(&inland).count(), 0);
        assert_eq!(h.lakes_on_shore(&inland).count(), 0);
        assert!(!h.has_river_access_to_sea(&inland));
        assert!(!h.linked_by_water(&inland, &p("holland")));
    }

    #[test]
    fn movement_cost_runs_from_level_to_a_ceiling() {
        assert_eq!(Relief::default().movement_cost(), 1.0);
        let himalaya = Relief { ruggedness_m: 5000, ..Relief::default() };
        assert_eq!(himalaya.movement_cost(), 2.5);
    }
}
