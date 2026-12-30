use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SeaZoneId(pub String);

impl std::fmt::Display for SeaZoneId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// One of the 28 sea zones. Any two ports in the same zone can trade/move freely.
/// Longer voyages chain adjacent zones.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SeaZone {
    pub id: SeaZoneId,
    pub name: String,
    /// Adjacent sea zones (one step voyages connect these).
    pub adjacent_zones: Vec<SeaZoneId>,
    /// Strategic importance — affects AI patrolling decisions.
    pub strategic_value: f32,
    /// Whether a strait choke-point controls access.
    pub has_strait: bool,
    /// Name of the controlling strait (if any).
    pub strait_name: Option<String>,
    /// Faction currently blockading this zone (if any).
    pub blockaded_by: Option<crate::model::faction::FactionId>,
}

impl SeaZone {
    pub fn is_blockaded(&self) -> bool {
        self.blockaded_by.is_some()
    }

    /// Trade cost multiplier — blocked zones are effectively impassable.
    pub fn trade_cost_multiplier(&self) -> f32 {
        if self.is_blockaded() { 10.0 } else { 1.0 }
    }
}

#[cfg(test)]
mod tests {
    use crate::test_support::*;

    #[test]
    fn a_blockade_makes_a_zone_ten_times_dearer() {
        let mut zone = world_1680().sea_zones[&zid("north_sea")].clone();
        assert!(!zone.is_blockaded());
        let open = zone.trade_cost_multiplier();
        zone.blockaded_by = Some(fid("england"));
        assert!(zone.is_blockaded());
        assert_eq!(zone.trade_cost_multiplier(), open * 10.0);
    }
}
