# 18th Century Grand Strategy Game — Claude Code Context

## Project Overview

An 18th century grand strategy game (1680–1820) — a spiritual successor to Empire: Total War with far deeper simulation. The player governs any nation on Earth, from the great European empires to indigenous confederacies, colonial breakaways, and pirate factions. The game models the rise and fall of colonial empires through interconnected economic, political, and cultural systems.

**Architecture:** Rust simulation engine + Godot 4 frontend via GDExtension. The Rust engine is a library with a clean API that can run headless (CLI/tests) or be called from Godot.

**Current Phase:** the simulation kernel is complete and validated (Phase 1), and a Godot 4 frontend is now being built over it (see **Godot integration** below). The kernel goal — a headless simulation that produces plausible alternate histories over 280+ turns — is met; the frontend turns it into a playable map. See **Current Status** below for what is built.

## Current Status (July 2026)

**The simulation kernel is essentially complete and validated.** Full 560-tick
(140-year) campaigns run headless in ~1 minute and produce plausible 1820
worlds: Qing/France/Mughals/Ottomans/Habsburgs as great powers, South
American republics winning independence, coalition wars in the
Spanish-Succession mould, the triangular trade and commodity cycles emerging
from price-seeking flows, and towns like Calcutta developing on roughly
their historical schedule. 479 tests pass, including historical-plausibility,
map and emergence tests, and two full 1680–1820 campaigns
(`tests/full_campaign.rs`).

See [README.md](README.md) for the project as a newcomer meets it.

**The TOML under `data/` is the source of truth.** It was generated from the
design spreadsheets once, but has been hand-edited ever since and the
bootstrapping scripts (`generate_world.py`, `seed_towns.py`,
`populations_1680.py`, `fix_sea_zones.py`, `assign_cultures.py`,
`fix_adjectives.py`) have been deleted — re-running any of them would overwrite
Greenland, the four Irish provinces and the Chinese splits. They are in the git
history if ever wanted. Only `fetch_map_data.py` and `generate_docs.py` remain,
and both are read-only with respect to the world data.

Reference docs (regenerate with `python3 scripts/generate_docs.py`):
- [docs/PROVINCES.md](docs/PROVINCES.md) — all 304 provinces with 1680 owners, governance, real populations
- [docs/FACTIONS.md](docs/FACTIONS.md) — all 128 factions with governments and capitals
- [docs/TOWNS.md](docs/TOWNS.md) — all 1,437 named towns with roles (capital/port/shipyard), trades, and outputs
- [docs/MAP.md](docs/MAP.md) — the province raster, how land is assigned, and how to correct it

### Implemented (MVP items 1–8, 10)

- **Data loading** — 304 provinces, 128 factions, 30 sea zones, TOML events;
  per-province sea zones corrected from geography, real demonyms for all
  factions
- **The map (ETW-style province raster)** — `data/map/provinces.png` is an
  8192×4096 equirectangular raster where every pixel is coloured by the
  province owning it, and it is the authoritative statement of where provinces
  are. Built by `tools/mapgen` from Natural Earth's 4,596 admin-1 units:
  a Dijkstra flood from 304 hand-authored seed points, cheap over land and 12×
  dearer over sea, then snapped back onto administrative units wherever 75% of
  one fell to a single province — so borders sit on real rivers and watersheds
  rather than geometric bisectors. Adjacency is *measured* off the raster:
  589 land borders, each carrying its true ground length in km. Islands are
  correctly landlocked (Iceland 101,769 km² with no land neighbours), and
  `mapgen derive` re-measures a hand-painted raster, so correcting a border is
  a brush stroke. The engine loads only the derived TOML and never opens an
  image. Full details and the authoring workflow in [docs/MAP.md](docs/MAP.md)
