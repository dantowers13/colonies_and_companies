use serde::Deserialize;
use std::collections::BTreeSet;

/// Normalised set of subregion pairs that share a land border.
/// Pairs are stored with the lexicographically smaller name first so lookups
/// don't need to try both orderings.
#[derive(Debug, Clone, Default, serde::Serialize, Deserialize)]
pub struct SubregionAdjacency {
    borders: BTreeSet<(String, String)>,
}

impl SubregionAdjacency {
    pub fn from_pairs(pairs: impl IntoIterator<Item = (String, String)>) -> Self {
        let borders = pairs
            .into_iter()
            .map(|(a, b)| if a <= b { (a, b) } else { (b, a) })
            .collect();
        Self { borders }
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

    /// Return all subregions that are adjacent to `subregion` (not including itself).
    pub fn adjacent_to(&self, subregion: &str) -> Vec<String> {
        self.borders
            .iter()
            .filter_map(|(a, b)| {
                if a == subregion {
                    Some(b.clone())
                } else if b == subregion {
                    Some(a.clone())
                } else {
                    None
                }
            })
            .collect()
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
}
