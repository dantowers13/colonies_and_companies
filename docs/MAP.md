# The province map

The map is a raster. `data/map/provinces.png` is an 8192×4096 equirectangular
image in which every pixel is coloured by the province that owns it, and that
image is the authoritative statement of where provinces are. Everything else —
which provinces border which, how long each border is, how large a province is,
where its label goes — is measured off it.

This is the approach Empire: Total War used, and it is here for the same
reasons.

**A raster cannot be topologically broken.** Polygon province maps fail in
characteristic ways: slivers between neighbours that should touch, rings that
do not close, edges that cross themselves, two provinces overlapping by a
fraction of a degree. None of these can be expressed in a raster. Two provinces
are neighbours exactly when their pixels touch, and there is no third answer.

**It is directly editable.** Correcting a border is a brush stroke. That matters
because the automated assignment will never be right about all 292 provinces,
and the alternative — hand-editing coordinate lists — is not a thing anyone
will actually do.

**It is also the render primitive.** The Godot map layer samples this same
texture and colours each province by looking its owner up in a small palette
texture rebuilt each tick. Recolouring the world map on a change of ownership
costs one palette upload, not a mesh rebuild.

## Files

| File | Written by | Purpose |
|---|---|---|
| `seeds.toml` | you | One anchor coordinate per province. The main authoring input. |
| `exclusions.toml` | you | Land outside the campaign, by Natural Earth country code. |
| `border_overrides.toml` | you | Corrections to the derived adjacency graph. |
| `provinces.png` | mapgen, then you | **The map.** Authoritative. Paintable. |
| `province_adjacency.toml` | mapgen | Land borders with lengths. Loaded by the engine. |
| `province_geometry.toml` | mapgen | Area, centroid, extent, coastline pixels per province. |
| `passes.toml` | you | Named crossings with surveyed heights. |
| `town_overrides.toml` | you | Settlement positions corrected by hand. |
| `features.png` | mapgen | Lakes, rivers, ranges, deserts, wetlands as rasterised. For checking, not loaded by anything. |
| `rivers.toml` | mapgen | Rivers as routes: their chain of provinces, and how far up a boat gets. |
| `lakes.toml` | mapgen | Lakes with their shores. |
| `towns.toml` | mapgen | Where every settlement is, and how the position was arrived at. |
| `map_report.txt` | mapgen | Diagnostics. Read this after every run. |
| `cache/` | fetch script | Natural Earth source vectors. Not committed. |

The simulation reads `province_adjacency.toml`, `province_geometry.toml`,
`rivers.toml`, `lakes.toml` and `towns.toml`. It never opens an image, and `mapgen` is not a
dependency of the engine — a headless campaign has the same light dependency
tree it always had.

## Regenerating

```sh
python scripts/fetch_map_data.py            # once — downloads ~60 MB to data/map/cache/
cargo run --release -p mapgen -- build      # rebuild the raster and derive from it
cargo run --release -p mapgen -- derive     # re-derive from the raster as it stands
```

`build` regenerates `provinces.png` from scratch and **discards any hand
edits**. `derive` never touches the raster — it is what you run after painting.
Both take about three seconds.

## How land is assigned

Natural Earth's admin-1 layer supplies 4,596 real first-order administrative
units worldwide. These are the atoms provinces are assembled from, and using
them is the whole trick: a province built out of real administrative units
inherits real coastlines, river boundaries and watershed divides. A province
built from raw geometry has borders on straight bisectors, which look
obviously synthetic anywhere the map is dense.

Assignment runs in three stages.

**1. Flood outward from the anchors.** Each province's seed points are the
sources of a Dijkstra flood over the whole grid, priced by what the ground
costs to cross: open land at its true distance, mountain range at three times
that, sea at twelve, and a flat 60 km to ford a river. The flood stops at 3,000
penalised kilometres.

Measuring distance through terrain rather than as the crow flies is what keeps
the map sane. Straight-line nearest-seed gives Iceland the government of
Svalbard and Crete the government of Cyrenaica, because a straight line does
not care that the ground between them is sea. Water is crossable rather than
forbidden because many provinces are genuinely not one landmass — the
Philippines, the Moluccas, Denmark — but it costs enough that a province will
never reach across a sea for land something on the same shore could claim.

Pricing terrain is also what makes the borders look right. Where the flood has
no administrative unit to snap to — Siberia, the Sahara, the Australian
interior — an untextured flood leaves smooth geometric arcs that read
immediately as synthetic. Charging for height and for water instead settles
those borders on the ridges and the rivers, which is where real frontiers went,
and for the same reason: that is where movement was expensive. The flood from
either side of a range arrives equally slowed and meets along the ridge.

