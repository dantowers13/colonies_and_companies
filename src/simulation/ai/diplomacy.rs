use super::{Decision, DecisionContext};
use crate::model::diplomacy::{RelationStatus, Treaty, TreatyType};
use crate::model::faction::FactionId;
use crate::simulation::turn::TickResult;
use crate::GameState;
use rand::rngs::SmallRng;

// ── Seek defensive alliance ───────────────────────────────────────────────────

struct SeekAlliance {
    actor: FactionId,
    partner: FactionId,
}

impl Decision for SeekAlliance {
    fn score(&self, ctx: &DecisionContext) -> f32 {
        let partner = match ctx.factions.get(&self.partner) {
            Some(f) => f,
            None => return 0.0,
        };

        // Never ally with a declared rival or current enemy
        if ctx.actor.rivals.contains(&self.partner)
            || ctx.diplomacy.are_at_war(ctx.actor_id, &self.partner)
            || ctx.diplomacy.are_allied(ctx.actor_id, &self.partner)
        {
            return 0.0;
        }

        // Only seek allies when genuinely threatened: active wars, low stability,
        // or a mutual rival (someone who threatens both of us)
        let has_mutual_threat = ctx.actor.rivals.iter().any(|rival| {
            partner.rivals.contains(rival)
                || ctx.diplomacy.are_at_war(rival, &self.partner)
        });
        let under_pressure =
            ctx.actor_war_count > 0 || ctx.actor.stability < 0.55 || has_mutual_threat;
        if !under_pressure {
            return 0.0;
        }

        // Partner must be solvent and stable — a bankrupt ally is a liability
        if partner.is_bankrupt || partner.stability < 0.50 {
            return 0.0;
        }

        // Both courts must have a promise left to give.
        if !ctx.diplomacy.has_room_for_alliance(ctx.actor_id)
            || !ctx.diplomacy.has_room_for_alliance(&self.partner)
        {
            return 0.0;
        }

        // Urgency scales with number of shared rivals
        let shared_rivals = ctx
            .actor
            .rivals
            .iter()
            .filter(|r| partner.rivals.contains(r))
            .count() as f32;

        // Coalition urgency: both of us are fighting the same power right
        // now — the strongest reason two states ever had to combine.
        let coalition_bonus = if ctx.diplomacy.share_an_enemy(ctx.actor_id, &self.partner) {
            0.5
        } else {
            0.0
        };

        0.3 + shared_rivals * 0.2 + coalition_bonus
    }

    fn execute(
        self: Box<Self>,
        state: &mut GameState,
        result: &mut TickResult,
        _rng: &mut SmallRng,
    ) {
        // Several alliances can be chosen in one tick, all scored against the
        // same snapshot. Check again: an earlier signature may have used up
        // the last promise.
        if !state.diplomacy.has_room_for_alliance(&self.actor)
            || !state.diplomacy.has_room_for_alliance(&self.partner)
        {
            return;
        }
        let treaty_id = state.diplomacy.next_treaty_id();
        let treaty = Treaty {
            id: treaty_id.clone(),
            treaty_type: TreatyType::DefensiveAlliance,
            parties: vec![self.actor.clone(), self.partner.clone()],
            signed_turn: state.date.absolute_tick(),
            expires_turn: None,
            annual_subsidy: 0.0,
        };
        state.diplomacy.treaties.insert(treaty_id, treaty);

        // Update bilateral relation
        let key = if self.actor <= self.partner {
            (self.actor.clone(), self.partner.clone())
        } else {
            (self.partner.clone(), self.actor.clone())
        };
        let rel = state.diplomacy.relations.entry(key).or_default();
        rel.status = RelationStatus::Allied;
        rel.opinion = rel.opinion.saturating_add(30).min(100);

        let actor_name = state.factions.get(&self.actor).map(|f| f.name.as_str()).unwrap_or("?");
        let partner_name = state.factions.get(&self.partner).map(|f| f.name.as_str()).unwrap_or("?");
        result.log(format!(
            "  [DIPLO] {} and {} form a defensive alliance.",
            actor_name, partner_name
        ));
    }

    fn label(&self) -> String {
        format!("seeks defensive alliance with {}", self.partner)
    }
}

// ── Offer protection ──────────────────────────────────────────────────────────

/// A great power extends a formal guarantee over a neighbouring micro-state
/// (Poland over Courland, France over Monaco). The protector gains prestige;
/// anyone attacking the protectorate fights the protector.
struct OfferProtection {
    actor: FactionId,
    target: FactionId,
}

