use serde::{Deserialize, Serialize};

/// A named philosophical idea that can spread between provinces.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Idea {
    pub id: String,
    pub name: String,
    pub description: String,
    /// How potent this idea is once it takes root (affects grievance/loyalty).
    pub potency: f32,
    /// Minimum Enlightenment level in a province before this idea can spread there.
    pub min_enlightenment_threshold: f32,
    /// Whether autocratic rulers can partially suppress this idea.
    pub suppressible: bool,
}

/// The spread model for Enlightenment ideas.
/// Ideas diffuse along trade routes and through universities/press.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EnlightenmentState {
    /// Which ideas are currently active (spreading) in the world.
    pub active_ideas: Vec<Idea>,
    /// Current global spread multiplier (rises as more provinces reach high levels).
    pub global_spread_rate: f32,
}

impl EnlightenmentState {
    /// Ideas spread faster when more of the world is enlightened.
    pub fn compute_spread_rate(&mut self, mean_enlightenment: f32) {
        self.global_spread_rate = 0.1 + mean_enlightenment * 0.4;
    }
}

/// Per-province modifiers to how fast Enlightenment spreads.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProvinceEnlightenmentModifiers {
    /// +0.05 per level of university infrastructure.
    pub has_university: bool,
    /// +0.03 per active free press.
    pub free_press: bool,
    /// −0.05 per level of censorship.
    pub censorship_level: u8,
    /// Trade hub bonus: ideas flow along trade routes.
    pub trade_hub_bonus: f32,
}

impl ProvinceEnlightenmentModifiers {
    /// Net modifier to Enlightenment spread rate this season.
    pub fn net_modifier(&self) -> f32 {
        let mut m = 0.0f32;
        if self.has_university { m += 0.05; }
        if self.free_press { m += 0.03; }
        m -= self.censorship_level as f32 * 0.05;
        m += self.trade_hub_bonus;
        m
    }
}
