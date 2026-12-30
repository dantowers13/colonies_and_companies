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

/// Alliances are commitments, not collectibles: past this many, a court has no
/// more promises to give. Binds both signatories, player and AI alike.
pub const MAX_ALLIANCES: usize = 4;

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
            .is_some_and(|&expires| tick < expires)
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

    /// True if `f` can still take on another alliance.
    pub fn has_room_for_alliance(&self, f: &FactionId) -> bool {
        self.allies_of(f).len() < MAX_ALLIANCES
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

#[cfg(test)]
mod tests {
    use super::*;

    fn id(s: &str) -> FactionId {
        FactionId(s.into())
    }

    fn ally(state: &mut DiplomacyState, a: &str, b: &str) {
        let key = DiplomacyState::relation_key(&id(a), &id(b));
        state.relations.entry(key).or_default().status = RelationStatus::Allied;
    }

    fn war(state: &mut DiplomacyState, attackers: &[&str], defenders: &[&str]) {
        let war_id = state.next_war_id();
        state.wars.insert(
            war_id.clone(),
            War {
                id: war_id,
                name: "test".into(),
                attackers: attackers.iter().map(|s| id(s)).collect(),
                defenders: defenders.iter().map(|s| id(s)).collect(),
                started_turn: 0,
                casus_belli: CasusBelli::BalanceOfPower,
                war_score: 0,
            },
        );
    }

    #[test]
    fn relations_do_not_depend_on_argument_order() {
        let mut state = DiplomacyState::default();
        ally(&mut state, "spain", "france");
        assert!(state.are_allied(&id("france"), &id("spain")));
        assert!(state.are_allied(&id("spain"), &id("france")));
        assert_eq!(state.allies_of(&id("france")), vec![id("spain")]);
        assert_eq!(state.allies_of(&id("spain")), vec![id("france")]);
    }

    #[test]
    fn alliance_room_runs_out_at_the_cap() {
        let mut state = DiplomacyState::default();
        let france = id("france");
        for n in 0..MAX_ALLIANCES {
            assert!(state.has_room_for_alliance(&france), "room after {n} alliances");
            ally(&mut state, "france", &format!("ally_{n}"));
        }
        assert!(!state.has_room_for_alliance(&france));
        assert!(state.has_room_for_alliance(&id("ally_0")), "the cap is per court");
    }

    #[test]
    fn enemies_are_the_other_side_only() {
        let mut state = DiplomacyState::default();
        war(&mut state, &["spain"], &["portugal", "mapuche"]);
        assert!(state.are_at_war(&id("mapuche"), &id("spain")));
        assert!(!state.are_at_war(&id("portugal"), &id("mapuche")));
        assert!(state.share_an_enemy(&id("portugal"), &id("mapuche")));
        assert!(!state.share_an_enemy(&id("portugal"), &id("spain")));
        assert_eq!(state.enemies_of(&id("spain")).len(), 2);
    }

    #[test]
    fn truces_expire_and_never_shorten() {
        let mut state = DiplomacyState::default();
        let (a, b) = (id("austria"), id("bavaria"));
        state.set_truce(&a, &b, 40);
        state.set_truce(&b, &a, 10);
        assert!(state.under_truce(&b, &a, 39), "a later, shorter truce must not cut it short");
        assert!(!state.under_truce(&a, &b, 40));
    }
}
