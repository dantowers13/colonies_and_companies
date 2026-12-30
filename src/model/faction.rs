use crate::model::economy::TradePolicy;
use crate::model::economy::TradeGood;
use crate::model::province::ProvinceId;
use crate::model::religion::Faith;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

// ── Identifiers ───────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct FactionId(pub String);

impl FactionId {
    /// Convert a human-readable faction name into a snake_case ID.
    /// "Republic of Haiti" → `republic_of_haiti`
    pub fn from_name(name: &str) -> Self {
        let slug = name
            .chars()
            .map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { '_' })
            .collect::<String>();
        // Collapse consecutive underscores and trim leading/trailing ones
        let slug = slug
            .split('_')
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("_");
        FactionId(slug)
    }
}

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
    /// Which unit roster this faction recruits from.
    #[serde(default = "default_military_culture")]
    pub military_culture: crate::model::military::MilitaryCulture,
}

fn default_military_culture() -> crate::model::military::MilitaryCulture {
    crate::model::military::MilitaryCulture::WesternEuropean
}

// ── Haven micro-states ────────────────────────────────────────────────────────

/// The set of "haven" micro-states: single-province, tiny-population polities
/// (San Marino, Andorra, Monaco, Ragusa, Malta…) whose survival rests on the
/// neutral services they provide — banking, refuge, discreet diplomacy — that
/// both sides of any war want to keep. Havens neither declare wars nor have
/// wars declared on them, and their trade earns a neutral-flag premium.
///
/// A deliberate touch of gameplay over strict realism: it keeps the map's
/// smallest states out of absurd wars and gives them a distinct role.
pub fn haven_states(
    provinces: &std::collections::BTreeMap<crate::model::province::ProvinceId, crate::model::province::Province>,
) -> std::collections::BTreeSet<FactionId> {
    use std::collections::BTreeMap;
    // (province count, smallest population in thousands) per controller
    let mut tally: BTreeMap<&FactionId, (u32, u32)> = BTreeMap::new();
    for p in provinces.values() {
        if let Some(owner) = &p.state.controller {
            let e = tally.entry(owner).or_insert((0, u32::MAX));
            e.0 += 1;
            e.1 = e.1.min(p.state.population);
        }
    }
    tally
        .into_iter()
        .filter(|(_, (count, pop))| *count == 1 && *pop < 150)
        .map(|(fid, _)| fid.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;
    use crate::model::province::{
        Climate, GovernanceType, Province, ProvinceId, ProvinceState, Terrain, Tier,
    };
    use crate::model::religion::Faith;
    use std::collections::BTreeMap;

    fn province(id: &str, controller: &str, population: u32) -> Province {
        Province {
            id: ProvinceId(id.into()),
            name: id.into(),
            subregion: "test".into(),
            terrain: Terrain::Plains,
            climate: Climate::Temperate,
            towns: vec![],
            has_coastline: false,
            has_port: false,
            sea_zone_access: vec![],
            emerging_nations: vec![],
            state: ProvinceState {
                controller: Some(FactionId(controller.into())),
                occupier: None,
                governance: GovernanceType::CoreTerritory,
                population,
                development: Tier::new(2),
                loyalty: 0.8,
                grievance: 0.1,
                enlightenment: 0.0,
                garrison: 0,
                fortification_level: 0,
                dominant_faith: Faith::Catholic,
                religious_tension: 0.0,
            },
        }
    }

    #[test]
    fn haven_is_single_tiny_province() {
        let mut provinces = BTreeMap::new();
        provinces.insert(ProvinceId("sm".into()), province("sm", "san_marino", 100));
        // Two-province minor: not a haven even if both tiny
        provinces.insert(ProvinceId("c1".into()), province("c1", "courland_like", 100));
        provinces.insert(ProvinceId("c2".into()), province("c2", "courland_like", 100));
        // Single province but substantial population: a real state, fair game
        provinces.insert(ProvinceId("w".into()), province("w", "wallachia_like", 300));

        let havens = haven_states(&provinces);
        assert!(havens.contains(&FactionId("san_marino".into())));
        assert!(!havens.contains(&FactionId("courland_like".into())));
        assert!(!havens.contains(&FactionId("wallachia_like".into())));
    }

    #[test]
    fn revolution_absolute_to_constitutional_with_enlightenment() {
        assert_eq!(
            GovernmentType::AbsoluteMonarchy.after_revolution(0.6),
            GovernmentType::ConstitutionalMonarchy
        );
    }

    #[test]
    fn revolution_absolute_stays_absolute_without_enlightenment() {
        assert_eq!(
            GovernmentType::AbsoluteMonarchy.after_revolution(0.3),
            GovernmentType::AbsoluteMonarchy
        );
    }

    #[test]
    fn revolution_constitutional_to_republic_with_high_enlightenment() {
        assert_eq!(
            GovernmentType::ConstitutionalMonarchy.after_revolution(0.7),
            GovernmentType::Republic
        );
    }

    #[test]
    fn revolution_constitutional_reactionary_coup_without_enlightenment() {
        assert_eq!(
            GovernmentType::ConstitutionalMonarchy.after_revolution(0.3),
            GovernmentType::AbsoluteMonarchy
        );
    }

    #[test]
    fn revolution_republic_falls_to_junta_without_civic_culture() {
        assert_eq!(
            GovernmentType::Republic.after_revolution(0.2),
            GovernmentType::MilitaryJunta
        );
    }

    #[test]
    fn revolution_charter_company_always_becomes_republic() {
        assert_eq!(
            GovernmentType::CharterCompany.after_revolution(0.0),
            GovernmentType::Republic
        );
        assert_eq!(
            GovernmentType::CharterCompany.after_revolution(1.0),
            GovernmentType::Republic
        );
    }

    #[test]
    fn revolution_tribal_stays_tribal() {
        assert_eq!(
            GovernmentType::TribalConfederacy.after_revolution(0.9),
            GovernmentType::TribalConfederacy
        );
        assert_eq!(
            GovernmentType::IndigenousChiefdom.after_revolution(0.9),
            GovernmentType::IndigenousChiefdom
        );
    }

    #[test]
    fn war_aggression_ordering() {
        // Junta should be more aggressive than merchant republic
        assert!(
            GovernmentType::MilitaryJunta.war_aggression_modifier()
                > GovernmentType::MerchantRepublic.war_aggression_modifier()
        );
    }

    #[test]
    fn republics_dont_escalate_against_each_other() {
        let tension = GovernmentType::Republic.ideological_tension(GovernmentType::MerchantRepublic);
        assert!(tension < 1.0, "republics should not escalate vs each other");
    }

    #[test]
    fn autocracy_escalates_against_republics() {
        let tension = GovernmentType::AbsoluteMonarchy.ideological_tension(GovernmentType::Republic);
        assert!(tension > 1.0, "autocracy should escalate vs republics");
    }

    #[test]
    fn faction_ids_are_clean_slugs() {
        for (name, slug) in [
            ("Republic of Haiti", "republic_of_haiti"),
            ("  Gran   Colombia ", "gran_colombia"),
            ("Hudson's Bay Company", "hudson_s_bay_company"),
            ("Duchies of Modena & Parma", "duchies_of_modena_parma"),
            ("", ""),
        ] {
            assert_eq!(FactionId::from_name(name), FactionId(slug.into()));
        }
    }

    #[test]
    fn a_haven_needs_one_province_under_150k() {
        use crate::model::province::ProvinceId;
        let havens = |population: u32, provinces: usize| {
            let map: BTreeMap<ProvinceId, _> = (0..provinces)
                .map(|i| {
                    let mut p = a_province(&format!("p{i}"), "r", Some("tiny"));
                    p.state.population = population;
                    (p.id.clone(), p)
                })
                .collect();
            haven_states(&map).contains(&fid("tiny"))
        };
        assert!(havens(149, 1));
        assert!(!havens(150, 1), "150k is too many");
        assert!(!havens(4, 2), "two provinces is an empire");
    }

    #[test]
    fn ungoverned_land_is_nobodys_haven() {
        let mut p = a_province("empty", "r", None);
        p.state.population = 5;
        assert!(haven_states(&BTreeMap::from([(p.id.clone(), p)])).is_empty());
    }

    #[test]
    fn revolutions_follow_enlightenment() {
        use GovernmentType::*;
        for (old, enlightenment, new) in [
            (Republic, 0.5, Republic),
            (TheocraticState, 0.6, ConstitutionalMonarchy),
            (TheocraticState, 0.2, AbsoluteMonarchy),
            (MilitaryJunta, 0.5, ConstitutionalMonarchy),
            (MilitaryJunta, 0.2, MilitaryJunta),
            (MerchantRepublic, 0.6, Republic),
            (MerchantRepublic, 0.2, AbsoluteMonarchy),
            (PirateHaven, 1.0, PirateHaven),
        ] {
            assert_eq!(old.after_revolution(enlightenment), new, "{old:?} at {enlightenment}");
        }
    }

    #[test]
    fn theocracies_distrust_secular_rule_but_not_each_other() {
        use GovernmentType::*;
        assert!(TheocraticState.ideological_tension(Republic) > 1.0);
        assert_eq!(TheocraticState.ideological_tension(TheocraticState), 1.0);
    }

    #[test]
    fn bankrupts_borrow_dearer() {
        let mut f = a_faction("spain", "madrid");
        let sound = f.debt_interest_rate();
        f.is_bankrupt = true;
        assert!(f.debt_interest_rate() > sound);
    }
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
