use crate::model::province::ProvinceId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// What lies along a frontier, and so what an army has to get over to cross it.
///
/// Read off the physical feature layers by `mapgen` rather than asserted by
/// hand — a border is a river border because a river runs along it, not
/// because someone said so.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BorderCrossing {
    /// Open country. Nothing to slow a march.
    #[default]
    Open,
    /// A river runs along the frontier. Crossings are few, known, and
    /// defensible; this is the frontier a smaller army can hold.
    River,
    /// The frontier runs through a mountain range. Passes, not fronts.
    Mountain,
    /// Desert. Passable, but not by an army that has to eat.
    Desert,
}

/// One neighbour, and the frontier shared with it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Border {
    pub to: ProvinceId,
    /// Shared border length in kilometres.
    pub km: f32,
    pub crossing: BorderCrossing,
}

/// Which provinces share a land border, how long that border is, and what runs
/// along it.
///
/// Derived from the province raster by `mapgen` — see docs/MAP.md. Length
/// matters as much as existence: a frontier hundreds of kilometres wide can
/// carry an army group, while a border of a few dozen kilometres is a pass or
/// an isthmus that a defender can hold with very little.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProvinceAdjacency {
    /// province → its neighbours, widest frontier first, so callers that want
    /// the main approach can take the front of the list.
    index: BTreeMap<ProvinceId, Vec<Border>>,
}

impl ProvinceAdjacency {
    pub fn from_borders(
        borders: impl IntoIterator<Item = (ProvinceId, ProvinceId, f32, BorderCrossing)>,
    ) -> Self {
        let mut index: BTreeMap<ProvinceId, Vec<Border>> = BTreeMap::new();
        for (a, b, km, crossing) in borders {
            index
                .entry(a.clone())
                .or_default()
                .push(Border { to: b.clone(), km, crossing });
            index
                .entry(b)
                .or_default()
                .push(Border { to: a, km, crossing });
        }
        for list in index.values_mut() {
            list.sort_by(|x, y| y.km.total_cmp(&x.km).then_with(|| x.to.cmp(&y.to)));
        }
        ProvinceAdjacency { index }
    }

    /// Neighbours of `id`, widest frontier first.
    pub fn neighbours(&self, id: &ProvinceId) -> &[Border] {
        self.index.get(id).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn are_adjacent(&self, a: &ProvinceId, b: &ProvinceId) -> bool {
        self.neighbours(a).iter().any(|n| &n.to == b)
    }

    fn border(&self, a: &ProvinceId, b: &ProvinceId) -> Option<&Border> {
        self.neighbours(a).iter().find(|n| &n.to == b)
    }

    /// Length of the shared border, or None if they do not touch.
    pub fn border_km(&self, a: &ProvinceId, b: &ProvinceId) -> Option<f32> {
        self.border(a, b).map(|n| n.km)
    }

    /// What runs along the shared border, or None if they do not touch.
    pub fn crossing(&self, a: &ProvinceId, b: &ProvinceId) -> Option<BorderCrossing> {
        self.border(a, b).map(|n| n.crossing)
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
            (p("normandy"), p("brittany"), 134.0, BorderCrossing::Open),
            (p("normandy"), p("ile_de_france"), 239.0, BorderCrossing::River),
            (p("brittany"), p("poitou"), 166.0, BorderCrossing::Open),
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
    fn crossing_is_reported_both_ways() {
        let a = sample();
        assert_eq!(
            a.crossing(&p("normandy"), &p("ile_de_france")),
            Some(BorderCrossing::River)
        );
        assert_eq!(
            a.crossing(&p("ile_de_france"), &p("normandy")),
            Some(BorderCrossing::River)
        );
        assert_eq!(a.crossing(&p("normandy"), &p("poitou")), None);
    }

    #[test]
    fn neighbours_come_widest_frontier_first() {
        let a = sample();
        assert_eq!(
            a.neighbours(&p("normandy"))[0].to,
            p("ile_de_france"),
            "239 km beats 134 km"
        );
    }

    #[test]
    fn empty_adjacency_reports_itself_empty() {
        assert!(ProvinceAdjacency::default().is_empty());
    }
}
