# Godot map/UI shell

A thin Godot 4 front end over the Rust engine, talking to it through the
`colonies_godot` GDExtension (`../godot-bind`). This is the start of the UI layer
described in [../docs/MAP.md](../docs/MAP.md) and the Godot section of
[../CLAUDE.md](../CLAUDE.md).

## Running it

1. Build the extension library from the repo root:

   ```sh
   cargo build -p colonies_godot          # debug → target/debug/libcolonies_godot.dylib
   # cargo build -p colonies_godot --release   # for the *.release paths in the .gdextension
   ```

2. Open this `godot/` folder in the Godot 4.2+ editor and press Play. The title
   screen (`title.tscn`) lets you pick a seed and start; it switches to
   `main.tscn`, which runs the campaign.

`colonies.gdextension` points at `res://../target/{debug,release}/…`, so the
editor picks the library straight out of the Cargo target dir — rebuild the
crate and reload the project to pick up changes (`reloadable = true`).

## What it does

- `ColoniesSim` (the Rust node) starts a 1680 campaign from `../data`, seed 42.
- The province raster (`../data/map/provinces.png`) is drawn on one sprite and
  recoloured by owner entirely on the GPU: `world_map.gdshader` recovers each
  province's index from its raster colour (a modular inverse of the map tool's
  colouring) and looks the owner up in a palette texture the sim rebuilds each
  tick. Recolouring the world is one small texture upload, not a mesh rebuild.
- **Turn loop**: an Advance button (or `SPACE`) steps one seasonal tick;
  Auto-run advances continuously at a Slow/Normal/Fast interval; the **event
  feed** (bottom-left) shows the engine's per-tick narrative `log` and any fired
  events, returned by `advance_tick()`. Wheel or `+`/`-` zooms toward the
  cursor; drag pans. The HUD reads `world_snapshot_json()`.
- **Click a province** to inspect it: the picker samples the raster pixel under
  the cursor and recovers the province index with the same modular inverse the
  shader uses, then reads `province_json(index)` for owner, population,
  governance, faith and the town list. The selected province is lightened in
  the shader (a `selected_index` uniform).

## How the seam works

The engine crate never depends on Godot. `../godot-bind` is the only place the
two meet: it wraps `GameState` and exposes scalars as typed `#[func]`s and the
richer view data as JSON strings (parsed with `JSON.parse_string`). See the
module docs in `../godot-bind/src/lib.rs`.

## Not done yet

Playing *as* a faction (perspective), player actions (`develop`, `tariff`,
`war`…), and the market/wars/forces panels — the CLI `play` command is the
contract for all of these. Faction colours are currently hashed from faction
ids — swap `faction_colour` in the binding for authored colours when they exist.