Fording is charged on entering a river, not on travelling along one. A river is
a barrier across and was a road along, and the model should not confuse the two.

The cost ceiling also does most of the work of an exclusion list. Svalbard, the
Antarctic and most of the Pacific are simply beyond every seed's reach and drop
off the map without having to be named. `exclusions.toml` handles only what is
close enough to be reached but has no province wanting it — and a landmass
belongs there only while that is true. Greenland sat on that list until it
became a province.

**2. Snap borders back onto administrative units.** The flood gives a per-pixel
answer whose borders are geodesic bisectors. So each admin-1 unit is then
examined: if 75% or more of it fell to a single province, the entire unit is
given to that province, border and all. Around 80% of units snap this way,
which is why France, Iberia, Italy and India have frontiers on real lines.

A unit divided more evenly than that is genuinely larger than the provinces
around it — Sakha, Western Australia, Amazonas — and keeps its per-pixel
division. Those regions have visibly smoother borders, which is the honest
result: there is no administrative line there to follow.

**3. Measure.** The raster is walked once. Where two provinces' pixels share an
edge, that edge's true ground length (cosine-corrected for latitude)
accumulates into their border. Diagonal contact is deliberately not adjacency —
at a four-province corner it would invent two crossings nothing can march
across.

Border length is a weight, not decoration. A frontier hundreds of kilometres
wide can carry an army group; a border of forty kilometres is a pass an
outnumbered defender can hold.

The same walk reads the feature layers along each frontier and classifies it
`open`, `river`, `mountain` or `desert` — a border is a river border because a
river runs along it, not because someone said so. The design data has wanted
these crossing types since the original adjacency spreadsheet; they are now
measured rather than asserted. Rivers win ties: a frontier that follows a river
for a quarter of its length is a river frontier in every way that matters to an
army, because the crossings are what the campaign turns on.

The classification comes out where it should. Chile and the Río de la Plata are
separated by mountains, which is the Andes. Archangelsk and Western Siberia by
mountains, which is the Urals. Egypt and Tripoli by desert. The Río de la Plata
and southern Brazil by river, which is the Uruguay and the Paraná.

## Physical features

`features.png` renders what the layers actually contain: lakes in dark blue,
rivers in pale blue, mountain ranges in brown, wetland in green, desert in
sand. It is written for inspection and read by nothing.

The sources are Natural Earth's lake, river-centreline and physical-region
layers. Significance thresholds keep the map usable: lakes down to scale rank 3
and rivers to rank 5, which is 86 lakes and 637 rivers rather than every pond
and stream. **Reservoirs are excluded** — they are twentieth-century dams, and
there is no Lake Nasser in 1680.

Lakes are cut out of the land. Administrative units are drawn straight over the
top of them and the landmass layer does not punch them out, so without this
Lake Superior is walkable ground and Ontario borders Michigan across it.

## Heights and depths

ETOPO2v2c supplies elevation and bathymetry in one grid: two arc-minutes,
metres, as a headerless little-endian `i16` array. Depths are simply negative
elevations, so how high a pass is and how deep an anchorage is come from the
same file. It is fetched separately from the vectors because it is 73 MB, and
the map builds without it — just with nothing to say about relief, depth or how
hard a frontier is to cross.

Two arc-minutes is about 3.7 km, slightly finer than the province raster. It
does mean sharp features are averaged with their surroundings. Everest reads
8,440 m against a true 8,848, and — the direction that matters here — **the
Brenner Pass reads 2,144 m against a true 1,370**, because a cell straddling a
narrow pass averages in the walls either side.

So elevations along a frontier are a sound *relative* measure, and the lowest
point of a border really is its easiest crossing. Absolute pass heights read
high. That is why named passes are a curated overlay rather than something read
off the grid.

### What it produces

Per province, in `province_geometry.toml`: mean, maximum and minimum elevation,
the share above 1,000 m, and **ruggedness** — the standard deviation of
elevation. Ruggedness rather than mean height is the figure that says how hard
ground is to move through: Tibet is the highest place on Earth and largely
level, while the Balkans are low and impossible, and an army feels the second
one. `Relief::movement_cost` is built on it.

Relief is sampled at the elevation grid's own resolution rather than the
province raster's, so a small province is not measured off a handful of pixels.

Also per province: **offshore depth and continental shelf**. Every sea pixel
within about 120 km is claimed by whichever coastline is nearest, so a strait is
divided between the shores facing it rather than counted twice, and the shelf —
sea shallower than 200 m — is where the fishing is. A fishery port with no shelf
behind it is a fishery in name only.

