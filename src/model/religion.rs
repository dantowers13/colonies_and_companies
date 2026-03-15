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
