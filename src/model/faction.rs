use crate::model::economy::TradePolicy;
use crate::model::economy::TradeGood;
use crate::model::province::ProvinceId;
use crate::model::religion::Faith;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

// ── Identifiers ───────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct FactionId(pub String);

impl std::fmt::Display for FactionId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

// ── Government types ──────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GovernmentType {
    AbsoluteMonarchy,
    ConstitutionalMonarchy,
    Republic,
    TribalConfederacy,
    TheocraticState,
    MerchantRepublic,
    MilitaryJunta,
    IndigenousChiefdom,
    PirateHaven,
    CharterCompany,
}

impl GovernmentType {
    /// Autocratic governments resist Enlightenment spread to policy.
    pub fn is_autocratic(self) -> bool {
        matches!(
            self,
            GovernmentType::AbsoluteMonarchy
                | GovernmentType::TheocraticState
                | GovernmentType::MilitaryJunta
        )
    }

    /// How much administrative centralisation bonus this government provides.
    pub fn admin_efficiency(self) -> f32 {
        match self {
            GovernmentType::AbsoluteMonarchy => 1.2,
            GovernmentType::ConstitutionalMonarchy => 1.0,
            GovernmentType::Republic => 0.95,
            GovernmentType::MerchantRepublic => 1.1,
            GovernmentType::TribalConfederacy => 0.7,
            GovernmentType::IndigenousChiefdom => 0.65,
            GovernmentType::TheocraticState => 0.9,
            GovernmentType::MilitaryJunta => 1.05,
            GovernmentType::PirateHaven => 0.5,
            GovernmentType::CharterCompany => 0.8,
        }
    }

    /// Multiplier on the base war declaration probability.
    /// Reflects how readily this government type pursues military expansion.
    pub fn war_aggression_modifier(self) -> f32 {
        match self {
            GovernmentType::MilitaryJunta => 1.5,
            GovernmentType::PirateHaven => 1.4,
            GovernmentType::AbsoluteMonarchy => 1.3,
            GovernmentType::TheocraticState => 1.2,
            GovernmentType::TribalConfederacy => 1.1,
            GovernmentType::IndigenousChiefdom => 1.0,
            GovernmentType::ConstitutionalMonarchy => 0.9,
            GovernmentType::Republic => 0.8,
            GovernmentType::CharterCompany => 0.75,
            GovernmentType::MerchantRepublic => 0.65,
        }
    }

    /// What government emerges after a successful revolution in the capital.
    ///
    /// `enlightenment` is the capital province's enlightenment penetration —
    /// higher Enlightenment pushes outcomes toward republics and constitutional
    /// government; lower Enlightenment sees one autocracy replaced by another.
    pub fn after_revolution(self, enlightenment: f32) -> GovernmentType {
        use GovernmentType::*;
        match self {
            // Absolute monarchies crack toward constitutional rule if the
            // population has Enlightenment ideas; otherwise just a new dynasty
            AbsoluteMonarchy if enlightenment > 0.55 => ConstitutionalMonarchy,
            AbsoluteMonarchy => AbsoluteMonarchy,

            // Constitutional monarchies pushed further by radical Enlightenment
            ConstitutionalMonarchy if enlightenment > 0.65 => Republic,
            ConstitutionalMonarchy => AbsoluteMonarchy, // reactionary coup

            // Republics rarely stay republican after a coup without strong civic culture
            Republic if enlightenment > 0.45 => Republic,
            Republic => MilitaryJunta, // strongman fills the vacuum

            // Theocracy overthrown → secular strongman or new absolutism
            TheocraticState if enlightenment > 0.50 => ConstitutionalMonarchy,
            TheocraticState => AbsoluteMonarchy,

            // Junta liberalises under pressure from below
            MilitaryJunta if enlightenment > 0.40 => ConstitutionalMonarchy,
            MilitaryJunta => MilitaryJunta, // different officers, same system

            // Merchant oligarchy overthrown by broader coalition
            MerchantRepublic if enlightenment > 0.50 => Republic,
            MerchantRepublic => AbsoluteMonarchy,

            // Tribal structures reshuffle rather than transform
            TribalConfederacy => TribalConfederacy,
            IndigenousChiefdom => IndigenousChiefdom,

            // Company charter revoked by uprising
            CharterCompany => Republic,

            // Pirates just get a new captain
            PirateHaven => PirateHaven,
        }
    }

