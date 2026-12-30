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

/// A crossing with a name and a surveyed height: a place with a road, and a
/// history of armies using it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pass {
    pub name: String,
    pub metres: i32,
}

/// One neighbour, and the frontier shared with it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Border {
    pub to: ProvinceId,
    /// Shared border length in kilometres.
    pub km: f32,
    pub crossing: BorderCrossing,
    /// Lowest point along the frontier: its easiest crossing.
    #[serde(default)]
    pub saddle_m: i32,
    /// Mean height of the whole line.
    #[serde(default)]
    pub mean_m: i32,
    /// Share of the frontier as low as its easiest tenth — how *wide* the easy
    /// crossing is. A frontier across a plain is passable on any bearing; one
    /// along the Alps has a saddle or two and walls between them.
    #[serde(default = "one")]
    pub passability: f32,
    /// Named crossings, where the map has been told about them.
    #[serde(default)]
    pub passes: Vec<Pass>,
}

fn one() -> f32 {
    1.0
}

impl Border {
    /// Frontage an army can actually deploy across, in kilometres.
    ///
    /// The number a combat rule wants: a 400 km frontier at 5% passability is
    /// not a front, it is a queue for a pass.
    pub fn usable_frontage_km(&self) -> f32 {
        self.km * self.passability
    }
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
    pub fn from_borders(borders: impl IntoIterator<Item = (ProvinceId, ProvinceId, Border)>) -> Self {
        let mut index: BTreeMap<ProvinceId, Vec<Border>> = BTreeMap::new();
        for (a, b, border) in borders {
            let mut reverse = border.clone();
            reverse.to = a.clone();
            index.entry(a).or_default().push(Border { to: b.clone(), ..border });
            index.entry(b).or_default().push(reverse);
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

    /// The whole frontier record, or None if they do not touch.
    pub fn frontier(&self, a: &ProvinceId, b: &ProvinceId) -> Option<&Border> {
        self.border(a, b)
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

    fn edge(to: &str, km: f32, crossing: BorderCrossing, passability: f32) -> Border {
        Border {
            to: p(to),
            km,
            crossing,
            saddle_m: 0,
            mean_m: 0,
            passability,
            passes: Vec::new(),
        }
    }

    fn sample() -> ProvinceAdjacency {
        ProvinceAdjacency::from_borders([
            (
                p("normandy"),
                p("brittany"),
                edge("", 134.0, BorderCrossing::Open, 1.0),
            ),
            (
                p("normandy"),
                p("ile_de_france"),
                edge("", 239.0, BorderCrossing::River, 1.0),
            ),
            (
                p("brittany"),
                p("poitou"),
                edge("", 166.0, BorderCrossing::Open, 1.0),
            ),
        ])
    }

    #[test]
    fn usable_frontage_is_length_times_passability() {
        let alpine = edge("tyrol", 400.0, BorderCrossing::Mountain, 0.05);
        assert_eq!(alpine.usable_frontage_km(), 20.0);
        let plain = edge("picardy", 400.0, BorderCrossing::Open, 1.0);
        assert_eq!(plain.usable_frontage_km(), 400.0);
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

    #[test]
    fn equal_frontiers_are_ordered_by_name() {
        let a = ProvinceAdjacency::from_borders([
            (p("hub"), p("zeeland"), edge("", 100.0, BorderCrossing::Open, 1.0)),
            (p("hub"), p("artois"), edge("", 100.0, BorderCrossing::Open, 1.0)),
        ]);
        let order: Vec<&str> = a.neighbours(&p("hub")).iter().map(|b| b.to.0.as_str()).collect();
        assert_eq!(order, ["artois", "zeeland"], "ties must not depend on file order");
    }

    #[test]
    fn passes_are_seen_from_both_sides() {
        let mut border = edge("", 200.0, BorderCrossing::Mountain, 0.2);
        border.passes.push(Pass { name: "Brenner".into(), metres: 1370 });
        let a = ProvinceAdjacency::from_borders([(p("tyrol"), p("venice"), border)]);
        for (from, to) in [("tyrol", "venice"), ("venice", "tyrol")] {
            let frontier = a.frontier(&p(from), &p(to)).expect("borders");
            assert_eq!(frontier.to, p(to));
            assert_eq!(frontier.passes[0].name, "Brenner");
        }
        assert_eq!(a.len(), 2);
    }
}
