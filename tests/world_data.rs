//! The world of 1680, as shipped in `data/`.
//!
//! Two kinds of test. Consistency: every name the files use means something.
//! And history: the world is recognisably 1680. Facts already checked against
//! the map live in `map_adjacency.rs`.

use colonies_and_companies::model::military::MilitaryCulture;
use colonies_and_companies::model::province::GovernanceType;
use colonies_and_companies::model::religion::Faith;
use colonies_and_companies::simulation::military::available_templates;
use colonies_and_companies::{FactionId, GameState, GovernmentType, ProvinceId, TradeGood};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::LazyLock;

static WORLD: LazyLock<GameState> =
    LazyLock::new(|| GameState::new_campaign(Path::new("data"), 1).expect("campaign loads"));

fn owner(province: &str) -> Option<&'static str> {
    WORLD.provinces[&ProvinceId(province.into())].state.controller.as_ref().map(|f| f.0.as_str())
}

fn faction(id: &str) -> &'static colonies_and_companies::Faction {
    &WORLD.factions[&FactionId(id.into())]
}

fn population(province: &str) -> u32 {
    WORLD.provinces[&ProvinceId(province.into())].state.population
}

fn producers(good: TradeGood) -> BTreeSet<&'static str> {
    WORLD.provinces.values().filter(|p| p.produces(good)).map(|p| p.id.0.as_str()).collect()
}

// ── Consistency ───────────────────────────────────────────────────────────────

#[test]
fn every_faction_holds_its_own_capital() {
    for f in WORLD.factions.values() {
        assert!(WORLD.provinces[&f.capital].is_controlled_by(&f.id), "{} does not hold {}", f.name, f.capital);
    }
}

#[test]
fn every_rival_exists_and_nobody_is_their_own() {
    for f in WORLD.factions.values() {
        for rival in &f.rivals {
            assert!(WORLD.factions.contains_key(rival), "{} has unknown rival {rival}", f.name);
            assert_ne!(rival, &f.id);
        }
    }
}

#[test]
fn ports_are_on_the_coast_and_have_a_port_town() {
    for p in WORLD.provinces.values().filter(|p| p.has_port) {
        assert!(p.has_coastline, "{} has a port and no coast", p.id);
        assert!(p.towns.iter().any(|t| t.is_port), "{} has a port and no port town", p.id);
    }
}

#[test]
fn every_province_has_between_four_and_ten_distinct_towns() {
    for p in WORLD.provinces.values() {
        let names: BTreeSet<_> = p.towns.iter().map(|t| &t.name).collect();
        assert!((4..=10).contains(&p.towns.len()), "{}: {}", p.id, p.towns.len());
        assert_eq!(names.len(), p.towns.len(), "{} repeats a town", p.id);
    }
}

#[test]
fn every_province_knows_what_it_could_become() {
    for p in WORLD.provinces.values() {
        assert!(!p.emerging_nations.is_empty(), "{} has no emerging nation", p.id);
    }
}

#[test]
fn opening_shares_are_shares() {
    for p in WORLD.provinces.values() {
        for share in [p.state.loyalty, p.state.grievance, p.state.enlightenment] {
            assert!((0.0..=1.0).contains(&share), "{}", p.id);
        }
        assert!(p.state.population > 0, "{} is empty", p.id);
    }
    for f in WORLD.factions.values() {
        for share in [f.stability, f.prestige, f.aggression] {
            assert!((0.0..=1.0).contains(&share), "{}", f.name);
        }
    }
}

#[test]
fn nobody_opens_in_revolt_or_in_debt() {
    for p in WORLD.provinces.values() {
        assert!(p.uprising_risk(None) < 0.25, "{} opens on the brink", p.id);
        assert!(p.independence_risk() < 0.72, "{} opens in crisis", p.id);
        assert!(p.state.occupier.is_none());
    }
    assert!(WORLD.factions.values().all(|f| !f.is_bankrupt && f.treasury > 0.0));
    assert_eq!(WORLD.active_war_count(), 0);
}

#[test]
fn event_ids_are_unique_and_windows_fall_inside_the_campaign() {
    use colonies_and_companies::simulation::events::TriggerCondition::TurnRange;
    let mut ids = BTreeSet::new();
    for e in &WORLD.event_defs {
        assert!(ids.insert(&e.id), "{} is defined twice", e.id);
        if let TurnRange { min_tick, max_tick } = e.trigger {
            assert!(min_tick <= max_tick && min_tick < 560, "{} can never fire", e.id);
        }
        assert!(e.chance.is_none_or(|c| c > 0.0 && c <= 1.0), "{}", e.id);
    }
}