impl Decision for OfferProtection {
    fn score(&self, ctx: &DecisionContext) -> f32 {
        // A background ambition of stable, solvent great powers.
        if ctx.actor.is_bankrupt || ctx.actor.stability < 0.5 || ctx.actor_war_count > 0 {
            return 0.0;
        }
        0.12 + ctx.actor.prestige * 0.1
    }

    fn execute(
        self: Box<Self>,
        state: &mut GameState,
        result: &mut TickResult,
        _rng: &mut SmallRng,
    ) {
        let treaty_id = state.diplomacy.next_treaty_id();
        let treaty = Treaty {
            id: treaty_id.clone(),
            treaty_type: TreatyType::Guarantee,
            // Directional: parties[0] protects parties[1].
            parties: vec![self.actor.clone(), self.target.clone()],
            signed_turn: state.date.absolute_tick(),
            expires_turn: None,
            annual_subsidy: 0.0,
        };
        state.diplomacy.treaties.insert(treaty_id, treaty);

        let key = if self.actor <= self.target {
            (self.actor.clone(), self.target.clone())
        } else {
            (self.target.clone(), self.actor.clone())
        };
        let rel = state.diplomacy.relations.entry(key).or_default();
        rel.status = RelationStatus::Protectorate;
        rel.opinion = rel.opinion.saturating_add(20).min(100);

        if let Some(f) = state.factions.get_mut(&self.actor) {
            f.prestige = (f.prestige + 0.03).min(1.0);
        }

        let actor_name = state.factions.get(&self.actor).map(|f| f.name.as_str()).unwrap_or("?");
        let target_name = state.factions.get(&self.target).map(|f| f.name.as_str()).unwrap_or("?");
        result.log(format!(
            "  [DIPLO] {} takes {} under its protection.",
            actor_name, target_name
        ));
    }

    fn label(&self) -> String {
        format!("offers protection to {}", self.target)
    }
}

// ── Improve relations ─────────────────────────────────────────────────────────

struct ImproveRelations {
    actor: FactionId,
    target: FactionId,
}

impl Decision for ImproveRelations {
    fn score(&self, ctx: &DecisionContext) -> f32 {
        let rel = ctx.diplomacy.relation(ctx.actor_id, &self.target);
        // Only worthwhile if relations are hostile or we want to build toward ally
        match rel.status {
            RelationStatus::HostileNeutral if rel.opinion < -20 => 0.25,
            RelationStatus::Neutral if ctx.actor.rivals.contains(&self.target) => 0.0, // don't appease rivals
            RelationStatus::FriendlyNeutral => 0.1, // nudge toward alliance
            _ => 0.0,
        }
    }

    fn execute(
        self: Box<Self>,
        state: &mut GameState,
        _result: &mut TickResult,
        _rng: &mut SmallRng,
    ) {
        let key = if self.actor <= self.target {
            (self.actor.clone(), self.target.clone())
        } else {
            (self.target.clone(), self.actor.clone())
        };
        let rel = state.diplomacy.relations.entry(key).or_default();
        rel.opinion = (rel.opinion + 5).min(100);
        // Upgrade status if opinion crosses thresholds
        rel.status = opinion_to_status(rel.opinion);
    }

    fn label(&self) -> String {
        format!("improves relations with {}", self.target)
    }
}