- **Physical features** — lakes, rivers, mountain ranges, deserts and wetlands
  from Natural Earth's physical layers (reservoirs excluded — they are modern
  dams). Lakes are cut out of the land, so the Great Lakes separate rather than
  join. Ranges and rivers are priced into the assignment flood (mountain ×3, a
  60 km ford), which pulls borders onto ridges and rivers wherever there is no
  administrative line to follow — Siberia, the Sahara, the Australian interior.
  Each border is then classified `open`/`river`/`mountain`/`desert` by reading
  the feature layers along it, which is the crossing type the original design
  spreadsheet always wanted; it comes out right unprompted (Chile|Río de la
  Plata mountain = the Andes, Archangelsk|Western Siberia mountain = the Urals,
  Egypt|Tripoli desert)
- **Heights and depths** — ETOPO2v2c (2 arc-minute, elevation and bathymetry in
  one `i16` grid, fetched separately at 73 MB; the map builds without it).
  Per province: mean/max/min elevation, highland share, and **ruggedness** (the
  standard deviation) — which is the figure that says how hard ground is to
  cross, since Tibet is the highest place on Earth and largely level while the
  Balkans are low and impossible. Also offshore depth and **continental shelf
  area**, which is where the fishing is and what a fishery port is working
- **Traversable paths** — every frontier carries an elevation profile, giving
  `saddle_m` (its lowest point, the easiest crossing), `mean_m`, and
  **`passability`**: the share of the frontier within 300 m of its easiest
  tenth. That measures *width* not height — the Paris basin reads 1.00 and an
  army crosses on any bearing; Venice|Tyrol reads 0.17 because the Alps have a
  saddle or two and walls between them. `usable_frontage_km` = km ×
  passability. 25 named passes with surveyed heights in `data/map/passes.toml`
  (Brenner, Khyber, Cumberland Gap…) — the grid cannot resolve them, reading
  the Brenner at 2,144 m against a true 1,370. A frontier may carry several,
  and they were rarely equivalent
- **Settlements have fixed positions** — every one of the 1,437 towns carries a
  [lat, lon] (`Town::position`), derived into `data/map/towns.toml`. 1,019 are
  looked up in Natural Earth + GeoNames `cities500` (235k settlements) and land
  within a kilometre; a match is only accepted if it falls in the right
  province, with ~15 km slack for harbour towns whose true position reads as
  sea at 4 km/pixel. The remaining ~400 are spread through their province (low
  ground preferred, ports on the coast) and marked `source = "derived"` — about
  half are economy slots like "Tripoli Fisheries", the rest real places a
  modern gazetteer has forgotten (Ngazargamu, Oyo-Ile, Elmina).
  `data/map/town_overrides.toml` corrects them by hand
- **Rivers and lakes as routes** — 160 rivers as ordered province chains from
  source to mouth (ordered by elevation: water runs downhill), each with a head
  of navigation; 83 lakes with their shores. `Hydrology::has_river_access_to_sea`
  is what makes an inland province a port — Rouen, Bordeaux, Hamburg, Canton
  and Calcutta all worked that way — and `linked_by_water` answers whether two
  provinces share navigable water. **None of the geography above is read by a
  rule yet**: it is all loaded and all inert
- **Turn loop** — seasonal ticks, deterministic per seed
- **Towns & population (ETW-style)** — every province holds 4–10 named towns
  (capital first; 1,437 total), some
  developed with a working trade, the rest awaiting growth. Coastal provinces
  have one or several port towns (Northern England: Newcastle, Liverpool,
  Hull); a developed port specialises as trading harbour, fishery (feeds its
  region through the grain market), or naval shipyard (grows naval manpower;
  fleet construction later) — chosen by the player (`develop`) or by AI need.
  Six historical naval bases open as shipyards (Portsmouth, Brest, Toulon,
  Cartagena, Gallipoli, Karlskrona). Population is real (thousands:
  Île-de-France 13.7M, Iceland ~90k) with a power-curve index giving China
  and India their true weight; growth is continuous on food surplus, famine
  is sharp, and post-1680 foundations (Calcutta, New Orleans, Kingston,
  Port-au-Prince) are seeded undeveloped for history to found on schedule
