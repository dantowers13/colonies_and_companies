# Colonies & Companies

A grand strategy game of the long eighteenth century, 1680 to 1820 — a
spiritual successor to *Empire: Total War* with a great deal more simulation
underneath it.

![The world in 1680, in 304 provinces](docs/images/world.png)

You govern any nation on Earth. Not only Britain and France, but the Ashanti,
the Haudenosaunee, the Marathas, the Kalaallit of Greenland, and the buccaneers
of Tortuga. The same systems model British expansion and Cherokee survival,
because they are the same systems.

The premise is that the colonial century has a shape, and that shape can be
simulated rather than scripted. Mercantilism drives colonisation; colonisation
generates wealth and grievance in the same motion; Enlightenment ideas arm the
grievance with a vocabulary; revolution breaks the empires apart. Nothing in
that chain is on a timer. The American Revolution happens when colonial
grievance, Enlightenment penetration and a trigger align — which in most
campaigns is somewhere near 1776, and in some campaigns is not.

**Status: the simulation kernel is complete and validated, and a Godot 4
client is being built over it** (map, province inspector, turn loop and event
feed so far; see [godot/README.md](godot/README.md)). A 140-year campaign runs headless in about forty
seconds and produces a plausible 1820: Qing, France, the Mughals, the Ottomans
and the Habsburgs as great powers, South American republics winning
independence, coalition wars in the Spanish-Succession mould, and Calcutta
growing on roughly its historical schedule. 155 tests pass, including
two full campaigns that check the great powers and the microstates of 1820.

## Running it

Rust stable is the only requirement.

```sh
cargo run --release -- play                # play a campaign at the terminal
cargo run --release -- play --faction maratha
cargo run --release -- run --ticks 560     # 140 years, headless, then a summary
cargo run --release -- info                # the world as it stands in 1680
cargo test --release
```

`play` gives you the whole simulation through a text interface: provinces and
their towns, the market, wars, armies and fleets, tariffs, colonial
development, standing orders, diplomacy with the AI's reasoning shown, and
save/load. It is not a placeholder for the real client so much as the thing the
real client will be a view onto.

There is deliberately no score. These campaigns are played for the story.

## What is simulated

**Economy.** Regional markets linked by a route network where sea carriage
costs about a sixth of land. Goods seek the best net price, so the triangular
trade and the Baltic grain run emerge rather than being written down. Demand is
anchored to production at campaign start, which means supply and demand can
diverge and produce real commodity cycles — a boom draws planting, planting
produces a glut, the glut ruins somebody. Tariffs, navigation acts and
blockades redirect the flows; smuggling answers the tariffs. Bankruptcy is a
legitimate state with consequences that compound.

**Colonies.** Loyalty and grievance per province, independence crises that
spawn real factions, chartered companies that grow autonomous, and the slave
trade modelled as an economic system with demographic and political
consequences in the places it delivers to. The game does not sanitise this;
it is the century's central engine and it is modelled as one.

**War.** 63 unit templates across nine military cultures, era-gated so that the
European military revolution arrives on its own schedule — the Qing never drill
line infantry, sepoys appear from 1745, the Nizam-i Cedid from 1792. Armies
march along real province borders. Battles weigh fielded quality far above raw
manpower, which is the Plassey principle. Twenty ship types from First Rates to
war canoes; fleets are built at shipyards, blockades follow from sea control,
and an amphibious invasion cannot cross a sea somebody else commands.

**Diplomacy and politics.** Alliances gated by geography except where a shared
enemy overrides it, protectorates over micro-states, ten-year truces, war aims
weighted by what is actually reachable. Domestic factions, government types,
religion and the spread of Enlightenment ideas along trade routes and borders.

## The map

`data/map/provinces.png` is an 8192×4096 raster in which every pixel is
coloured by the province owning it, and it is the authoritative statement of
where the 304 provinces are. Adjacency, area, relief and everything else are
*measured* off it.