#[test]
fn unit_and_ship_rosters_are_well_formed() {
    let mut ids = BTreeSet::new();
    for u in &WORLD.unit_templates {
        assert!(ids.insert(u.id.as_str()), "{} twice", u.id);
        assert!(u.from <= u.until && u.power > 0.0 && u.gold_cost > 0.0 && u.men > 0, "{}", u.id);
        assert!(u.factions.iter().all(|f| WORLD.factions.contains_key(&FactionId(f.clone()))), "{}", u.id);
    }
    for s in &WORLD.ship_templates {
        assert!(ids.insert(s.id.as_str()), "{} twice", s.id);
        assert!(s.from <= s.until && s.power > 0.0 && s.gold_cost > 0.0 && s.crew > 0, "{}", s.id);
        assert!(s.factions.iter().all(|f| WORLD.factions.contains_key(&FactionId(f.clone()))), "{}", s.id);
    }
}

#[test]
fn straits_are_named() {
    for z in WORLD.sea_zones.values() {
        assert_eq!(z.has_strait, z.strait_name.is_some(), "{}", z.id);
    }
}

// ── History ───────────────────────────────────────────────────────────────────

#[test]
fn the_colonial_empires_hold_what_they_held() {
    for (province, expected) in [
        ("virginia_maryland", "england"),
        ("jamaica", "england"),
        ("canada_new_france", "france"),
        ("saint_domingue", "france"),
        ("central_mexico", "spain"),
        ("upper_peru_potosi", "spain"),
        ("philippines", "spain"),
        ("ne_brazil_bahia_pernambuco", "portugal"),
        ("ndongo_angola", "portugal"),
        ("java_dutch_voc", "voc"),
        ("khoikhoi_lands_cape", "voc"),
        ("tortuga", "pirate_republic"),
    ] {
        assert_eq!(owner(province), Some(expected), "{province}");
    }
}

#[test]
fn the_habsburg_and_ottoman_line_runs_through_hungary() {
    assert_eq!(owner("royal_hungary"), Some("habsburg"));
    assert_eq!(owner("ottoman_hungary"), Some("ottoman"));
}

#[test]
fn indigenous_nations_hold_their_own_land() {
    for (province, nation) in [
        ("haudenosaunee_confederacy", "haudenosaunee"),
        ("cherokee_s_appalachia", "cherokee"),
        ("comancheria", "comanche"),
        ("mapuche_araucania", "mapuche"),
        ("aotearoa_new_zealand", "maori"),
        ("greenland", "kalaallit"),
    ] {
        assert_eq!(owner(province), Some(nation), "{province}");
    }
}

#[test]
fn the_pueblos_have_just_thrown_the_spanish_out() {
    assert_eq!(owner("spanish_new_mexico"), Some("pueblo"), "the Revolt of 1680");
}

#[test]
fn scotland_is_its_own_kingdom_and_ireland_is_not() {
    assert_eq!(owner("lowland_scotland"), Some("scotland"));
    for province in ["leinster", "munster", "connacht", "ulster"] {
        assert_eq!(owner(province), Some("england"), "{province}");
    }
}

#[test]
fn colonies_are_overseas_and_homelands_are_not() {
    for (province, colonial) in [
        ("jamaica", true),
        ("central_mexico", true),
        ("java_dutch_voc", true),
        ("ile_de_france", false),
        ("jiangnan_lower_yangtze", false),
        ("delhi_upper_doab", false),
    ] {
        assert_eq!(WORLD.provinces[&ProvinceId(province.into())].is_colonial(), colonial, "{province}");
    }
}

#[test]
fn ottoman_vassals_are_vassals() {
    for province in ["wallachia", "moldavia", "transylvania", "crimea", "algiers", "tunis"] {
        let p = &WORLD.provinces[&ProvinceId(province.into())];
        assert_eq!(p.state.governance, GovernanceType::VassalTributary, "{province}");
    }
}

#[test]
fn capitals_are_where_they_were() {
    for (id, capital) in [
        ("england", "london_southeast_england"),
        ("france", "ile_de_france"),
        ("ottoman", "rumelia_thrace"),
        ("qing", "zhili_northern_china"),
        ("mughal", "delhi_upper_doab"),
        ("russia", "muscovy"),
        ("habsburg", "austria"),
        ("safavid", "isfahan_central_persia"),
        ("netherlands", "holland"),
    ] {
        assert_eq!(faction(id).capital.0, capital, "{id}");
    }
}

