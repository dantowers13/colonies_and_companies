use crate::model::faction::FactionId;
use crate::model::province::ProvinceId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

// ── Diplomatic relations ──────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelationStatus {
    Allied,
    FriendlyNeutral,
    Neutral,
    HostileNeutral,
    AtWar,
    Tributary,
    Protectorate,
}

/// Bilateral relationship score and status between two factions.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Relation {
    /// Opinion score −100 to +100.
    pub opinion: i32,
    pub status: RelationStatus,
    pub active_treaties: Vec<TreatyId>,
}

impl Default for Relation {
    fn default() -> Self {
        Relation { opinion: 0, status: RelationStatus::Neutral, active_treaties: Vec::new() }
    }
}

// ── Treaties ──────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct TreatyId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TreatyType {
    DefensiveAlliance,
    OffensiveAlliance,
    SubsidyTreaty,
    TradeAgreement,
    Guarantee,
    RoyalMarriage,
    ColonialBoundary,
    PeaceTreaty,
    NonAggression,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Treaty {
    pub id: TreatyId,
    pub treaty_type: TreatyType,
    pub parties: Vec<FactionId>,
    /// Turn the treaty was signed.
    pub signed_turn: u32,
    /// Turn it expires (None = permanent until broken).
    pub expires_turn: Option<u32>,
    /// Annual subsidy in gold (for SubsidyTreaty).
    pub annual_subsidy: f32,
}

// ── Wars ──────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct WarId(pub u32);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct War {
    pub id: WarId,
    pub name: String,
    pub attackers: Vec<FactionId>,
    pub defenders: Vec<FactionId>,
    pub started_turn: u32,
    /// Casus belli that legitimised the war declaration.
    pub casus_belli: CasusBelli,
    /// War score: +100 = attacker total victory, −100 = defender total victory.
    pub war_score: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CasusBelli {
    TerritorialClaim { province: ProvinceId },
    ColonialRivalry,
    TradeDispute,
    SuccessionClaim { title: String },
    ReligiousWar,
    RevengeForAggression,
    BalanceOfPower,
}

// ── Congress system ───────────────────────────────────────────────────────────

/// A peace congress that can end one or more wars simultaneously.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Congress {
    pub name: String,
    pub wars_addressed: Vec<WarId>,
    pub participants: Vec<FactionId>,
    pub started_turn: u32,
}

// ── Full diplomacy state ──────────────────────────────────────────────────────

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DiplomacyState {
    /// Bilateral relations keyed by sorted pair of faction IDs.
    pub relations: BTreeMap<(FactionId, FactionId), Relation>,
    pub treaties: BTreeMap<TreatyId, Treaty>,
    pub wars: BTreeMap<WarId, War>,
    /// Post-war truces: sorted faction pair → tick the truce expires.
    /// No new war may be declared between the pair before then.
    #[serde(default)]
    pub truces: BTreeMap<(FactionId, FactionId), u32>,
    pub active_congress: Option<Congress>,
    next_treaty_id: u32,
    next_war_id: u32,
}

impl DiplomacyState {
    fn relation_key(a: &FactionId, b: &FactionId) -> (FactionId, FactionId) {
        if a <= b { (a.clone(), b.clone()) } else { (b.clone(), a.clone()) }
    }

    pub fn relation(&self, a: &FactionId, b: &FactionId) -> Relation {
        self.relations
            .get(&Self::relation_key(a, b))
            .cloned()
            .unwrap_or_default()
    }

    pub fn are_at_war(&self, a: &FactionId, b: &FactionId) -> bool {
        self.wars.values().any(|w| {
            (w.attackers.contains(a) && w.defenders.contains(b))
                || (w.attackers.contains(b) && w.defenders.contains(a))
        })
    }

    pub fn are_allied(&self, a: &FactionId, b: &FactionId) -> bool {
        matches!(self.relation(a, b).status, RelationStatus::Allied)
    }

    /// All factions currently at war with `f`, across every active war.
    pub fn enemies_of(&self, f: &FactionId) -> std::collections::BTreeSet<FactionId> {
        let mut out = std::collections::BTreeSet::new();
        for war in self.wars.values() {
            if war.attackers.contains(f) {
                out.extend(war.defenders.iter().cloned());
            } else if war.defenders.contains(f) {
                out.extend(war.attackers.iter().cloned());
            }
        }
        out
    }

    /// True if some third power is at war with both `a` and `b` — the
    /// coalition condition: a shared enemy makes allies of strangers.
    pub fn share_an_enemy(&self, a: &FactionId, b: &FactionId) -> bool {
        let enemies_a = self.enemies_of(a);
        if enemies_a.is_empty() {
            return false;
        }
        self.enemies_of(b).iter().any(|e| enemies_a.contains(e))
    }

    /// Record a truce between two factions lasting until `expires_tick`.
    pub fn set_truce(&mut self, a: &FactionId, b: &FactionId, expires_tick: u32) {
        let entry = self.truces.entry(Self::relation_key(a, b)).or_insert(0);
        *entry = (*entry).max(expires_tick);
    }

    /// True if a truce between the two factions is still in force at `tick`.
    pub fn under_truce(&self, a: &FactionId, b: &FactionId, tick: u32) -> bool {
        self.truces
            .get(&Self::relation_key(a, b))
            .map_or(false, |&expires| tick < expires)
    }

    /// All factions formally allied to `f`.
    pub fn allies_of(&self, f: &FactionId) -> Vec<FactionId> {
        self.relations
            .iter()
            .filter(|((a, b), rel)| {
                rel.status == RelationStatus::Allied && (a == f || b == f)
            })
            .map(|((a, b), _)| if a == f { b.clone() } else { a.clone() })
            .collect()
    }

    pub fn next_treaty_id(&mut self) -> TreatyId {
        let id = TreatyId(self.next_treaty_id);
        self.next_treaty_id += 1;
        id
    }

    pub fn next_war_id(&mut self) -> WarId {
        let id = WarId(self.next_war_id);
        self.next_war_id += 1;
        id
    }
}