    /// Whether this government type ideologically conflicts with another,
    /// increasing the chance of war.
    pub fn ideological_tension(self, other: GovernmentType) -> f32 {
        use GovernmentType::*;
        match (self, other) {
            // Republics are historically reluctant to fight each other
            (Republic | MerchantRepublic, Republic | MerchantRepublic) => 0.5,
            // Autocracies tend to find republics threatening
            (AbsoluteMonarchy | MilitaryJunta, Republic | MerchantRepublic) => 1.3,
            // Theocracies push against secular or rival-faith governments
            (TheocraticState, Republic | MerchantRepublic | ConstitutionalMonarchy) => 1.2,
            _ => 1.0,
        }
    }
}

// ── Domestic factions ─────────────────────────────────────────────────────────

/// The internal power blocs within a government.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DomesticGroup {
    Aristocracy,
    Bourgeoisie,
    Clergy,
    Military,
    ColonialInterest,
    Reformers,
    Radicals,
    Peasantry,
    MerchantClass,
}

/// Influence score (0.0–1.0) of each domestic group within a faction.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DomesticFactions {
    pub scores: BTreeMap<DomesticGroup, f32>,
}

impl DomesticFactions {
    pub fn influence_of(&self, group: DomesticGroup) -> f32 {
        *self.scores.get(&group).unwrap_or(&0.0)
    }

    pub fn dominant_group(&self) -> Option<DomesticGroup> {
        self.scores
            .iter()
            .max_by(|a, b| a.1.partial_cmp(b.1).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(g, _)| *g)
    }
}

impl Default for DomesticFactions {
    fn default() -> Self {
        let mut scores = BTreeMap::new();
        scores.insert(DomesticGroup::Aristocracy, 0.3);
        scores.insert(DomesticGroup::Military, 0.25);
        scores.insert(DomesticGroup::Clergy, 0.2);
        scores.insert(DomesticGroup::Bourgeoisie, 0.15);
        scores.insert(DomesticGroup::Peasantry, 0.1);
        DomesticFactions { scores }
    }
}

// ── Faction ───────────────────────────────────────────────────────────────────

/// A playable or AI-controlled political entity.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Faction {
    pub id: FactionId,
    pub name: String,
    pub adjective: String,
    pub government_type: GovernmentType,
    pub capital: ProvinceId,
    /// Current treasury in gold units.
    pub treasury: f32,
    /// Outstanding debt (accrues interest each turn).
    pub debt: f32,
    /// Overall political stability 0.0–1.0.
    pub stability: f32,
    /// International prestige 0.0–1.0 (affects diplomacy).
    pub prestige: f32,
    /// Domestic power balance.
    pub domestic_factions: DomesticFactions,
    /// Trade policies per good.
    pub trade_policies: BTreeMap<TradeGood, TradePolicy>,
    /// Manpower pool available for army recruitment.
    pub manpower: u32,
    /// Naval manpower.
    pub naval_manpower: u32,
    /// Whether this faction is currently bankrupt.
    pub is_bankrupt: bool,
    /// How many ticks this faction has been continuously bankrupt.
    /// Drives the exponential stability decay — short bankruptcy is painful but
    /// survivable; a decade of insolvency triggers uprisings and collapse.
    pub bankruptcy_ticks: u32,
    /// Diplomatic reputation −1.0 (oath-breaker) to 1.0 (honourable).
    pub reputation: f32,
    /// Base militarism / expansionist drive (0.0 = pacifist, 1.0 = highly aggressive).
    pub aggression: f32,
    /// State religion — affects war likelihood with faiths of different traditions.
    pub primary_faith: Faith,
    /// Historical rivals: factions this faction is much more likely to go to war with.
    pub rivals: Vec<FactionId>,
}

impl Faction {
    /// Annual interest on debt as a fraction of treasury.
    pub fn debt_interest_rate(&self) -> f32 {
        if self.is_bankrupt { 0.15 } else { 0.05 }
    }

    pub fn can_declare_war(&self) -> bool {
        !self.is_bankrupt && self.stability > 0.2
    }

    pub fn effective_admin_efficiency(&self) -> f32 {
        self.government_type.admin_efficiency() * self.stability
    }
}