## Traversable paths

Every frontier carries an elevation profile, and three numbers are read off it.

`saddle_m` is the lowest point along the frontier: its easiest crossing.
`mean_m` is the average height of the whole line. **`passability`** is the
useful one — the share of the frontier lying within 300 m of its easiest tenth.

Passability measures *width*, not height: how much of the frontier is as good
as the best of it. A frontier across the Paris basin is level throughout and
reads 1.00, so an army crosses on any bearing it likes. The Venetian frontier
with the Tyrol reads 0.17, because the Alps have a saddle or two and walls
between them — the crossings exist, but an army has to file over them.
`Border::usable_frontage_km` multiplies it by length to give the frontage an
army can actually deploy across.

The reference is the tenth percentile rather than the outright lowest point.
Measuring against the minimum sounds more natural and is wrong: a frontier that
touches the sea at one end has a minimum of zero, which would make a perfectly
level plateau read as impassable. The Cape–Mutapa frontier did exactly that
before the change, reading 0.01 for what is largely flat Kalahari.

### Named passes

`passes.toml` names crossings the grid cannot resolve, with surveyed heights: a
place with a name, a road, and a history of armies using it. The Brenner is why
the Empire could reach Italy; the Khyber is why Afghanistan and India were never
quite separate countries; the Cumberland Gap is why the Appalachians stopped
being the edge of the world.

A frontier may carry several, and they were rarely equivalent — the
Swiss-Milanese Alps take both the St Gotthard and the Simplon, and which one an
army chooses is a decision. Twenty-five are listed at present.

An entry naming a frontier the map does not have is a hard error. It means
either the provinces stopped touching or the names are wrong, and both are worth
being told about: a pass that silently vanishes is a road disappearing from the
map with nobody noticing.

## Rivers and lakes as routes

Rivers were the cheapest way to move goods inland in this period, and how far a
power could get up one is very often the whole story of its interior — the St
Lawrence made New France, the Hudson made New York, and the reach of the Company
up the Ganges made Bengal.

So `rivers.toml` records each river as an ordered chain of provinces from source
to mouth, with a mark at the point where boats stop. The ordering comes from
elevation: water runs downhill, which is a more dependable guide than the order
the source data happens to list its segments in.

Navigability uses a 200 m ceiling standing in for the fall line, there being no
discharge or gradient data behind it. The shape is right — the Rhine reaches
Basel, no river climbs a mountain — but the exact head of navigation is an
estimate.

`lakes.toml` records each lake with its shore. Two provinces on the same shore
are connected by the lake whether or not they share a land border, which is the
whole point of writing it down.

The engine exposes both through `Hydrology`: `has_river_access_to_sea` is what
makes an inland province a port — Rouen, Bordeaux, Hamburg, Canton and Calcutta
all worked that way — and `linked_by_water` answers whether two provinces share
navigable water.

## Settlements

Every town has a fixed position, so that where a place is stops being a matter
of opinion. About seven in ten are looked up; the rest are placed.

**Looking them up.** Two gazetteers are consulted: Natural Earth's populated
places, which has good alternative names but only 7,342 of them, and GeoNames'
`cities500`, which has 235,046 — everything over 500 people. Natural Earth
alone knows Dublin and Cork but not Kinsale or Dingle. The alternative-names
column is the other half of the value, since it is how a period name reaches a
modern record: Madras resolves through Chennai and Batavia through Jakarta,
both to within a kilometre.

A match is only accepted if the coordinate falls in the province the game puts
the town in. There are a dozen Bostons and several Alexandrias, and the map
carries Cartagena, Córdoba, Granada, Plymouth, Port Royal and Santa Fe twice
over as genuine colonial namesakes — the province check is what tells them
apart.

The check allows about fifteen kilometres of slack, because an exact hit fails
in two ordinary ways that do not mean the gazetteer is wrong. A harbour town
sits on the waterline and at four kilometres to the pixel the raster calls that
sea, which is what happens to Kinsale and Wexford. A town near a frontier lands
a pixel the wrong side of it, which is what happens to Dundalk. In both cases
the gazetteer coordinate is the accurate one and the raster is the
approximation, so the coordinate is kept and only the check is loosened.

**Placing the rest.** Around 400 towns are left. Roughly half are not
settlements at all — "Tripoli Fisheries" is a slot in the economy. The others
are real, and a modern gazetteer has forgotten them largely because this is the
period in which they stopped mattering: Ngazargamu, sacked in 1808; Oyo-Ile,
abandoned in the 1830s; Gorée and Elmina, which became forts rather than towns.