- **Food security** — each region's grain deliveries vs population need over
  a subsistence baseline; surplus grows population, deficit breeds grievance
  and famine; fisheries and blockades plug straight into it
- **Economy** — regional markets (one per subregion) linked by a route network
  where sea legs cost ~1/6th of land carriage; demand derived from
  population/development/ports/plantations, shifted by season and multiplied
  by regional Enlightenment for colonial consumables (coffee-house culture);
  demand scale anchored to production once at campaign start so supply/demand
  divergence drives real commodity cycles (boom → overplanting → glut);
  cargo splits across the best net-price markets; per-good price elasticity
  with crash-capable bands; producers expand or abandon output based on
  realised export prices; wartime naval blockades (abstracted from naval
  manpower until the fleet layer) make routes 10× dearer and starve cut-off
  regions; state revenue = tax + customs + trade-profit share; bankruptcy
  with exponential decay
- **Military** — historical unit rosters: 63 templates across 9 military
  cultures (data/units.toml), era-gated so the European military revolution
  emerges from the timeline (Qing never drill line infantry; sepoys arrive
  1745, Nizam-i Cedid 1792); armies muster culturally authentic compositions
  with named regiments; AI raises/demobilises armies (treasury + regenerating
  manpower); armies march along the real province borders derived from the map
  raster — Provence to Dauphiné, not Provence to anywhere in France — defend
  at double speed on home ground, are pinned by enemies, fight via
  `resolve_battle` (terrain/fort modifiers);
  unopposed armies storm or besiege into occupation; war resolution weighs
  fielded quality ~8x over raw manpower pools (the Plassey principle)
- **Navy** — 20 ship templates (data/ships.toml): the full rating spectrum
  (First Rate to Sixth Rate, the 74 from 1755), Bomb Ketch, Fireship,
  Galleon, Fluyt, Kalyon, Xebec, War Junk, Panokseon, war canoes. Fleets
  built at shipyard towns (gold + naval manpower), squadrons led by a
  flagship with power-per-gold workhorses; sea battles feed war score;
  blockades come from fleet dominance; amphibious army hops are barred
  through enemy-blockaded zones — sea power gates invasion; AI lays up
  fleets it cannot afford; player commands: army, fleet
- **Diplomacy** — alliances (geography-gated, but a shared enemy makes
  coalition partners of strangers at any distance); defensive allies and
  protectors join wars at declaration; 10-year truces after every peace;
  capitals only fall in total conquest, otherwise indemnities; war targeting
  is loot-weighted (reachable colonies tempt far more than fortified cores)
- **Protectorates** — great powers extend directional Guarantee treaties over
  micro-states (Russia takes Courland under protection, unscripted)
- **Haven micro-states** — single-province states under 150k people
  (San Marino, Monaco, Ragusa…) sit outside war and pacts, earn a 2.5×
  neutral-flag trade premium (a deliberate gameplay-over-realism choice)
- **Frontier settlement** — any faction settles adjacent ungoverned provinces;
  same-subregion = new core territory, distant = crown colony; requires
  stability ≥ 0.4 and costs scale with empire size (anti-snowball)
- **Stability dynamics** — revolts, war exhaustion, and bankruptcy tear
  stability down; peacetime solvency slowly mends it toward 0.7; alliances
  cap at four
- **Colonial dynamics** — loyalty/grievance, independence crises spawning new
  factions, slave-trade grievance accumulating in plantation destinations
