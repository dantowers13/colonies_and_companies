use crate::data::loader::WorldData;
use anyhow::{bail, Result};

/// Validate referential integrity of all loaded world data.
pub fn validate(world: &WorldData) -> Result<()> {
    validate_faction_capitals(world)?;
    validate_province_sea_zones(world)?;
    validate_province_controllers(world)?;
    validate_sea_zone_adjacency(world)?;
    validate_goods_coverage(world)?;
    log::info!(
        "Data validation passed: {} provinces, {} factions, {} sea zones, {} goods.",
        world.provinces.len(),
        world.factions.len(),
        world.sea_zones.len(),
        world.goods.len(),
    );
    Ok(())
}

fn validate_faction_capitals(world: &WorldData) -> Result<()> {
    for (fid, faction) in &world.factions {
        if !world.provinces.contains_key(&faction.capital) {
            bail!(
                "Faction '{}' has capital '{}' which is not a known province.",
                fid, faction.capital
            );
        }
    }
    Ok(())
}

fn validate_province_sea_zones(world: &WorldData) -> Result<()> {
    for (pid, province) in &world.provinces {
        for szid in &province.sea_zone_access {
            if !world.sea_zones.contains_key(szid) {
                bail!(
                    "Province '{}' references unknown sea zone '{}'.",
                    pid, szid
                );
            }
        }
        if province.has_port && province.sea_zone_access.is_empty() {
            bail!(
                "Province '{}' has_port=true but no sea_zone_access entries.",
                pid
            );
        }
    }
    Ok(())
}

fn validate_province_controllers(world: &WorldData) -> Result<()> {
    for (pid, province) in &world.provinces {
        if let Some(controller) = &province.state.controller {
            if !world.factions.contains_key(controller) {
                bail!(
                    "Province '{}' has unknown controller '{}'.",
                    pid, controller
                );
            }
        }
    }
    Ok(())
}

fn validate_sea_zone_adjacency(world: &WorldData) -> Result<()> {
    for (szid, zone) in &world.sea_zones {
        for adj in &zone.adjacent_zones {
            if !world.sea_zones.contains_key(adj) {
                bail!(
                    "Sea zone '{}' references unknown adjacent zone '{}'.",
                    szid, adj
                );
            }
        }
    }
    Ok(())
}

fn validate_goods_coverage(world: &WorldData) -> Result<()> {
    use crate::model::economy::TradeGood;
    for good in TradeGood::all() {
        if !world.goods.contains_key(good) {
            bail!("Trade good {:?} has no definition in goods.toml.", good);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;

    use crate::data::loader::load_world;

    fn world() -> WorldData {
        load_world(std::path::Path::new("data")).expect("data loads")
    }

    /// The complaint raised once `corrupt` has been at the data.
    fn complaint(corrupt: impl FnOnce(&mut WorldData)) -> String {
        let mut world = world();
        corrupt(&mut world);
        validate(&world).expect_err("corruption must be caught").to_string()
    }

    #[test]
    fn the_shipped_data_is_valid() {
        validate(&world()).expect("data/ is consistent");
    }

    #[test]
    fn an_unknown_capital_is_caught() {
        let msg = complaint(|w| w.factions.get_mut(&fid("france")).unwrap().capital = pid("atlantis"));
        assert!(msg.contains("france") && msg.contains("atlantis"), "{msg}");
    }

    #[test]
    fn an_unknown_sea_zone_is_caught() {
        let msg = complaint(|w| {
            w.provinces.get_mut(&pid("holland")).unwrap().sea_zone_access.push(zid("sea_of_tears"))
        });
        assert!(msg.contains("holland") && msg.contains("sea_of_tears"), "{msg}");
    }

    #[test]
    fn a_port_without_a_sea_is_caught() {
        let msg = complaint(|w| w.provinces.get_mut(&pid("holland")).unwrap().sea_zone_access.clear());
        assert!(msg.contains("has_port"), "{msg}");
    }

    #[test]
    fn an_unknown_controller_is_caught() {
        let msg = complaint(|w| {
            w.provinces.get_mut(&pid("holland")).unwrap().state.controller = Some(fid("narnia"))
        });
        assert!(msg.contains("unknown controller 'narnia'"), "{msg}");
    }

    #[test]
    fn a_zone_bordering_nowhere_is_caught() {
        let msg = complaint(|w| {
            w.sea_zones.get_mut(&zid("north_sea")).unwrap().adjacent_zones.push(zid("styx"))
        });
        assert!(msg.contains("north_sea") && msg.contains("styx"), "{msg}");
    }

    #[test]
    fn a_good_without_a_definition_is_caught() {
        let msg = complaint(|w| {
            w.goods.remove(&crate::TradeGood::Sugar);
        });
        assert!(msg.contains("Sugar"), "{msg}");
    }
}
