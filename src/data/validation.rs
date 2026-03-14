use crate::data::loader::WorldData;
use crate::model::province::ProvinceId;
use crate::model::faction::FactionId;
use crate::model::sea_zone::SeaZoneId;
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