- **Enlightenment** — contagion along land borders and sea zones
- **Events** — conditional triggers + hard anchors (Spanish succession,
  Aurangzeb's death, American/French revolution windows)
- **Faction lifecycle** — landless factions dissolve cleanly; referential
  integrity tested

### The CLI game is viable (MVP item 9 — complete)

`cargo run --release -- play [--faction id]` is a playable campaign:
full view layer (HUD, provinces with town lists, factions, market, wars,
`armies`/`fleets` force lists) and player actions covering every system —
`tariff`, `garrison`, `war`, `peace`, `army`, `fleet`, `settle`,
`develop <province> <good|fishery|shipyard>`, standing orders
(`move`/`hold`/`auto` for armies, `sail`/`anchor`/`cruise` for fleets),
diplomacy (`ally`/`protect`/`renounce` with explained AI acceptance), and
`save`/`load` (RON, deterministic continuation verified by test).
Scoring was deliberately skipped — these games are played for the story.

### Known follow-ups (post-viability)

- **Ten recorded faults** in `tests/known_issues.rs`, each an ignored test that
  states the correct behaviour. See them fail with
  `cargo test --release --test known_issues -- --ignored`; fixing one means
  deleting its `#[ignore]`. The largest: `data/adjacency.toml` names regions
  with a hyphen ("India - Deccan") where the provinces use a dash
  ("India — Deccan"), so those regions have no land borders for trade, war,
  settlement or diplomacy
- **Reach should be measured in kilometres, not hops.** `OFFENSIVE_REACH = 5`
  and `DEFENSIVE_REACH = 10` in `src/simulation/military.rs` count province
  steps. With the real map a step across Siberia is a thousand kilometres and a
  step in the Rhineland is fifty, so armies campaign much further east than
  west — a Swedish army will chase a Russian one to Kamchatka. The map now
  supplies border lengths and province centroids
  (`data/map/province_geometry.toml`) to measure this properly
- **Use the physical geography.** All of it is derived and loaded, and no rule
  reads any of it. A river frontier should be worth something to a defender;
  `passability` should decide how much of an army can engage across a frontier;
  `Relief::movement_cost` should slow a march through broken ground; shelf area
  should drive fishery yield; navigable rivers should carry trade inland at
  something near sea rates, which is the mechanism behind Rouen, Hamburg and
  Calcutta
- **47 coastline disagreements.** The map finds sea against provinces whose
  `has_coastline` is false, and the map is usually right — Yakutia has an Arctic
  coast. But that flag drives ports, sea zones and trade, so reconciling it is a
  simulation decision. Listed in `data/map/map_report.txt`
- **Godot integration (in progress).** A Godot 4 frontend now runs over the
  engine. Layout:
  - `godot-bind/` — a `cdylib` workspace member, the only place the engine and
    `godot` (gdext 0.5) meet; the engine crate never gains a `godot` dependency,
    mirroring the "engine never opens an image" rule. It wraps `GameState` in a
    `ColoniesSim` node. **Boundary contract (settled):** scalars cross as typed
    `#[func]`s (`year`, `active_war_count`, `province_count_total`); richer view
    data crosses as JSON strings parsed with `JSON.parse_string`
    (`world_snapshot_json`, `province_json`, and `advance_tick`, which returns
    the tick's `{year, season, events, log}`). `owner_palette` returns the
    per-province owner colours as bytes for the map shader.
  - `godot/` — the project. `Main.gd` draws `data/map/provinces.png` on one
    quad and recolours it by owner entirely on the GPU: `world_map.gdshader`
    recovers each province's index from its raster colour with the modular
    inverse of the map tool's colouring, then looks the owner up in a palette
    texture the node rewrites each tick — recolour = one small upload, not a
    mesh rebuild. See [docs/MAP.md](docs/MAP.md) and `godot/README.md`.

  **Built:** the binding + map layer; a title screen (seed select); pan / zoom
  (cursor-anchored) / fit-to-window; **click-to-inspect** a province (owner,
  population, governance, faith, towns) with a shader selection highlight; a
  HUD of the top powers; and the **turn loop** — Advance button, Auto-run with
  a Slow/Normal/Fast timer, and an **event feed** showing the engine's per-tick
  `log` and fired events.

  **Roadmap, in order of payoff:**
  1. **Play as a faction** — pick your nation on the title screen (`GameConfig`
     already carries the seed across the scene change; add the faction id),
     camera homes to your capital, HUD frames it as yours. "Every perspective"
     is a core pillar; right now the player is a spectator.
  2. **Player actions** — bind the `play` command set (`develop`, `tariff`,
     `war`, `peace`, `army`, `fleet`, `settle`, diplomacy, standing orders),
     routing through the same engine calls the CLI drives. `develop` reads
     naturally off the click-selected province and is the smallest first step;
     it needs binding methods to list valid actions and execute them.
  3. **Panels for wars / market / forces** off `world_snapshot_json` /
     `full_state_json` — the `play` command is the contract for each.
  4. **Authored faction colours** — replace the id-hashed colours in
     `godot-bind`'s `faction_colour` so the map reads as a real political map.
- Sea zones as polygons, partitioned off `data/map/cache/ocean.geojson` by the
  same flood, which would replace the hand-maintained `sea_zone_access` lists
- Congress system for multi-party peace deals (model exists, unused)
- Convoy/transport mechanic (Armed Fluyt exists; troop transports abstracted)
- Coastal bombardment for Bomb Ketches (port-assault mechanic)
- **Revolted land is settled as if it were empty.** A core province that throws
  off its ruler goes ungoverned, and any solvent state sharing a sea zone may
  then settle it: Bornu ends up holding Old Castile, and Bavaria Wales. Havens
  no longer join in, but ordinary minors do
- **Small colonies grow too slowly.** Growth is capped near 1.2% a year with no
  immigration, so New England reaches only 110–145k by 1820
- Tuning: uprising frequency for small non-haven states, glut frequency in the
  commodity cycle

## Core Design Pillars

1. **The Colonial Century** — mercantilism drives colonisation, colonisation generates wealth and grievance, Enlightenment ideas arm grievance with philosophy, revolution breaks empires apart
2. **Historical Honesty** — slavery, exploitation, and resistance modelled as systemic forces, never sanitised
3. **Emergent History** — events triggered by conditions, not scripted dates (American Revolution happens when colonial grievance + Enlightenment + trigger align, not in 1776)
4. **Every Perspective** — playable factions from every continent; same systems model British expansion and Cherokee survival
5. **Deep Simulation, Accessible Interface** — complex systems beneath clean presentation

## Design Data Files

These spreadsheets were the original source and are **no longer loaded by
anything** — `data/*.toml` superseded them and has diverged considerably. They
remain useful as a record of intent, particularly the trade patterns the
economy is meant to produce. `design/` is gitignored.


### master_provinces_1680.xlsx
- **282 provinces** across all continents
- Columns: ID, Name, Subregion, Owner (1680), Governance Type, Capital, Terrain, Climate, Coastline, Port, Key Resources, Religion, Population Tier (1-5), Development Tier (1-5), Notes, Emerging Nation(s), Transformation Type, Key Triggers
- Tabs: "All Provinces — Master", "Global Summary", "By Owner"
- 111 unique political entities, 19 "Frontier" provinces (ungoverned), 1 pirate base (Tortuga)
- Governance types: Core territory, Crown colony, Charter colony, Trading post, Company territory, Vassal/tributary

### adjacency_graph_1680.xlsx
- **28 sea zones** with inter-zone connections and strategic significance
- **156 coastal access entries** mapping provinces to sea zones (some provinces access multiple zones)
- **457 land borders** with terrain types: Open, Mountain, River, Desert, Jungle, Fortified
- **39 river connections** (Rhine, Danube, Ganges, Yangtze, Mississippi, Nile, Volga, etc.)
- **12 straits** (Bosphorus, Sound, Dover, Gibraltar, Malacca, Hormuz, etc.) — blockade-able chokepoints
- Sea zones: any two ports in the same zone can trade/move between each other; zones connect to adjacent zones for longer voyages

### economic_simulation_1680.xlsx
- **14 trade goods**: Sugar, Tobacco, Cotton, Silk, Spices, Tea & Coffee, Precious Metals, Textiles (Manufactured), Grain, Timber & Naval Stores, Furs, Enslaved People, Iron & Armaments, Porcelain & Luxury Goods
- **101 production entries** mapping provinces to goods with output levels (1-5)
- **45 demand centre entries** by region and good
- **Market mechanics sheet** describing: automatic price-driven trade flow, policy levers (tariffs, navigation acts, manufacturing bans, monopoly charters, embargoes), smuggling, the mercantilist-to-free-trade spectrum
- **15 historical trade patterns** that should emerge from the simulation (triangular trade, Baltic grain, Canton trade, Manila galleon, etc.)

### game_design_document.docx
- Vision and pillars, campaign structure, all 8 core systems described at high level
- Slightly out of date — the spreadsheets contain more recent and detailed design work

## Campaign Structure

- **Timeframe:** 1680–1820 (140 years)
- **Two speeds:** Standard (6-month turns, ~280 total) or Detailed (seasonal/3-month turns, ~560 total)
- **Internally always seasonal ticks** — Standard mode bundles two ticks per player turn
- **Factions:** ~30-40 playable, from major European powers to indigenous nations to pirates
- **Battles:** Abstract/auto-resolved with strategic choices (aggressive assault, cautious, flanking, defensive, siege, avoid battle). Narrative reports describe outcomes.

## System Design Notes

### 1. Province & Map Model
- Province struct with static geography (terrain, climate, resources, adjacency) and dynamic state (population, development, loyalty, grievance, Enlightenment penetration, religious composition)
- Two-layer model: geographic province (immutable) + political control (mutable)
- Governance types affect tax efficiency, autonomy, loyalty dynamics

### 2. Economic Simulation
- Goods produced per province based on resources, population, development, labour
- Automatic market flow: goods seek highest-price markets along cheapest routes
- Distance penalty increases cost (sea cheaper than land; rivers reduce penalty; mountains/desert increase it)
- Player policy levers redirect trade flows (tariffs, navigation acts, monopolies, embargoes)
- Smuggling is automatic when tariffs are high
- State finance: revenue (taxes, customs, colonial remittances) vs expenditure (military, navy, administration, debt servicing)
- Bankruptcy is a legitimate game state with severe consequences

### 3. Colonial Dynamics
- Colonies progress: exploration → exploitation → maturation → crisis → resolution
- Loyalty and grievance tracked per province
- Chartered companies form organically, grow autonomous, can break away
- Slavery as an economic/demographic system with resistance, abolition, and revolt mechanics
- Enslaved People as a trade good with unique stability consequences in destination provinces

### 4. The Enlightenment
- Ideas spread via contagion model along trade routes, through universities, diplomatic contacts
- Player can encourage (universities, free press) or suppress (censorship) but can't fully control
- High Enlightenment = more productive but harder to govern autocratically
- Non-European intellectual traditions interact with European Enlightenment ideas

### 5. Military
- Army composition (line infantry, cavalry, artillery, militia, irregulars) recruited from provinces
- Logistics and attrition: supply state determines army health; scorched earth emerges from supply model
- Fortifications (Vauban star forts) make provinces very hard to capture
- Battle resolution considers: strength, composition, general, terrain, supply, morale, weather + randomness
- Narrative battle reports

### 6. Diplomacy
- Balance of power: AI coalitions form against dominant powers
- Congress system for ending major wars
- Actions: alliance, subsidy treaty, trade agreement, guarantee, royal marriage, colonial treaty, casus belli
- Diplomatic reputation tracks treaty-keeping behaviour

### 7. Internal Politics
- Government types (absolute monarchy, constitutional monarchy, republic, tribal confederacy, etc.)
- Domestic factions (aristocracy, bourgeoisie, clergy, military, colonial interest, reformers, radicals)
- Policy decisions shift faction balance; unhappy factions cause obstruction or revolution

### 8. Religion
- Religious demographics per province
- Tolerance policies interact with Enlightenment
- Missionary activity in colonies
- Religious casus belli become less common as Enlightenment progresses

### 9. Events
- Hard anchors: structural events on roughly historical schedules (Spanish Habsburg extinction)
- Conditional triggers: events fire when conditions met (colonial independence crisis, revolution)
- Flavour events: semi-random, weighted by conditions, add texture

## Emerging Nation / Revolt System

Every province has:
- **Emerging Nation(s):** what it could become (e.g., "Republic of Haiti", "Kingdom of Greece", "Ashanti Empire")
- **Transformation Type:** Colonial independence, National liberation, Republican revolution, Frontier consolidation, Separatist fragmentation, Company breakaway, Conquest, Succession crisis, etc.
- **Key Triggers:** conditions that produce the transformation

The same loyalty/autonomy mechanics drive colonial revolt, company breakaway, and national liberation — different flavours of subordinate entities outgrowing their masters.

## Repository Layout

```
src/                  the engine: a library, with a CLI over it
  lib.rs              GameState, the public API Godot will call
  main.rs             the CLI — play, run, info, goods
  model/              province, faction, economy, military, diplomacy,
                      religion, geography, population, enlightenment
  simulation/         turn loop and every system inside it: trade,
                      trade_routes, combat, military, navy, war, colonial,
                      uprisings, population, events, diplomacy_actions, ai/
  data/               loader, validation, adjacency, province_adjacency
tools/mapgen/         the offline map pipeline. A workspace member, and
                      deliberately not a dependency of the engine
data/                 the world. TOML, hand-edited, the source of truth
  map/                the raster and everything derived from it
docs/                 generated references, plus the hand-written MAP.md
tests/                integration tests: history, whole campaigns, the CLI,
                      loading, and known_issues.rs (ignored, unfixed faults)
scripts/              fetch_map_data.py, generate_docs.py — both read-only
                      with respect to the world data
```

Two rules hold the shape of this:

**The engine never opens an image.** `mapgen` writes TOML; the engine reads it.
That keeps a headless campaign's dependency tree light and means the map
pipeline can grow without the simulation noticing.

**Derived files say so in their header.** Anything under `data/map/` marked
DERIVED is regenerated and hand edits to it are lost. Edit the inputs instead —
`seeds.toml`, the raster itself, or one of the `*_overrides.toml` files. An
override that no longer applies is a hard error rather than a silent no-op.

## Conventions Worth Knowing

- **Determinism.** Same seed, same campaign. RNG is derived per tick from the
  seed and the date, never carried across ticks.
- **Save/load** is RON, because the state has tuple and enum keys JSON cannot
  express. There is a test that a loaded campaign continues identically.
- **Populations are real numbers in thousands**, not tiers, with a power curve
  turning them into the index the formulas use. China and India weigh what they
  weighed.
- **New geography is loaded but inert.** Relief, passability, named passes,
  shelf area, river navigability and border crossing types are all derived and
  all available; no rule reads any of them yet. What a river frontier is worth
  to a defender is a balance decision, and guessing at it in passing would be
  worse than leaving it.
- **Tests assert history, not implementation.** "Iceland has no land
  neighbours", "Delhi does not border Golconda", "opposite ends of France are
  not one march apart". They fail when the world stops making sense.

## Style Notes

- Prioritise correctness and clean APIs over premature optimisation
- Use Rust's type system to prevent invalid states (e.g., a landlocked province can't have a port)
- Serialise game state for save/load from the start
- Write tests against historical expectations (e.g., "if no player intervention, Ashanti should usually dominate the Gold Coast by ~1710")
- The simulation should be deterministic given the same random seed, for reproducibility
