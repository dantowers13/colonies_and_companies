use crate::data::adjacency::SubregionAdjacency;
use crate::data::province_adjacency::{Border, BorderCrossing, Pass, ProvinceAdjacency};
use crate::model::geography::{
    CoastalWaters, Hydrology, Lake, ProvinceGeography, Relief, River,
};
use crate::model::economy::{TradeGood, TradeGoodDef};
use crate::model::faction::{DomesticFactions, Faction, FactionId, GovernmentType};
use crate::model::province::{
    EmergingNation, GovernanceType, Province, ProvinceId, ProvinceState, ResourceProduction,
    Terrain, Tier, TransformationType,
};
use crate::model::religion::Faith;
use crate::model::sea_zone::{SeaZone, SeaZoneId};
use crate::simulation::events::EventDef;
use anyhow::{Context, Result};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;

// ── TOML-shaped intermediaries ────────────────────────────────────────────────
// These mirror the TOML file layouts. They're converted to proper model types
// after loading.

#[derive(Debug, Deserialize)]
struct ProvinceFile {
    provinces: Vec<ProvinceRaw>,
}

#[derive(Debug, Deserialize)]
struct ProvinceRaw {
    id: String,
    name: String,
    subregion: String,
    terrain: Terrain,
    climate: crate::model::province::Climate,
    has_coastline: bool,
    has_port: bool,
    #[serde(default)]
    sea_zone_access: Vec<String>,
    #[serde(default)]
    towns: Vec<TownRaw>,
    #[serde(default)]
    emerging_nations: Vec<EmergingNationRaw>,
    // Initial state
    controller: Option<String>,
    governance: GovernanceType,
    /// Thousands of people.
    population: u32,
    development: u8,
    loyalty: f32,
    grievance: f32,
    #[serde(default)]
    enlightenment: f32,
    #[serde(default)]
    garrison: u32,
    #[serde(default)]
    fortification_level: u8,
    dominant_faith: Faith,
}

#[derive(Debug, Deserialize)]
struct TownRaw {
    name: String,
    /// Developed towns have a good (and optionally an output tier, default 1).
    #[serde(default)]
    good: Option<TradeGood>,
    #[serde(default)]
    output: Option<u8>,
    #[serde(default)]
    port: bool,
    /// Port specialisation: "trading", "fishery", or "shipyard".
    #[serde(default)]
    kind: Option<crate::model::province::PortKind>,
}

