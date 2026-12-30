use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Normalised set of subregion pairs that share a land border, with an inverse
/// index for O(log n) neighbour lookups instead of scanning all pairs.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SubregionAdjacency {
    /// Canonical pairs (a ≤ b lexicographically) for O(log n) existence checks.
    borders: BTreeSet<(String, String)>,
    /// Inverse index: subregion → sorted list of its neighbours.
    /// Built eagerly in `from_pairs`; `adjacent_to` is O(1) after that.
    /// Serialized (not skipped!) so a loaded save keeps its land adjacency —
    /// a skip here once made loaded campaigns silently diverge.
    index: BTreeMap<String, Vec<String>>,
}

impl SubregionAdjacency {
    pub fn from_pairs(pairs: impl IntoIterator<Item = (String, String)>) -> Self {
        let mut borders = BTreeSet::new();
        let mut index: BTreeMap<String, Vec<String>> = BTreeMap::new();

        for (a, b) in pairs {
            index.entry(a.clone()).or_default().push(b.clone());
            index.entry(b.clone()).or_default().push(a.clone());
            let pair = if a <= b { (a, b) } else { (b, a) };
            borders.insert(pair);
        }

        Self { borders, index }
    }

    /// True if the two subregions share a land border (or are the same).
    pub fn are_adjacent(&self, a: &str, b: &str) -> bool {
        if a == b {
            return true;
        }
        let key = if a <= b {
            (a.to_owned(), b.to_owned())
        } else {
            (b.to_owned(), a.to_owned())
        };
        self.borders.contains(&key)
    }

    /// All subregions adjacent to `subregion` — O(log n) via the inverse index.
    pub fn adjacent_to(&self, subregion: &str) -> &[String] {
        self.index.get(subregion).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn len(&self) -> usize {
        self.borders.len()
    }

    pub fn is_empty(&self) -> bool {
        self.borders.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> SubregionAdjacency {
        SubregionAdjacency::from_pairs([
            ("France".into(), "Spain".into()),
            ("Spain".into(), "Portugal".into()),
        ])
    }

    #[test]
    fn symmetric_lookup() {
        let adj = sample();
        assert!(adj.are_adjacent("France", "Spain"));
        assert!(adj.are_adjacent("Spain", "France"));
    }

    #[test]
    fn same_subregion_is_adjacent() {
        let adj = sample();
        assert!(adj.are_adjacent("France", "France"));
    }

    #[test]
    fn non_adjacent_returns_false() {
        let adj = sample();
        assert!(!adj.are_adjacent("France", "Portugal"));
    }

    #[test]
    fn neighbours_are_indexed_from_both_sides() {
        let adj = sample();
        assert_eq!(adj.adjacent_to("Spain"), ["France", "Portugal"]);
        assert_eq!(adj.adjacent_to("Portugal"), ["Spain"]);
        assert!(adj.adjacent_to("Atlantis").is_empty());
    }

    #[test]
    fn a_border_listed_from_both_sides_is_one_border() {
        let adj = SubregionAdjacency::from_pairs([
            ("France".into(), "Spain".into()),
            ("Spain".into(), "France".into()),
        ]);
        assert_eq!(adj.len(), 1);
        assert!(!adj.is_empty());
        assert!(SubregionAdjacency::default().is_empty());
    }
}