These are spread through their province — each one placed as far as possible
from the towns already there, biased toward low ground, with ports on the
coast. That produces a plausible arrangement, not a correct one, and
`towns.toml` records `source = "derived"` against every one so it is obvious
which is which. `town_overrides.toml` is where a correct position gets recorded
as it is worked out, and an override naming a town its province does not have
is a hard error, so they cannot quietly go stale.

## Authoring

### Moving a border a long way: move the seed

Seeds are in `seeds.toml`, one `id = [lat, lon]` per province, sited on the
province's historical capital or principal town. Moving a seed moves the
catchment around it. Rerun `build`.

### Moving a border precisely: paint the raster

Open `provinces.png` in any paint program. Pick the province's colour with the
eyedropper — never type a hex value, and never guess. Paint with a **hard-edged
brush and anti-aliasing off**, then save as PNG without changing the
dimensions.

Run `mapgen derive`. Any colour that does not match a province is a hard error
naming the offending pixels, which catches a stray anti-aliased edge before it
becomes a phantom province.

Hand edits survive `derive` forever and are destroyed by `build`. If you have
painted corrections you care about, commit them before running `build` again.

### Provinces needing more than one anchor

The flood spreads from anchors and stops at a fixed reach, so two kinds of
province need extra ones, listed under `[anchors]`.

A province spread over separate islands needs one per island. Denmark is the
instructive case: without an anchor on Zealand, Copenhagen goes to Scania,
because Malmö is much nearer it than Jutland is.

A province too large to cross needs anchors spread through it, or its far end
runs out of reach and drops off the map. Greenland is 2,600 km end to end and
takes five.

### Borders the raster gets wrong

Two failure modes are inherent to rasterising at roughly 4 km per pixel, and
neither is fixable by painting:

- A province holding territory across a strait shows a land border where only
  ships ever went. Spain's presidios at Ceuta and Melilla do this.
- A channel narrower than a pixel or two closes up, inventing a land bridge.

`border_overrides.toml` removes and adds edges after derivation. Every entry
needs a `why`. A removal naming a border the raster no longer produces is a
hard error rather than a silent no-op, so overrides cannot quietly go stale as
the map changes underneath them.

## Reading the report

`map_report.txt` is regenerated every run. In rough order of importance:

- Lines beginning `!!` are problems — a province that claimed no land at all.
- **No land neighbours** should contain islands and nothing else. Anything
  continental in that list has been cut off from the map.
- **Smallest provinces** catches seeds that lost their territory to a
  neighbour. Compare against real areas: Malta at 290 km² is right, Malta at
  8,700 km² means it has annexed Sicily's hinterland.
- **Largest seed-to-centroid drifts** finds provinces whose territory ended up
  somewhere other than around their capital.
- **Borders under 60 km** is the list to check against an atlas. This is where
  the raster is least trustworthy, and where straits masquerade as frontiers.

## Known limitations

- **Three provinces reach further than they should**, because their neighbours
  do not exist. Hunan, Shanxi & Shaanxi and Malwa each run about half again
  past their real extent, filling ground that has no province of its own —
  Gansu, and the country south of the Narmada. The alternative is not a better
  border but a hole.
- **Alaska belongs to the Pacific Northwest Nations**, being land-connected
  through British Columbia and within reach. It makes that province very large.
- **Micro-state provinces are province-sized.** Monaco is 8,500 km² and San
  Marino 15,000 km², because a seed claims the catchment around it and there is
  nothing smaller for it to claim. Their populations come from the province
  data and are unaffected, but they take territory from Provence and Emilia.
  Painting is the fix.
- **The map and the province data disagree about 47 coastlines.** The raster
  finds sea against provinces whose `has_coastline` is false, and the map is
  usually the one to believe — Yakutia really does have an Arctic coast. But
  `has_coastline` drives ports, sea zones and trade, so reconciling it is a
  decision about the simulation rather than about the map. `map_report.txt`
  lists them.
- **None of the new geography is read by a rule yet.** Relief, passability,
  named passes, shelf area and river navigability are all loaded and all inert.
- Reach in the military layer is still counted in **hops, not kilometres**. A
  hop across Siberia is a thousand kilometres and a hop in the Rhineland is
  fifty, so an army will march much further east than west. The map now
  supplies the border lengths and centroids needed to measure reach properly.
- Natural Earth's mountain-range polygons are **generalised label outlines**,
  not precise extents, and the set is incomplete — the Altai and the
  Scandinavian mountains are missing. Ranges steer borders well enough at 4 km
  per pixel, but they are not a heightmap.
