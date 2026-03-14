use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SocialClass {
    Nobility,
    Clergy,
    MerchantBourgeoisie,
    Artisans,
    Peasants,
    UrbanPoor,
    /// Enslaved population — treated as a distinct demographic with own dynamics.
    Enslaved,
    IndigenousPeople,
    ColonialSettlers,
}

/// Approximate population breakdown by social class.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Demographics {
    /// Shares per class (sum ≈ 1.0).
    pub class_shares: Vec<(SocialClass, f32)>,
    /// Estimated absolute population (abstract units, not literal headcount).
    pub total_population: f32,
    /// Annual growth rate (can be negative during famine/war/plague).
    pub growth_rate: f32,
}

impl Demographics {
    pub fn share_of(&self, class: SocialClass) -> f32 {
        self.class_shares
            .iter()
            .find(|(c, _)| *c == class)
            .map(|(_, s)| *s)
            .unwrap_or(0.0)
    }

    /// Grievance modifier from class structure. High nobility + high slavery = more tension.
    pub fn structural_tension(&self) -> f32 {
        let enslaved = self.share_of(SocialClass::Enslaved);
        let nobility = self.share_of(SocialClass::Nobility);
        (enslaved * 0.6 + nobility * 0.1).clamp(0.0, 1.0)
    }

    /// Apply seasonal population change.
    pub fn tick(&mut self) {
        self.total_population *= 1.0 + self.growth_rate / 4.0; // quarterly tick
        self.total_population = self.total_population.max(0.0);
    }
}