#[derive(Debug, Deserialize)]
struct EmergingNationRaw {
    name: String,
    transformation_type: TransformationType,
    key_triggers: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct GoodsFile {
    goods: Vec<TradeGoodDefRaw>,
}

#[derive(Debug, Deserialize)]
struct TradeGoodDefRaw {
    good: TradeGood,
    base_price: f32,
    description: String,
    #[serde(default)]
    is_luxury: bool,
    #[serde(default)]
    is_strategic: bool,
}

#[derive(Debug, Deserialize)]
struct SeaZoneFile {
    sea_zones: Vec<SeaZoneRaw>,
}

#[derive(Debug, Deserialize)]
struct SeaZoneRaw {
    id: String,
    name: String,
    #[serde(default)]
    adjacent_zones: Vec<String>,
    #[serde(default = "default_strategic")]
    strategic_value: f32,
    #[serde(default)]
    has_strait: bool,
    #[serde(default)]
    strait_name: Option<String>,
}

fn default_strategic() -> f32 { 0.5 }

#[derive(Debug, Deserialize)]
struct FactionFile {
    factions: Vec<FactionRaw>,
}

#[derive(Debug, Deserialize)]
struct FactionRaw {
    id: String,
    name: String,
    adjective: String,
    government_type: GovernmentType,
    capital: String,
    treasury: f32,
    #[serde(default)]
    debt: f32,
    #[serde(default = "default_stability")]
    stability: f32,
    #[serde(default = "default_stability")]
    prestige: f32,
    #[serde(default)]
    manpower: u32,
    #[serde(default)]
    naval_manpower: u32,
    #[serde(default = "default_aggression")]
    aggression: f32,
    primary_faith: Faith,
    #[serde(default)]
    rivals: Vec<String>,
    #[serde(default = "default_culture")]
    military_culture: crate::model::military::MilitaryCulture,
}

fn default_culture() -> crate::model::military::MilitaryCulture {
    crate::model::military::MilitaryCulture::WesternEuropean
}

fn default_aggression() -> f32 { 0.45 }

fn default_stability() -> f32 { 0.7 }

// ── World data container ──────────────────────────────────────────────────────

/// All loaded world data before it's merged into a GameState.
pub struct WorldData {
    pub provinces: BTreeMap<ProvinceId, Province>,
    pub factions: BTreeMap<FactionId, Faction>,
    pub sea_zones: BTreeMap<SeaZoneId, SeaZone>,
    pub goods: BTreeMap<TradeGood, TradeGoodDef>,
}

// ── Public loader entry point ─────────────────────────────────────────────────

pub fn load_world(data_dir: &Path) -> Result<WorldData> {
    let goods = load_goods(data_dir)?;
    let sea_zones = load_sea_zones(data_dir)?;
    let provinces = load_provinces(data_dir)?;
    let factions = load_factions(data_dir)?;
    Ok(WorldData { provinces, factions, sea_zones, goods })
}

// ── Goods ─────────────────────────────────────────────────────────────────────

fn load_goods(data_dir: &Path) -> Result<BTreeMap<TradeGood, TradeGoodDef>> {
    let path = data_dir.join("goods.toml");
    let raw: String = std::fs::read_to_string(&path)
        .with_context(|| format!("Reading {}", path.display()))?;
    let file: GoodsFile =
        toml::from_str(&raw).with_context(|| format!("Parsing {}", path.display()))?;
    Ok(file
        .goods
        .into_iter()
        .map(|g| {
            (
                g.good,
                TradeGoodDef {
                    good: g.good,
                    base_price: g.base_price,
                    description: g.description,
                    is_luxury: g.is_luxury,
                    is_strategic: g.is_strategic,
                },
            )
        })
        .collect())
}

// ── Sea zones ─────────────────────────────────────────────────────────────────

fn load_sea_zones(data_dir: &Path) -> Result<BTreeMap<SeaZoneId, SeaZone>> {
    let path = data_dir.join("sea_zones.toml");
    let raw = std::fs::read_to_string(&path)
        .with_context(|| format!("Reading {}", path.display()))?;
    let file: SeaZoneFile =
        toml::from_str(&raw).with_context(|| format!("Parsing {}", path.display()))?;
    Ok(file
        .sea_zones
        .into_iter()
        .map(|z| {
            let id = SeaZoneId(z.id.clone());
            let zone = SeaZone {
                id: id.clone(),
                name: z.name,
                adjacent_zones: z.adjacent_zones.into_iter().map(SeaZoneId).collect(),
                strategic_value: z.strategic_value,
                has_strait: z.has_strait,
                strait_name: z.strait_name,
                blockaded_by: None,
            };
            (id, zone)
        })
        .collect())
}

// ── Provinces ─────────────────────────────────────────────────────────────────

fn load_provinces(data_dir: &Path) -> Result<BTreeMap<ProvinceId, Province>> {
    let province_dir = data_dir.join("provinces");
    let mut map = BTreeMap::new();
    for entry in std::fs::read_dir(&province_dir)
        .with_context(|| format!("Reading directory {}", province_dir.display()))?
    {
        let entry = entry?;
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("toml") {
            continue;
        }
        let raw = std::fs::read_to_string(&path)
            .with_context(|| format!("Reading {}", path.display()))?;
        let file: ProvinceFile =
            toml::from_str(&raw).with_context(|| format!("Parsing {}", path.display()))?;
        for p in file.provinces {
            let id = ProvinceId(p.id.clone());
            let province = Province {
                id: id.clone(),
                name: p.name,
                subregion: p.subregion,
                terrain: p.terrain,
                climate: p.climate,
                towns: p
                    .towns
                    .into_iter()
                    .map(|t| {
                        use crate::model::province::PortKind;
                        let production = t.good.map(|good| ResourceProduction {
                            good,
                            output: Tier::new(t.output.unwrap_or(1)),
                        });
                        // A developed port defaults to a trading harbour.
                        let port_kind = if t.port {
                            t.kind.or(production.as_ref().map(|_| PortKind::Trading))
                        } else {
                            None
                        };
                        crate::model::province::Town {
                            name: t.name,
                            production,
                            is_port: t.port,
                            port_kind,
                            // Filled in from the map below, once every
                            // province is loaded.
                            position: None,
                        }
                    })
                    .collect(),
                has_coastline: p.has_coastline,
                has_port: p.has_port,
                sea_zone_access: p.sea_zone_access.into_iter().map(SeaZoneId).collect(),
                emerging_nations: p
                    .emerging_nations
                    .into_iter()
                    .map(|e| EmergingNation {
                        name: e.name,
                        transformation_type: e.transformation_type,
                        key_triggers: e.key_triggers,
                    })
                    .collect(),
                state: ProvinceState {
                    controller: p.controller.map(FactionId),
                    occupier: None,
                    governance: p.governance,
                    population: p.population,
                    development: Tier::new(p.development),
                    loyalty: p.loyalty,
                    grievance: p.grievance,
                    enlightenment: p.enlightenment,
                    garrison: p.garrison,
                    fortification_level: p.fortification_level,
                    dominant_faith: p.dominant_faith,
                    religious_tension: 0.0,
                },
            };
            map.insert(id, province);
        }
    }
    Ok(map)
}

// ── Factions ──────────────────────────────────────────────────────────────────

fn load_factions(data_dir: &Path) -> Result<BTreeMap<FactionId, Faction>> {
    let path = data_dir.join("factions.toml");
    let raw = std::fs::read_to_string(&path)
        .with_context(|| format!("Reading {}", path.display()))?;
    let file: FactionFile =
        toml::from_str(&raw).with_context(|| format!("Parsing {}", path.display()))?;
    Ok(file
        .factions
        .into_iter()
        .map(|f| {
            let id = FactionId(f.id.clone());
            let faction = Faction {
                id: id.clone(),
                name: f.name,
                adjective: f.adjective,
                government_type: f.government_type,
                capital: ProvinceId(f.capital),
                treasury: f.treasury,
                debt: f.debt,
                stability: f.stability,
                prestige: f.prestige,
                domestic_factions: DomesticFactions::default(),
                trade_policies: BTreeMap::new(),
                manpower: f.manpower,
                naval_manpower: f.naval_manpower,
                is_bankrupt: false,
                bankruptcy_ticks: 0,
                reputation: 0.5,
                aggression: f.aggression,
                primary_faith: f.primary_faith,
                rivals: f.rivals.into_iter().map(FactionId).collect(),
                military_culture: f.military_culture,
            };
            (id, faction)
        })
        .collect())
}

// ── Unit templates ────────────────────────────────────────────────────────────

#[derive(Deserialize)]
struct UnitFile {
    units: Vec<crate::model::military::UnitTemplate>,
}

/// Load the historical unit roster from data/units.toml.
pub fn load_units(data_dir: &Path) -> Result<Vec<crate::model::military::UnitTemplate>> {
    let path = data_dir.join("units.toml");
    let raw = std::fs::read_to_string(&path)
        .with_context(|| format!("Reading {}", path.display()))?;
    let file: UnitFile =
        toml::from_str(&raw).with_context(|| format!("Parsing {}", path.display()))?;
    Ok(file.units)
}

#[derive(Deserialize)]
struct ShipFile {
    ships: Vec<crate::model::military::ShipTemplate>,
}

/// Load the naval roster from data/ships.toml.
pub fn load_ships(data_dir: &Path) -> Result<Vec<crate::model::military::ShipTemplate>> {
    let path = data_dir.join("ships.toml");
    let raw = std::fs::read_to_string(&path)
        .with_context(|| format!("Reading {}", path.display()))?;
    let file: ShipFile =
        toml::from_str(&raw).with_context(|| format!("Parsing {}", path.display()))?;
    Ok(file.ships)
}

// ── Events ────────────────────────────────────────────────────────────────────

#[derive(Deserialize)]
struct EventFile {
    events: Vec<EventDef>,
}

// ── Adjacency ─────────────────────────────────────────────────────────────────

#[derive(Deserialize)]
struct AdjacencyFile {
    land_borders: Vec<BorderPair>,
}

#[derive(Deserialize)]
struct BorderPair {
    a: String,
    b: String,
}

pub fn load_adjacency(data_dir: &Path) -> Result<SubregionAdjacency> {
    let path = data_dir.join("adjacency.toml");
    let raw = std::fs::read_to_string(&path)
        .with_context(|| format!("Reading {}", path.display()))?;
    let file: AdjacencyFile =
        toml::from_str(&raw).with_context(|| format!("Parsing {}", path.display()))?;
    Ok(SubregionAdjacency::from_pairs(
        file.land_borders.into_iter().map(|p| (p.a, p.b)),
    ))
}

#[derive(Deserialize)]
struct ProvinceBorderFile {
    #[serde(default)]
    borders: Vec<ProvinceBorder>,
}

#[derive(Deserialize)]
struct ProvinceBorder {
    a: String,
    b: String,
    km: f32,
    /// Absent in maps generated before the physical feature layers existed.
    #[serde(default)]
    crossing: BorderCrossing,
    #[serde(default)]
    saddle_m: i32,
    #[serde(default)]
    mean_m: i32,
    #[serde(default = "default_passability")]
    passability: f32,
    #[serde(default)]
    passes: Vec<Pass>,
}

fn default_passability() -> f32 {
    1.0
}

/// Load the province-level land border graph derived from the map raster.
///
/// A missing file is not an error: the campaign falls back to the coarse
/// subregion graph, which is how it worked before the map existed. Anything
/// else would make the engine unbuildable without first running mapgen.
pub fn load_province_adjacency(data_dir: &Path) -> Result<ProvinceAdjacency> {
    let path = data_dir.join("map").join("province_adjacency.toml");
    if !path.exists() {
        log::warn!(
            "{} not found — falling back to subregion adjacency. \
             Run `cargo run --release -p mapgen -- build` to generate it.",
            path.display()
        );
        return Ok(ProvinceAdjacency::default());
    }
    let raw = std::fs::read_to_string(&path)
        .with_context(|| format!("Reading {}", path.display()))?;
    let file: ProvinceBorderFile =
        toml::from_str(&raw).with_context(|| format!("Parsing {}", path.display()))?;
    Ok(ProvinceAdjacency::from_borders(file.borders.into_iter().map(|b| {
        let border = Border {
            // Overwritten per direction by `from_borders`.
            to: ProvinceId(b.b.clone()),
            km: b.km,
            crossing: b.crossing,
            saddle_m: b.saddle_m,
            mean_m: b.mean_m,
            passability: b.passability,
            passes: b.passes,
        };
        (ProvinceId(b.a), ProvinceId(b.b), border)
    })))
}

// ── Events ────────────────────────────────────────────────────────────────────

/// Load all event definitions from data/events/*.toml
pub fn load_events(data_dir: &Path) -> Result<Vec<EventDef>> {
    let events_dir = data_dir.join("events");
    let mut all = Vec::new();

    for entry in std::fs::read_dir(&events_dir)
        .with_context(|| format!("Reading {}", events_dir.display()))?
    {
        let entry = entry?;
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("toml") {
            continue;
        }
        let raw = std::fs::read_to_string(&path)
            .with_context(|| format!("Reading {}", path.display()))?;
        let file: EventFile = toml::from_str(&raw)
            .with_context(|| format!("Parsing {}", path.display()))?;
        all.extend(file.events);
    }

    Ok(all)
}

// ── Derived geography ─────────────────────────────────────────────────────────

#[derive(Deserialize)]
struct GeographyFile {
    #[serde(default)]
    province: Vec<GeographyEntry>,
}

#[derive(Deserialize)]
struct GeographyEntry {
    id: String,
    #[serde(default)]
    area_km2: f64,
    #[serde(default)]
    centroid: [f64; 2],
    #[serde(default)]
    elevation_mean_m: i32,
    #[serde(default)]
    elevation_max_m: i32,
    #[serde(default)]
    elevation_min_m: i32,
    #[serde(default)]
    ruggedness_m: i32,
    #[serde(default)]
    highland_share: f32,
    #[serde(default)]
    offshore_depth_m: i32,
    #[serde(default)]
    shelf_km2: f64,
}

/// Load the per-province geography measured off the map raster.
///
/// Missing is not an error, for the same reason the adjacency file's absence is
/// not: the engine has to build on a checkout where mapgen has never run.
/// Everything then reads as flat and shelfless, which is wrong but harmless.
pub fn load_province_geography(
    data_dir: &Path,
) -> Result<BTreeMap<ProvinceId, ProvinceGeography>> {
    let path = data_dir.join("map").join("province_geometry.toml");
    if !path.exists() {
        log::warn!("{} not found — no relief or coastal data.", path.display());
        return Ok(BTreeMap::new());
    }
    let raw = std::fs::read_to_string(&path)
        .with_context(|| format!("Reading {}", path.display()))?;
    let file: GeographyFile =
        toml::from_str(&raw).with_context(|| format!("Parsing {}", path.display()))?;

    Ok(file
        .province
        .into_iter()
        .map(|p| {
            (
                ProvinceId(p.id),
                ProvinceGeography {
                    area_km2: p.area_km2,
                    centroid_lat: p.centroid[0],
                    centroid_lon: p.centroid[1],
                    relief: Relief {
                        mean_m: p.elevation_mean_m,
                        max_m: p.elevation_max_m,
                        min_m: p.elevation_min_m,
                        ruggedness_m: p.ruggedness_m,
                        highland_share: p.highland_share,
                    },
                    waters: CoastalWaters {
                        mean_depth_m: p.offshore_depth_m,
                        shelf_km2: p.shelf_km2,
                    },
                },
            )
        })
        .collect())
}

#[derive(Deserialize)]
struct RiverFile {
    #[serde(default)]
    rivers: Vec<RiverEntry>,
}

#[derive(Deserialize)]
struct RiverEntry {
    name: String,
    #[serde(default)]
    length_km: f64,
    #[serde(default)]
    source_m: i32,
    #[serde(default)]
    provinces: Vec<String>,
    #[serde(default)]
    navigable_provinces: usize,
    #[serde(default)]
    mouth: Option<String>,
}

#[derive(Deserialize)]
struct LakeFile {
    #[serde(default)]
    lakes: Vec<LakeEntry>,
}

#[derive(Deserialize)]
struct LakeEntry {
    name: String,
    #[serde(default)]
    area_km2: f64,
    #[serde(default)]
    surface_m: i32,
    #[serde(default)]
    shore: Vec<String>,
}

/// Load the rivers and lakes as routes.
pub fn load_hydrology(data_dir: &Path) -> Result<Hydrology> {
    let map_dir = data_dir.join("map");

    let rivers = match std::fs::read_to_string(map_dir.join("rivers.toml")) {
        Ok(raw) => {
            let file: RiverFile =
                toml::from_str(&raw).with_context(|| "Parsing data/map/rivers.toml")?;
            file.rivers
                .into_iter()
                .map(|r| River {
                    name: r.name,
                    length_km: r.length_km,
                    provinces: r.provinces.into_iter().map(ProvinceId).collect(),
                    navigable_provinces: r.navigable_provinces,
                    mouth: r.mouth.map(ProvinceId),
                    source_m: r.source_m,
                })
                .collect()
        }
        Err(_) => Vec::new(),
    };

    let lakes = match std::fs::read_to_string(map_dir.join("lakes.toml")) {
        Ok(raw) => {
            let file: LakeFile =
                toml::from_str(&raw).with_context(|| "Parsing data/map/lakes.toml")?;
            file.lakes
                .into_iter()
                .map(|l| Lake {
                    name: l.name,
                    area_km2: l.area_km2,
                    surface_m: l.surface_m,
                    shore: l.shore.into_iter().map(ProvinceId).collect(),
                })
                .collect()
        }
        Err(_) => Vec::new(),
    };

    Ok(Hydrology::new(rivers, lakes))
}

// ── Settlement positions ──────────────────────────────────────────────────────

#[derive(Deserialize)]
struct TownPositionFile {
    #[serde(default)]
    towns: Vec<TownPosition>,
}

#[derive(Deserialize)]
struct TownPosition {
    province: String,
    name: String,
    lat: f64,
    lon: f64,
}

/// Give every town its position on the map.
///
/// Positions live apart from the province data because they are derived — a
/// gazetteer lookup or a placement, regenerated whenever the map changes —
/// while the towns themselves are authored. They are merged onto the loaded
/// provinces here so that everything downstream sees one `Town`.
///
/// Returns how many towns were placed. A missing file is not an error: the
/// engine has to build on a checkout where mapgen has never run, and a town
/// with no position simply cannot be drawn.
pub fn apply_town_positions(
    data_dir: &Path,
    provinces: &mut BTreeMap<ProvinceId, Province>,
) -> Result<usize> {
    let path = data_dir.join("map").join("towns.toml");
    if !path.exists() {
        log::warn!("{} not found — towns have no positions.", path.display());
        return Ok(0);
    }
    let raw = std::fs::read_to_string(&path)
        .with_context(|| format!("Reading {}", path.display()))?;
    let file: TownPositionFile =
        toml::from_str(&raw).with_context(|| format!("Parsing {}", path.display()))?;

    let mut placed = 0;
    for entry in file.towns {
        let Some(province) = provinces.get_mut(&ProvinceId(entry.province)) else {
            continue;
        };
        if let Some(town) = province.towns.iter_mut().find(|t| t.name == entry.name) {
            town.position = Some([entry.lat, entry.lon]);
            placed += 1;
        }
    }
    Ok(placed)
}
