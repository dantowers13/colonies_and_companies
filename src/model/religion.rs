use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Faith {
    Catholic,
    Protestant,
    Anglican,
    Calvinist,
    Orthodox,
    Sunni,
    Shia,
    Hindu,
    Buddhist,
    Confucian,
    Animist,
    Syncretic,
    Jewish,
    Sikh,
}

impl Faith {
    pub fn display_name(self) -> &'static str {
        match self {
            Faith::Catholic => "Catholic",
            Faith::Protestant => "Protestant",
            Faith::Anglican => "Anglican",
            Faith::Calvinist => "Calvinist",
            Faith::Orthodox => "Orthodox",
            Faith::Sunni => "Sunni Muslim",
            Faith::Shia => "Shia Muslim",
            Faith::Hindu => "Hindu",
            Faith::Buddhist => "Buddhist",
            Faith::Confucian => "Confucian",
            Faith::Animist => "Animist",
            Faith::Syncretic => "Syncretic",
            Faith::Jewish => "Jewish",
            Faith::Sikh => "Sikh",
        }
    }

    /// Whether two faiths are broadly compatible (reduces religious tension penalty).
    pub fn compatible_with(self, other: Faith) -> bool {
        use Faith::*;
        matches!(
            (self, other),
            (Catholic, Protestant)
                | (Protestant, Catholic)
                | (Protestant, Anglican)
                | (Anglican, Protestant)
                | (Protestant, Calvinist)
                | (Calvinist, Protestant)
                | (Sunni, Shia)
                | (Shia, Sunni)
        )
    }

    /// Broad tradition grouping — used to assess inter-faith war motivation.
    pub fn tradition(self) -> &'static str {
        match self {
            Faith::Catholic | Faith::Protestant | Faith::Anglican | Faith::Calvinist => "christian_western",
            Faith::Orthodox => "christian_eastern",
            Faith::Sunni | Faith::Shia => "islam",
            Faith::Hindu => "hindu",
            Faith::Buddhist => "buddhist",
            Faith::Confucian => "confucian",
            Faith::Animist | Faith::Syncretic => "folk",
            Faith::Jewish => "jewish",
            Faith::Sikh => "sikh",
        }
    }

    /// War motivation multiplier when one faith fights another.
    pub fn war_tension(self, other: Faith) -> f32 {
        if self == other { return 0.8; } // same faith: slightly less motivated
        if self.tradition() == other.tradition() { return 1.0; } // same family: normal
        // Islam vs Christianity: historically high crusade/jihad tension
        let cross = matches!(
            (self.tradition(), other.tradition()),
            ("christian_western" | "christian_eastern", "islam") | ("islam", "christian_western" | "christian_eastern")
        );
        if cross { 1.6 } else { 1.2 }
    }

    /// Base tension when this faith governs a province of another faith.
    pub fn minority_tension(self, dominant: Faith) -> f32 {
        if self == dominant {
            return 0.0;
        }
        // Islam/Christianity divide is historically high tension
        let cross_religion = matches!(
            (self, dominant),
            (Faith::Sunni | Faith::Shia, Faith::Catholic | Faith::Protestant | Faith::Anglican | Faith::Calvinist | Faith::Orthodox)
            | (Faith::Catholic | Faith::Protestant | Faith::Anglican | Faith::Calvinist | Faith::Orthodox, Faith::Sunni | Faith::Shia)
        );
        if cross_religion { 0.3 } else if self.compatible_with(dominant) { 0.05 } else { 0.15 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_faith_reduces_war_tension() {
        assert_eq!(Faith::Catholic.war_tension(Faith::Catholic), 0.8);
        assert_eq!(Faith::Sunni.war_tension(Faith::Sunni), 0.8);
    }

    #[test]
    fn same_tradition_neutral_tension() {
        // Protestant and Catholic share the christian_western tradition
        assert_eq!(Faith::Catholic.war_tension(Faith::Protestant), 1.0);
        assert_eq!(Faith::Sunni.war_tension(Faith::Shia), 1.0);
    }

    #[test]
    fn christian_islam_cross_tension() {
        assert_eq!(Faith::Catholic.war_tension(Faith::Sunni), 1.6);
        assert_eq!(Faith::Sunni.war_tension(Faith::Orthodox), 1.6);
        assert_eq!(Faith::Shia.war_tension(Faith::Anglican), 1.6);
    }

    #[test]
    fn other_cross_tradition_moderate_tension() {
        assert_eq!(Faith::Hindu.war_tension(Faith::Buddhist), 1.2);
        assert_eq!(Faith::Confucian.war_tension(Faith::Animist), 1.2);
    }

    #[test]
    fn minority_tension_same_faith_is_zero() {
        assert_eq!(Faith::Catholic.minority_tension(Faith::Catholic), 0.0);
    }

    const FAITHS: [Faith; 14] = [
        Faith::Catholic, Faith::Protestant, Faith::Anglican, Faith::Calvinist, Faith::Orthodox,
        Faith::Sunni, Faith::Shia, Faith::Hindu, Faith::Buddhist, Faith::Confucian,
        Faith::Animist, Faith::Syncretic, Faith::Jewish, Faith::Sikh,
    ];

    #[test]
    fn war_tension_is_mutual_and_mildest_among_co_religionists() {
        for a in FAITHS {
            for b in FAITHS {
                assert_eq!(a.war_tension(b), b.war_tension(a), "{a:?} / {b:?}");
                if a != b {
                    assert!(a.war_tension(b) > a.war_tension(a), "{a:?} / {b:?}");
                }
            }
        }
    }

    #[test]
    fn eastern_and_western_christians_are_different_traditions() {
        assert_ne!(Faith::Orthodox.tradition(), Faith::Catholic.tradition());
        assert_eq!(Faith::Catholic.war_tension(Faith::Orthodox), 1.2);
    }
}

/// Proportion of population following each faith in a province.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReligiousDemographics {
    /// Shares must sum to approximately 1.0.
    pub shares: Vec<(Faith, f32)>,
}

impl ReligiousDemographics {
    pub fn dominant_faith(&self) -> Option<Faith> {
        self.shares
            .iter()
            .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(f, _)| *f)
    }

    pub fn share_of(&self, faith: Faith) -> f32 {
        self.shares.iter().find(|(f, _)| *f == faith).map(|(_, s)| *s).unwrap_or(0.0)
    }
}