#[test]
fn governments_and_faiths_fit_the_century() {
    use GovernmentType::*;
    for (id, government, faith) in [
        ("france", AbsoluteMonarchy, Faith::Catholic),
        ("netherlands", MerchantRepublic, Faith::Calvinist),
        ("venice", MerchantRepublic, Faith::Catholic),
        ("england", AbsoluteMonarchy, Faith::Anglican),
        ("ottoman", TheocraticState, Faith::Sunni),
        ("safavid", TheocraticState, Faith::Shia),
        ("russia", AbsoluteMonarchy, Faith::Orthodox),
        ("haudenosaunee", TribalConfederacy, Faith::Animist),
        ("pirate_republic", PirateHaven, Faith::Syncretic),
    ] {
        let f = faction(id);
        assert_eq!((f.government_type, f.primary_faith), (government, faith), "{id}");
    }
}

#[test]
fn asia_outweighs_europe() {
    let total = |id: &str| -> u32 {
        WORLD.provinces.values()
            .filter(|p| p.is_controlled_by(&FactionId(id.into())))
            .map(|p| p.state.population)
            .sum()
    };
    assert!(total("qing") > 4 * total("france"), "China dwarfs any European state");
    assert!(total("mughal") > 2 * total("france"));
    assert!((15_000..30_000).contains(&total("france")), "France has some 20 million: {}k", total("france"));
}

#[test]
fn the_colonies_have_barely_begun() {
    assert!(population("new_england") < 100 && population("canada_new_france") < 20);
    assert!(population("central_mexico") > 20 * population("new_england"));
    assert!(population("barbados") > population("jamaica"), "sugar came to Barbados first");
}

#[test]
fn the_world_holds_about_half_a_billion() {
    let total: u64 = WORLD.provinces.values().map(|p| p.state.population as u64).sum();
    assert!((400_000..650_000).contains(&total), "{total}k");
}

#[test]
fn tea_is_asian_and_so_far_only_asian() {
    let tea = producers(TradeGood::Tea);
    assert!(tea.contains("fujian_south_coast") && tea.contains("guangdong_canton"));
    for p in tea {
        let region = &WORLD.provinces[&ProvinceId(p.into())].subregion;
        assert!(region == "China" || region.starts_with("SE Asia"), "tea in {p}");
    }
}

#[test]
fn coffee_comes_from_yemen_and_sugar_from_the_caribbean() {
    assert!(producers(TradeGood::Coffee).contains("yemen"));
    let sugar = producers(TradeGood::Sugar);
    for island in ["barbados", "jamaica", "saint_domingue", "martinique_guadeloupe"] {
        assert!(sugar.contains(island), "{island}");
    }
}

#[test]
fn silver_comes_from_mexico_and_peru_and_furs_from_the_north() {
    let metals = producers(TradeGood::PreciousMetals);
    assert!(metals.contains("upper_peru_potosi") && metals.contains("northern_mexico_mining_frontier"));
    let furs = producers(TradeGood::Furs);
    assert!(furs.contains("hudson_bay_territory") && furs.contains("central_siberia"));
}

#[test]
fn six_naval_bases_open_as_shipyards() {
    let yards: BTreeSet<&str> = WORLD.provinces.values()
        .filter(|p| p.shipyard_count() > 0)
        .map(|p| p.id.0.as_str())
        .collect();
    let expected = ["brittany", "london_southeast_england", "murcia", "provence", "rumelia_thrace", "sweden"];
    assert_eq!(yards, BTreeSet::from(expected));
}

#[test]
fn colonial_cities_not_yet_founded_are_waiting_undeveloped() {
    let town = |province: &str, name: &str| {
        WORLD.provinces[&ProvinceId(province.into())].towns.iter().find(|t| t.name == name)
            .unwrap_or_else(|| panic!("{name} is missing from {province}"))
    };
    assert!(!town("western_bengal", "Calcutta").is_developed(), "founded 1690");
    assert!(town("coromandel_coast", "Madras").is_developed(), "founded 1639");
}

#[test]
fn every_faction_can_raise_troops_all_century() {
    for f in WORLD.factions.values() {
        for year in 1680..=1820 {
            let roster = available_templates(&WORLD.unit_templates, f.military_culture, year, &f.id.0);
            assert!(!roster.is_empty(), "{} has nobody to recruit in {year}", f.name);
        }
    }
}

#[test]
fn armies_fight_in_their_own_tradition() {
    use MilitaryCulture::*;
    for (id, culture) in [
        ("france", WesternEuropean),
        ("russia", EasternEuropean),
        ("ottoman", IslamicGunpowder),
        ("mughal", SouthAsian),
        ("qing", EastAsian),
        ("kalmyk", SteppeNomad),
        ("comanche", IndigenousAmerican),
        ("benin", African),
    ] {
        assert_eq!(faction(id).military_culture, culture, "{id}");
    }
}
