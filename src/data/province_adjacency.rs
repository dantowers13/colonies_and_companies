use crate::model::province::ProvinceId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Which provinces share a land border, and how long that border is.
///
/// Derived from the province raster by `mapgen` — see docs/MAP.md. Length
/// matters as much as existence: a frontier hundreds of kilometres wide can
/// carry an army group, while a border of a few dozen kilometres is a pass or
/// an isthmus that a defender can hold with very little.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProvinceAdjacency {
    /// province → its neighbours, each with the shared border length in km.
    /// Sorted longest border first, so callers that want the main approach
    /// can take the front of the list.
    index: BTreeMap<ProvinceId, Vec<(ProvinceId, f32)>>,
}

impl ProvinceAdjacency {
    pub fn from_borders(borders: impl IntoIterator<Item = (ProvinceId, ProvinceId, f32)>) -> Self {
        let mut index: BTreeMap<ProvinceId, Vec<(ProvinceId, f32)>> = BTreeMap::new();
        for (a, b, km) in borders {
            index.entry(a.clone()).or_default().push((b.clone(), km));
            index.entry(b).or_default().push((a, km));
        }
        for list in index.values_mut() {
            list.sort_by(|x, y| y.1.total_cmp(&x.1).then_with(|| x.0.cmp(&y.0)));
        }
        ProvinceAdjacency { index }
    }

    /// Neighbours of `id`, longest border first.
    pub fn neighbours(&self, id: &ProvinceId) -> &[(ProvinceId, f32)] {
        self.index.get(id).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn are_adjacent(&self, a: &ProvinceId, b: &ProvinceId) -> bool {
        self.neighbours(a).iter().any(|(n, _)| n == b)
    }

    /// Length of the shared border, or None if they do not touch.
    pub fn border_km(&self, a: &ProvinceId, b: &ProvinceId) -> Option<f32> {
        self.neighbours(a)
            .iter()
            .find(|(n, _)| n == b)
            .map(|&(_, km)| km)
    }

    /// Number of provinces that have at least one land neighbour.
    pub fn len(&self) -> usize {
        self.index.len()
    }

    /// Every province named anywhere in the graph.
    pub fn province_ids(&self) -> impl Iterator<Item = &ProvinceId> {
        self.index.keys()
    }

    /// True when no map data was loaded. Callers fall back to the coarse
    /// subregion graph in that case rather than leaving every army stranded.
    pub fn is_empty(&self) -> bool {
        self.index.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> ProvinceId {
        ProvinceId(s.into())
    }

    fn sample() -> ProvinceAdjacency {
        ProvinceAdjacency::from_borders([
            (p("normandy"), p("brittany"), 134.0),
            (p("normandy"), p("ile_de_france"), 239.0),
            (p("brittany"), p("poitou"), 166.0),
        ])
    }

    #[test]
    fn adjacency_is_symmetric() {
        let a = sample();
        assert!(a.are_adjacent(&p("normandy"), &p("brittany")));
        assert!(a.are_adjacent(&p("brittany"), &p("normandy")));
    }

    #[test]
    fn non_neighbours_are_not_adjacent() {
        let a = sample();
        assert!(!a.are_adjacent(&p("normandy"), &p("poitou")));
    }

    #[test]
    fn border_length_is_reported_both_ways() {
        let a = sample();
        assert_eq!(a.border_km(&p("normandy"), &p("brittany")), Some(134.0));
        assert_eq!(a.border_km(&p("brittany"), &p("normandy")), Some(134.0));
        assert_eq!(a.border_km(&p("normandy"), &p("poitou")), None);
    }

    #[test]
    fn neighbours_come_widest_border_first() {
        let a = sample();
        let n = a.neighbours(&p("normandy"));
        assert_eq!(n[0].0, p("ile_de_france"), "239 km beats 134 km");
    }

    #[test]
    fn empty_adjacency_reports_itself_empty() {
        assert!(ProvinceAdjacency::default().is_empty());
    }
}
