//! Godot (gdext) binding layer over the `colonies_and_companies` engine.
//!
//! The pure engine crate knows nothing about Godot. This crate is the single
//! seam where the two meet: it wraps [`GameState`] in a Godot node and exposes
//! the same operations the CLI `play` command drives.
//!
//! ## Boundary contract
//!
//! Two shapes cross the seam, chosen per payload:
//!
//! * **Scalars** (tick counters, treasury, province counts) return as Godot
//!   primitives from `#[func]` methods — cheap, typed, no allocation.
//! * **Rich per-tick view data** (the faction table, province lists, the
//!   market) crosses as a JSON string built here and parsed in GDScript with
//!   `JSON.parse_string`. `GameState` already derives `Serialize`, so this
//!   needs no new engine code and stays in lockstep with the model.
//!
//! GDScript usage:
//! ```gdscript
//! var sim := ColoniesSim.new()
//! sim.new_campaign("res://data", 42)   # or an absolute path in exports
//! sim.advance_tick()
//! var world: Dictionary = JSON.parse_string(sim.world_snapshot_json())
//! ```

use colonies_and_companies::{FactionId, GameState};
use godot::prelude::*;
use std::path::PathBuf;

/// A stable, distinct RGB colour for a faction, derived from its id. There are
/// no authored faction colours in the data yet; when there are, swap this for a
/// lookup. The hash is spread across the colour cube so neighbours differ, and
/// kept clear of the near-black reserved for ocean/uncontrolled land.
fn faction_colour(id: &str) -> [u8; 3] {
    // FNV-1a over the id, then the same odd-multiply bijection the raster uses
    // to scatter provinces — good enough to tell empires apart at a glance.
    let mut h: u32 = 0x811C_9DC5;
    for b in id.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    let c = h.wrapping_mul(0x9E_3779) & 0x00FF_FFFF;
    let mut rgb = [(c >> 16) as u8, (c >> 8) as u8, c as u8];
    // Keep every channel bright enough that no faction reads as ocean.
    for ch in rgb.iter_mut() {
        *ch = (*ch / 2).saturating_add(64);
    }
    rgb
}

struct ColoniesExtension;

#[gdextension]
unsafe impl ExtensionLibrary for ColoniesExtension {}

/// A Godot node owning one campaign. Attach it to a scene (or `.new()` it) and
/// call `new_campaign` / `advance_tick` / the query methods.
#[derive(GodotClass)]
#[class(base=Node)]
struct ColoniesSim {
    base: Base<Node>,
    /// `None` until `new_campaign` or `load` succeeds.
    game: Option<GameState>,
}

#[godot_api]
impl INode for ColoniesSim {
    fn init(base: Base<Node>) -> Self {
        Self { base, game: None }
    }
}

#[godot_api]
impl ColoniesSim {
    /// Start a fresh 1680 campaign from the TOML world under `data_dir`.
    /// Returns true on success; on failure logs the error and leaves the node
    /// without a campaign.
    #[func]
    fn new_campaign(&mut self, data_dir: GString, seed: i64) -> bool {
        let path = PathBuf::from(data_dir.to_string());
        match GameState::new_campaign(&path, seed as u64) {
            Ok(g) => {
                self.game = Some(g);
                true
            }
            Err(e) => {
                godot_error!("new_campaign failed: {e:#}");
                false
            }
        }
    }

    /// Advance one seasonal tick and return the tick's narrative as JSON:
    /// `{"year":1681,"season":"Summer","events":[...],"log":[...]}`. The `log`
    /// is the engine's own per-tick story (battles, revolts, foundings…) and
    /// `events` are the ids of any anchored/conditional events that fired.
    /// Returns "null" if no campaign is loaded or the tick failed — the caller
    /// should stop auto-advancing on "null".
    #[func]
    fn advance_tick(&mut self) -> GString {
        let Some(g) = self.game.as_mut() else {
            godot_error!("advance_tick called before new_campaign/load");
            return "null".into();
        };
        match g.advance_tick() {
            Ok(tr) => {
                let payload = serde_json::json!({
                    "year": g.date.year,
                    "season": format!("{:?}", g.date.season),
                    "events": tr.events_fired,
                    "log": tr.log,
                });
                GString::from(payload.to_string().as_str())
            }
            Err(e) => {
                godot_error!("advance_tick failed: {e:#}");
                "null".into()
            }
        }
    }