/// The peacetime standing an opinion earns. Opinion alone never makes an
/// alliance or a war: those take a treaty or a declaration.
fn opinion_to_status(opinion: i32) -> RelationStatus {
    match opinion {
        20.. => RelationStatus::FriendlyNeutral,
        -19..=19 => RelationStatus::Neutral,
        _ => RelationStatus::HostileNeutral,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;
    use crate::data::adjacency::SubregionAdjacency;
    use crate::model::diplomacy::{DiplomacyState, MAX_ALLIANCES};
    use crate::model::faction::{DomesticFactions, GovernmentType};
    use crate::model::province::ProvinceId;
    use crate::model::religion::Faith;
    use std::collections::BTreeMap;

    fn make_faction(id: &str, rivals: Vec<FactionId>, stability: f32) -> crate::model::faction::Faction {
        crate::model::faction::Faction {
            id: FactionId(id.into()),
            name: id.into(),
            adjective: id.into(),
            government_type: GovernmentType::AbsoluteMonarchy,
            capital: ProvinceId("cap".into()),
            treasury: 500.0,
            debt: 0.0,
            stability,
            prestige: 0.5,
            domestic_factions: DomesticFactions::default(),
            trade_policies: BTreeMap::new(),
            manpower: 1000,
            naval_manpower: 0,
            is_bankrupt: false,
            bankruptcy_ticks: 0,
            reputation: 0.5,
            aggression: 0.3,
            primary_faith: Faith::Catholic,
            rivals,
            military_culture: crate::model::military::MilitaryCulture::WesternEuropean,
        }
    }

    #[test]
    fn seek_alliance_blocked_for_rivals() {
        let actor_id = FactionId("france".into());
        let rival_id = FactionId("england".into());
        let actor = make_faction("france", vec![rival_id.clone()], 0.7);
        let partner = make_faction("england", Vec::new(), 0.7);
        let mut factions = BTreeMap::new();
        factions.insert(actor_id.clone(), actor.clone());
        factions.insert(rival_id.clone(), partner);
        let diplomacy = DiplomacyState::default();
        let provinces = BTreeMap::new();
        let adjacency = SubregionAdjacency::default();
        let ctx = DecisionContext {
            actor_id: &actor_id, actor: &actor, provinces: &provinces,
            factions: &factions, diplomacy: &diplomacy, adjacency: &adjacency,
            armies: &[], fleets: &[], tick: 0, actor_provinces: Vec::new(), actor_war_count: 0,
        };
        let decision = SeekAlliance { actor: actor_id.clone(), partner: rival_id.clone() };
        assert_eq!(decision.score(&ctx), 0.0, "should never ally with a declared rival");
    }

    fn war_between(a: &str, b: &str, diplomacy: &mut DiplomacyState) {
        use crate::model::diplomacy::{CasusBelli, War};
        let id = diplomacy.next_war_id();
        diplomacy.wars.insert(
            id.clone(),
            War {
                id,
                name: format!("{a} vs {b}"),
                attackers: vec![FactionId(a.into())],
                defenders: vec![FactionId(b.into())],
                started_turn: 0,
                casus_belli: CasusBelli::BalanceOfPower,
                war_score: 0,
            },
        );
    }

    #[test]
    fn shared_enemy_boosts_alliance_score() {
        // Portugal and the Mapuche are both at war with Spain: strangers,
        // but coalition partners.
        let actor_id = FactionId("portugal".into());
        let partner_id = FactionId("mapuche".into());
        let actor = make_faction("portugal", Vec::new(), 0.7);
        let partner = make_faction("mapuche", Vec::new(), 0.7);
        let spain = make_faction("spain", Vec::new(), 0.7);
        let mut factions = BTreeMap::new();
        factions.insert(actor_id.clone(), actor.clone());
        factions.insert(partner_id.clone(), partner);
        factions.insert(FactionId("spain".into()), spain);

        let mut diplomacy = DiplomacyState::default();
        war_between("spain", "portugal", &mut diplomacy);
        war_between("spain", "mapuche", &mut diplomacy);

        let provinces = BTreeMap::new();
        let adjacency = SubregionAdjacency::default();
        let ctx = DecisionContext {
            actor_id: &actor_id, actor: &actor, provinces: &provinces,
            factions: &factions, diplomacy: &diplomacy, adjacency: &adjacency,
            armies: &[], fleets: &[], tick: 0, actor_provinces: Vec::new(), actor_war_count: 1,
        };
        let decision = SeekAlliance { actor: actor_id.clone(), partner: partner_id.clone() };
        let score = decision.score(&ctx);
        assert!(
            score >= 0.8,
            "joint war against Spain should make the alliance urgent (score={score})"
        );
    }

    #[test]
    fn coalition_candidate_generated_despite_distance() {
        // No provinces at all → definitely not geographic neighbours; the
        // shared enemy alone must produce the alliance candidate.
        let actor_id = FactionId("portugal".into());
        let actor = make_faction("portugal", Vec::new(), 0.7);
        let partner = make_faction("mapuche", Vec::new(), 0.7);
        let spain = make_faction("spain", Vec::new(), 0.7);
        let mut factions = BTreeMap::new();
        factions.insert(actor_id.clone(), actor.clone());
        factions.insert(FactionId("mapuche".into()), partner);
        factions.insert(FactionId("spain".into()), spain);

        let mut diplomacy = DiplomacyState::default();
        war_between("spain", "portugal", &mut diplomacy);
        war_between("spain", "mapuche", &mut diplomacy);

        let provinces = BTreeMap::new();
        let adjacency = SubregionAdjacency::default();
        // tick chosen to pass the every-4-ticks diplomacy gate for "portugal" (len 8 % 4 == 0)
        let ctx = DecisionContext {
            actor_id: &actor_id, actor: &actor, provinces: &provinces,
            factions: &factions, diplomacy: &diplomacy, adjacency: &adjacency,
            armies: &[], fleets: &[], tick: 0, actor_provinces: Vec::new(), actor_war_count: 1,
        };
        let candidates = candidates(&ctx);
        let has_mapuche_alliance = candidates
            .iter()
            .any(|c| c.label().contains("mapuche") && c.label().contains("alliance"));
        assert!(
            has_mapuche_alliance,
            "shared enemy must allow an alliance candidate across any distance"
        );
    }

    /// A court with `n` allies already on its books.
    fn with_allies(diplomacy: &mut DiplomacyState, court: &str, n: usize) {
        for i in 0..n {
            let ally = format!("{court}_ally_{i}");
            let key = (FactionId(court.into()), FactionId(ally));
            diplomacy.relations.entry(key).or_default().status = RelationStatus::Allied;
        }
    }

    /// France's appetite for a Spanish alliance against their common rival,
    /// Austria, given how many allies each already has.
    fn score_with_existing_allies(french: usize, spanish: usize) -> f32 {
        let actor_id = FactionId("france".into());
        let partner_id = FactionId("spain".into());
        let rival = FactionId("austria".into());
        let actor = make_faction("france", vec![rival.clone()], 0.7);
        let mut factions = BTreeMap::new();
        factions.insert(actor_id.clone(), actor.clone());
        factions.insert(partner_id.clone(), make_faction("spain", vec![rival], 0.7));
        let mut diplomacy = DiplomacyState::default();
        with_allies(&mut diplomacy, "france", french);
        with_allies(&mut diplomacy, "spain", spanish);
        let provinces = BTreeMap::new();
        let adjacency = SubregionAdjacency::default();
        let ctx = DecisionContext {
            actor_id: &actor_id, actor: &actor, provinces: &provinces,
            factions: &factions, diplomacy: &diplomacy, adjacency: &adjacency,
            armies: &[], fleets: &[], tick: 0, actor_provinces: Vec::new(), actor_war_count: 0,
        };
        SeekAlliance { actor: actor_id.clone(), partner: partner_id }.score(&ctx)
    }

    #[test]
    fn alliance_cap_binds_both_courts() {
        assert!(score_with_existing_allies(MAX_ALLIANCES - 1, MAX_ALLIANCES - 1) > 0.0);
        assert_eq!(score_with_existing_allies(MAX_ALLIANCES, 0), 0.0, "actor is full");
        assert_eq!(score_with_existing_allies(0, MAX_ALLIANCES), 0.0, "partner is full");
    }

    #[test]
    fn alliances_signed_in_one_tick_cannot_overshoot_the_cap() {
        // Everyone scored France while it still had one promise left.
        let mut state = GameState::new_campaign(std::path::Path::new("data"), 5).expect("loads");
        let france = FactionId("france".into());
        with_allies(&mut state.diplomacy, "france", MAX_ALLIANCES - 1);
        let mut rng = rand::SeedableRng::seed_from_u64(1);
        let treaties_before = state.diplomacy.treaties.len();
        for suitor in ["portugal", "sweden", "venice"] {
            Box::new(SeekAlliance { actor: FactionId(suitor.into()), partner: france.clone() })
                .execute(&mut state, &mut TickResult::default(), &mut rng);
        }
        assert_eq!(state.diplomacy.allies_of(&france).len(), MAX_ALLIANCES);
        assert_eq!(state.diplomacy.treaties.len(), treaties_before + 1, "refusals sign nothing");
    }

    #[test]
    fn opinion_alone_makes_neither_alliances_nor_wars() {
        for opinion in -100..=100 {
            let status = opinion_to_status(opinion);
            assert!(
                !matches!(status, RelationStatus::Allied | RelationStatus::AtWar),
                "opinion {opinion} gave {status:?}"
            );
        }
        assert_eq!(opinion_to_status(20), RelationStatus::FriendlyNeutral);
        assert_eq!(opinion_to_status(19), RelationStatus::Neutral);
        assert_eq!(opinion_to_status(-19), RelationStatus::Neutral);
        assert_eq!(opinion_to_status(-20), RelationStatus::HostileNeutral);
    }

    #[test]
    fn seek_alliance_positive_when_mutual_threat() {
        let actor_id = FactionId("france".into());
        let partner_id = FactionId("spain".into());
        let shared_rival = FactionId("austria".into());
        let actor = make_faction("france", vec![shared_rival.clone()], 0.7);
        let partner = make_faction("spain", vec![shared_rival.clone()], 0.7);
        let rival_faction = make_faction("austria", Vec::new(), 0.7);
        let mut factions = BTreeMap::new();
        factions.insert(actor_id.clone(), actor.clone());
        factions.insert(partner_id.clone(), partner);
        factions.insert(shared_rival.clone(), rival_faction);
        let diplomacy = DiplomacyState::default();
        let provinces = BTreeMap::new();
        let adjacency = SubregionAdjacency::default();
        let ctx = DecisionContext {
            actor_id: &actor_id, actor: &actor, provinces: &provinces,
            factions: &factions, diplomacy: &diplomacy, adjacency: &adjacency,
            armies: &[], fleets: &[], tick: 0, actor_provinces: Vec::new(), actor_war_count: 0,
        };
        let decision = SeekAlliance { actor: actor_id.clone(), partner: partner_id.clone() };
        let score = decision.score(&ctx);
        assert!(score > 0.0, "should seek alliance when sharing a mutual threat (score={})", score);
    }

    #[test]
    fn an_ally_must_be_sound_and_the_need_real() {
        let score = |edit: fn(&mut crate::model::faction::Faction, &mut crate::model::faction::Faction)| {
            let mut state = world_1680();
            let (a, b) = (fid("portugal"), fid("venice"));
            let (mut pa, mut pb) = (a_faction("portugal", "portugal"), a_faction("venice", "republic_of_venice"));
            pa.stability = 0.5;
            edit(&mut pa, &mut pb);
            state.factions.insert(a.clone(), pa);
            state.factions.insert(b.clone(), pb);
            let ctx = DecisionContext::new(&a, &state).unwrap();
            SeekAlliance { actor: a.clone(), partner: b }.score(&ctx)
        };
        assert!(score(|_, _| {}) > 0.0, "a shaky state looks for friends");
        assert_eq!(score(|a, _| a.stability = 0.9), 0.0, "a secure one does not");
        assert_eq!(score(|_, b| b.is_bankrupt = true), 0.0);
        assert_eq!(score(|_, b| b.stability = 0.4), 0.0);
    }

    #[test]
    fn taking_a_state_under_protection_signs_a_one_way_guarantee() {
        let mut state = world_1680();
        let prestige = state.factions[&fid("france")].prestige;
        Box::new(OfferProtection { actor: fid("france"), target: fid("monaco") }).execute(
            &mut state,
            &mut TickResult::default(),
            &mut seeded(1),
        );
        let treaty = state.diplomacy.treaties.values().next().unwrap();
        assert_eq!(treaty.treaty_type, TreatyType::Guarantee);
        assert_eq!(treaty.parties, [fid("france"), fid("monaco")]);
        assert_eq!(state.diplomacy.relation(&fid("monaco"), &fid("france")).status, RelationStatus::Protectorate);
        assert!(state.factions[&fid("france")].prestige > prestige);
    }

    #[test]
    fn protection_is_offered_by_secure_powers_at_peace() {
        let score = |edit: fn(&mut GameState)| {
            let mut state = world_1680();
            edit(&mut state);
            let france = fid("france");
            let ctx = DecisionContext::new(&france, &state).unwrap();
            OfferProtection { actor: france.clone(), target: fid("monaco") }.score(&ctx)
        };
        assert!(score(|s| s.factions.get_mut(&fid("france")).unwrap().stability = 0.7) > 0.0);
        assert_eq!(score(|s| s.factions.get_mut(&fid("france")).unwrap().stability = 0.4), 0.0);
        assert_eq!(score(|s| s.factions.get_mut(&fid("france")).unwrap().is_bankrupt = true), 0.0);
        assert_eq!(score(|s| { start_war(&mut s.diplomacy, "spain", "france"); }), 0.0);
    }

    #[test]
    fn havens_make_no_military_pacts() {
        let mut state = world_1680();
        start_war(&mut state.diplomacy, "spain", "monaco");
        start_war(&mut state.diplomacy, "spain", "france");
        let france = fid("france");
        for tick in 0..4 {
            state.date = crate::GameDate { year: 1680, season: crate::Season::Spring };
            (0..tick).for_each(|_| state.date.advance());
            let ctx = DecisionContext::new(&france, &state).unwrap();
            assert!(
                !candidates(&ctx).iter().any(|c| c.label() == "seeks defensive alliance with monaco"),
                "a shared enemy does not end Monaco's neutrality"
            );
        }
    }

    #[test]
    fn patience_thaws_a_hostile_neighbour() {
        let mut state = world_1680();
        let key = (fid("france"), fid("spain"));
        let relation = state.diplomacy.relations.entry(key.clone()).or_default();
        (relation.opinion, relation.status) = (-40, RelationStatus::HostileNeutral);
        let improve = || Box::new(ImproveRelations { actor: fid("spain"), target: fid("france") });
        improve().execute(&mut state, &mut TickResult::default(), &mut seeded(1));
        assert_eq!(state.diplomacy.relations[&key].opinion, -35, "either side of the pair, one relation");
        for _ in 0..100 {
            improve().execute(&mut state, &mut TickResult::default(), &mut seeded(1));
        }
        let relation = &state.diplomacy.relations[&key];
        assert_eq!((relation.opinion, relation.status), (100, RelationStatus::FriendlyNeutral));
    }
}

// ── Candidate generation ──────────────────────────────────────────────────────

pub fn candidates(ctx: &DecisionContext) -> Vec<Box<dyn Decision>> {
    // Diplomacy is evaluated only every 4 ticks per faction to avoid O(n²)
    // candidate explosion and noisy alliance spam every season.
    if ctx.tick % 4 != (ctx.actor_id.0.len() % 4) as u32 {
        return Vec::new();
    }

    let mut out: Vec<Box<dyn Decision>> = Vec::new();

    // Haven micro-states stay out of military pacts on either side —
    // armed neutrality is the service they sell.
    let havens = crate::model::faction::haven_states(ctx.provinces);
    let actor_is_haven = havens.contains(ctx.actor_id);

    // Province counts per faction, for spotting protectable micro-states.
    let mut province_counts: std::collections::BTreeMap<&FactionId, usize> =
        std::collections::BTreeMap::new();
    for p in ctx.provinces.values() {
        if let Some(c) = &p.state.controller {
            *province_counts.entry(c).or_insert(0) += 1;
        }
    }
    let actor_provinces = province_counts.get(ctx.actor_id).copied().unwrap_or(0);

    // States already under someone's guarantee.
    let protected: std::collections::BTreeSet<&FactionId> = ctx
        .diplomacy
        .treaties
        .values()
        .filter(|t| t.treaty_type == TreatyType::Guarantee)
        .filter_map(|t| t.parties.get(1))
        .collect();

    for fid in ctx.factions.keys() {
        if fid == ctx.actor_id {
            continue;
        }
        if ctx.diplomacy.are_at_war(ctx.actor_id, fid) {
            continue;
        }

        // Great powers extend protection over unclaimed neighbouring
        // micro-states (1–2 provinces).
        let target_provinces = province_counts.get(fid).copied().unwrap_or(0);
        if actor_provinces >= 5
            && ctx.actor.treasury > 800.0
            && (1..=2).contains(&target_provinces)
            && !protected.contains(fid)
            && crate::simulation::war::are_geographic_neighbors(
                ctx.actor_id,
                fid,
                ctx.provinces,
                ctx.adjacency,
            )
        {
            out.push(Box::new(OfferProtection {
                actor: ctx.actor_id.clone(),
                target: fid.clone(),
            }));
        }

        // A mutual-defence pact is only meaningful between powers that could
        // actually come to each other's aid — land neighbours or navally
        // connected states — UNLESS both are already fighting the same enemy:
        // a shared war makes coalition partners of strangers (Portugal and
        // the Mapuche would gladly coordinate against a common Spain).
        let pact_eligible = !actor_is_haven && !havens.contains(fid);
        let reachable = pact_eligible
            && crate::simulation::war::are_geographic_neighbors(
                ctx.actor_id,
                fid,
                ctx.provinces,
                ctx.adjacency,
            );
        if reachable || (pact_eligible && ctx.diplomacy.share_an_enemy(ctx.actor_id, fid)) {
            out.push(Box::new(SeekAlliance {
                actor: ctx.actor_id.clone(),
                partner: fid.clone(),
            }));
        }

        out.push(Box::new(ImproveRelations {
            actor: ctx.actor_id.clone(),
            target: fid.clone(),
        }));
    }

    out
}