This is the *Empire: Total War* approach, chosen for its reasons. A raster
cannot have slivers, gaps or unclosed rings — two provinces are neighbours
exactly when their pixels touch. It is directly paintable, so correcting a
border is a brush stroke. And it is the render primitive the Godot client will
sample, colouring provinces through a palette texture rewritten each tick.

It is built by `tools/mapgen` from Natural Earth's 4,596 administrative units:
a flood outward from 304 hand-placed seed points, priced by what the ground
costs to cross, then snapped back onto real administrative boundaries. Borders
end up on rivers and watersheds because that is where the flood is slowest,
which is also why real frontiers went there.

![Europe, where the borders follow real administrative lines](docs/images/europe.png)

Europe is where that shows. Those frontiers sit on real county and department
boundaries — Ireland's four provinces are assembled out of whole counties,
France's out of departments — because roughly eight units in ten fall clearly
enough inside one province to be snapped to it entire. Where no such line
exists, in Siberia and the Sahara and the Australian interior, the borders
follow ridges and rivers instead, and look visibly smoother for it.

The map measures true. Iceland comes out at 101,769 km² against a real 103,000,
Ireland's four provinces at 83,386 against 84,421. Frontiers are classified by
what runs along them — the Chile/Río de la Plata border reads as mountain
because the Andes are there, Egypt/Tripoli as desert. Every frontier carries an
elevation profile, so the Paris basin is crossable on any bearing and the
Venetian frontier with the Tyrol is a queue for a pass.

**[docs/MAP.md](docs/MAP.md) explains the whole pipeline and how to correct
it.** The map is not a dependency of the engine: `mapgen` is a separate
workspace crate, and a campaign never opens an image.

```sh
python scripts/fetch_map_data.py         # once: Natural Earth, GeoNames, ETOPO2
cargo run --release -p mapgen -- build   # rebuild the raster and derive from it
cargo run --release -p mapgen -- derive  # re-derive after painting a correction
```

The two images above are written by the same command, into `docs/images/`. The
raster itself is 8192×4096 of flat identifier colours and unreadable at a
glance; these are the same data drawn to be looked at, and they regenerate with
the map so the picture cannot drift from the thing it is a picture of.

## Layout

```
src/            the simulation engine, a library with a CLI over it
  model/        provinces, factions, economy, military, geography, ...
  simulation/   the turn loop and every system that runs inside it
  data/         loading and validation
tools/mapgen/   the offline map pipeline. Not a dependency of the engine.
data/           the world: provinces, factions, goods, units, ships, events
  map/          the raster and everything derived from it
docs/           generated references, plus MAP.md which is written by hand
tests/          integration tests, including historical plausibility
```

Reference documents are regenerated by `python scripts/generate_docs.py` and
checked by CI:
[PROVINCES](docs/PROVINCES.md) ·
[FACTIONS](docs/FACTIONS.md) ·
[TOWNS](docs/TOWNS.md) ·
[UNITS](docs/UNITS.md) ·
[MAP](docs/MAP.md)

## Working on it

**The TOML under `data/` is the source of truth.** It began life generated from
a design spreadsheet, but it has been hand-edited ever since and the
bootstrapping scripts have been removed — they would now overwrite Greenland,
the Irish provinces and the Chinese splits. They remain in the git history if
they are ever wanted.

Files under `data/map/` marked `DERIVED` in their header are written by
`mapgen`. Edit the inputs instead: `seeds.toml` to move a province, the raster
itself to correct a border precisely, and the several `*_overrides.toml` files
to correct something the derivation cannot know. Overrides that no longer apply
are hard errors rather than silent no-ops, so they cannot rot.

`data/map/cache/` holds several hundred megabytes of upstream geodata and is
not committed; `fetch_map_data.py` refills it.

## Sources and licence

The code is MIT. The world data is hand-authored from historical sources.

Geodata comes from [Natural Earth](https://www.naturalearthdata.com/) (public
domain), [GeoNames](https://www.geonames.org/) (CC BY 4.0) for settlement
positions, and NOAA's ETOPO2v2 for elevation and bathymetry.