    /// Save the campaign to a RON file. Returns true on success.
    #[func]
    fn save(&self, path: GString) -> bool {
        let Some(g) = self.game.as_ref() else {
            godot_error!("save called before new_campaign/load");
            return false;
        };
        match g.save(&PathBuf::from(path.to_string())) {
            Ok(()) => true,
            Err(e) => {
                godot_error!("save failed: {e:#}");
                false
            }
        }
    }

    /// Load a campaign saved with `save`. Returns true on success.
    #[func]
    fn load(&mut self, path: GString) -> bool {
        match GameState::load(&PathBuf::from(path.to_string())) {
            Ok(g) => {
                self.game = Some(g);
                true
            }
            Err(e) => {
                godot_error!("load failed: {e:#}");
                false
            }
        }
    }

    /// True once a campaign is loaded.
    #[func]
    fn is_ready(&self) -> bool {
        self.game.is_some()
    }

    // ── Scalar queries ──────────────────────────────────────────────────────

    /// Current year (0 if no campaign).
    #[func]
    fn year(&self) -> i64 {
        self.game.as_ref().map_or(0, |g| g.date.year as i64)
    }

    /// Current season name ("Spring"/"Summer"/"Autumn"/"Winter"), "" if none.
    #[func]
    fn season(&self) -> GString {
        let s = self
            .game
            .as_ref()
            .map(|g| format!("{:?}", g.date.season))
            .unwrap_or_default();
        GString::from(s.as_str())
    }

    /// Number of active wars.
    #[func]
    fn active_war_count(&self) -> i64 {
        self.game.as_ref().map_or(0, |g| g.active_war_count() as i64)
    }

    /// Number of provinces controlled by the given faction id.
    #[func]
    fn province_count(&self, faction_id: GString) -> i64 {
        let Some(g) = self.game.as_ref() else { return 0 };
        g.province_count(&FactionId(faction_id.to_string())) as i64
    }

    // ── JSON view payloads ──────────────────────────────────────────────────

    /// A compact JSON snapshot of the whole world for the current tick: date,
    /// every faction with its headline stats and controlled-province count, and
    /// the active-war count. Parse with `JSON.parse_string` in GDScript.
    #[func]
    fn world_snapshot_json(&self) -> GString {
        let Some(g) = self.game.as_ref() else {
            return "null".into();
        };

        let factions: Vec<serde_json::Value> = g
            .factions
            .values()
            .map(|f| {
                serde_json::json!({
                    "id": f.id.0,
                    "name": f.name,
                    "government": format!("{:?}", f.government_type),
                    "capital": f.capital.0,
                    "treasury": f.treasury,
                    "debt": f.debt,
                    "stability": f.stability,
                    "prestige": f.prestige,
                    "manpower": f.manpower,
                    "is_bankrupt": f.is_bankrupt,
                    "provinces": g.province_count(&f.id),
                })
            })
            .collect();

        let snapshot = serde_json::json!({
            "year": g.date.year,
            "season": format!("{:?}", g.date.season),
            "active_wars": g.active_war_count(),
            "factions": factions,
        });

        GString::from(snapshot.to_string().as_str())
    }

    /// The full serialized `GameState` as JSON — everything the model holds.
    /// Heavier than `world_snapshot_json`; use it for panels that need province
    /// or army detail. Returns "null" if no campaign or on a serialization
    /// error.
    #[func]
    fn full_state_json(&self) -> GString {
        let Some(g) = self.game.as_ref() else {
            return "null".into();
        };
        match serde_json::to_string(g) {
            Ok(s) => GString::from(s.as_str()),
            Err(e) => {
                godot_error!("full_state_json failed: {e:#}");
                "null".into()
            }
        }
    }

    // ── Map rendering ───────────────────────────────────────────────────────
    //
    // The province raster (data/map/provinces.png) is coloured by the map tool
    // as `colour(index) = ((index+1) * 0x9E3779) & 0xFFFFFF`, where `index` is
    // the province's alphabetical rank among all province ids. That is a
    // bijection, so the shader recovers the index straight from the pixel with
    // the modular inverse (0xB382C9) — no baked ID texture. The palette below
    // is addressed by that same index, i.e. it is one texel per province in
    // `provinces` iteration order (a BTreeMap, so alphabetical — the exact
    // order the raster's indices were assigned in). Upload it to a
    // `province_count_total()`×1 RGBA8 texture each tick.

    /// Number of provinces total — the width of the owner palette texture.
    #[func]
    fn province_count_total(&self) -> i64 {
        self.game.as_ref().map_or(0, |g| g.provinces.len() as i64)
    }

    /// The owner palette: RGBA8, one texel per province in raster-index order,
    /// coloured by the province's current controller (near-black for
    /// uncontrolled land). Rebuild and upload each tick; the shader indexes it
    /// by the province index it recovers from the raster colour.
    #[func]
    fn owner_palette(&self) -> PackedByteArray {
        let Some(g) = self.game.as_ref() else {
            return PackedByteArray::new();
        };
        let mut bytes = Vec::with_capacity(g.provinces.len() * 4);
        for prov in g.provinces.values() {
            let [r, gr, b] = match prov.state.controller.as_ref() {
                Some(fid) => faction_colour(&fid.0),
                None => [16, 16, 20], // uncontrolled / frontier land
            };
            bytes.extend_from_slice(&[r, gr, b, 255]);
        }
        PackedByteArray::from(bytes.as_slice())
    }

    /// Detail for the province at raster `index` (its alphabetical rank — the
    /// same index the shader recovers from a pixel and the palette is keyed by),
    /// as JSON. Returns "null" for an out-of-range index or no campaign. This is
    /// what a click on the map resolves to.
    #[func]
    fn province_json(&self, index: i64) -> GString {
        let Some(g) = self.game.as_ref() else {
            return "null".into();
        };
        if index < 0 {
            return "null".into();
        }
        let Some(prov) = g.provinces.values().nth(index as usize) else {
            return "null".into();
        };
        let st = &prov.state;

        let controller_name = st
            .controller
            .as_ref()
            .and_then(|fid| g.factions.get(fid))
            .map(|f| f.name.clone());

        let towns: Vec<serde_json::Value> = prov
            .towns
            .iter()
            .map(|t| {
                serde_json::json!({
                    "name": t.name,
                    "developed": t.is_developed(),
                    "port": t.is_port,
                    "port_kind": t.port_kind.map(|k| format!("{k:?}")),
                    "trade": t.production.as_ref().map(|p| format!("{:?}", p.good)),
                })
            })
            .collect();

        let detail = serde_json::json!({
            "index": index,
            "id": prov.id.0,
            "name": prov.name,
            "subregion": prov.subregion,
            "terrain": format!("{:?}", prov.terrain),
            "climate": format!("{:?}", prov.climate),
            "controller_id": st.controller.as_ref().map(|f| f.0.clone()),
            "controller": controller_name,
            "occupier": st.occupier.as_ref().map(|f| f.0.clone()),
            "governance": format!("{:?}", st.governance),
            "population_k": st.population,
            "development": st.development.0,
            "loyalty": st.loyalty,
            "grievance": st.grievance,
            "enlightenment": st.enlightenment,
            "has_port": prov.has_port,
            "fortification": st.fortification_level,
            "garrison": st.garrison,
            "faith": format!("{:?}", st.dominant_faith),
            "towns": towns,
        });
        GString::from(detail.to_string().as_str())
    }
}
