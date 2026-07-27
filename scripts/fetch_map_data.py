#!/usr/bin/env python3
"""Download the Natural Earth vectors the map pipeline builds from.

These files are large, upstream, and identical for everyone, so they are not
committed. The committed artefact is data/map/provinces.png and the TOML
derived from it — this script only refills the cache the raster was built from.

    python scripts/fetch_map_data.py
    cargo run --release -p mapgen -- build

Natural Earth is public domain (https://www.naturalearthdata.com/about/terms-of-use/).
"""

import io
import sys
import urllib.request
import zipfile
from pathlib import Path

CACHE = Path(__file__).resolve().parent.parent / "data" / "map" / "cache"

BASE = "https://raw.githubusercontent.com/nvkelso/natural-earth-vector/master/geojson"

FILES = {
    # 4,596 first-order administrative units worldwide — the atoms provinces
    # are assembled from.
    "admin1.geojson": f"{BASE}/ne_10m_admin_1_states_provinces.geojson",
    # Landmass outlines, used to catch coastline and small islands that the
    # admin-1 layer leaves uncovered.
    "land.geojson": f"{BASE}/ne_10m_land.geojson",
    # Ocean outlines — for the sea zone partition.
    "ocean.geojson": f"{BASE}/ne_10m_ocean.geojson",
    # ── Physical features ─────────────────────────────────────────────────────
    # These do two jobs. They are cut out of or laid over the land so the map
    # knows where water and high ground are, and they steer the assignment
    # flood, so province borders settle on rivers and ridges the way real
    # frontiers did instead of on geometric bisectors.
    "lakes.geojson": f"{BASE}/ne_10m_lakes.geojson",
    "rivers.geojson": f"{BASE}/ne_10m_rivers_lake_centerlines.geojson",
    # Named physical regions: mountain ranges, deserts, plains, plateaux, basins.
    "regions.geojson": f"{BASE}/ne_10m_geography_regions_polys.geojson",
    # 7,342 populated places. Good alternative names, but only the large
    # cities — GeoNames below supplies the rest.
    "places.geojson": f"{BASE}/ne_10m_populated_places.geojson",
}

# GeoNames: every settlement over 500 people, with alternative names. Natural
# Earth alone knows about six in ten of the game's towns; it carries Dublin and
# Cork but not Kinsale or Dingle, and a town it does not know has to be guessed
# at. This closes most of that gap, and its alternatenames column is how a
# period name reaches a modern record — Madras is listed against Chennai.
#
# Licensed CC BY 4.0 (https://www.geonames.org/).
GEONAMES_URL = "https://download.geonames.org/export/dump/cities500.zip"
GEONAMES_MEMBER = "cities500.txt"


def fetch_geonames() -> bool:
    target = CACHE / GEONAMES_MEMBER
    if target.exists():
        print(f"  have {GEONAMES_MEMBER} ({target.stat().st_size / 1e6:.0f} MB)")
        return True
    print(f"  fetching {GEONAMES_MEMBER} …", flush=True)
    try:
        with urllib.request.urlopen(GEONAMES_URL, timeout=300) as response:
            payload = response.read()
        with zipfile.ZipFile(io.BytesIO(payload)) as archive:
            archive.extract(GEONAMES_MEMBER, CACHE)
    except Exception as exc:  # noqa: BLE001 - report and carry on with NE alone
        print(f"  failed: {exc}", file=sys.stderr)
        print("  towns will fall back to Natural Earth and spread placement.")
        return False
    print(f"    {target.stat().st_size / 1e6:.0f} MB")
    return True

# ETOPO2v2c: elevation and bathymetry in one grid, two arc-minutes, metres,
# as a headerless little-endian int16 array. Depths are negative elevations, so
# how high a pass is and how deep an anchorage is come from the same file.
#
# 73 MB compressed, 117 MB on disk. Everything else here is a few megabytes, so
# it is fetched separately and the map still builds without it — just with
# nothing to say about relief, depth or how hard a frontier is to cross.
ETOPO_URL = (
    "https://www.ngdc.noaa.gov/mgg/global/relief/ETOPO2/ETOPO2v2-2006/"
    "ETOPO2v2c/raw_binary/ETOPO2v2c_i2_LSB.zip"
)
ETOPO_MEMBER = "ETOPO2v2c_i2_LSB.bin"


def fetch_etopo() -> bool:
    target = CACHE / ETOPO_MEMBER
    if target.exists():
        print(f"  have {ETOPO_MEMBER} ({target.stat().st_size / 1e6:.0f} MB)")
        return True
    print(f"  fetching {ETOPO_MEMBER} (73 MB compressed) …", flush=True)
    try:
        with urllib.request.urlopen(ETOPO_URL, timeout=600) as response:
            payload = response.read()
        with zipfile.ZipFile(io.BytesIO(payload)) as archive:
            archive.extract(ETOPO_MEMBER, CACHE)
    except Exception as exc:  # noqa: BLE001 - report and carry on without relief
        print(f"  failed: {exc}", file=sys.stderr)
        print("  the map will build, but without relief, depths or passability.")
        return False
    print(f"    {target.stat().st_size / 1e6:.0f} MB")
    return True


def main() -> int:
    CACHE.mkdir(parents=True, exist_ok=True)
    for name, url in FILES.items():
        target = CACHE / name
        if target.exists():
            print(f"  have {name} ({target.stat().st_size / 1e6:.1f} MB)")
            continue
        print(f"  fetching {name} …", flush=True)
        try:
            urllib.request.urlretrieve(url, target)
        except Exception as exc:  # noqa: BLE001 - report and stop, whatever it was
            print(f"  failed: {exc}", file=sys.stderr)
            target.unlink(missing_ok=True)
            return 1
        print(f"    {target.stat().st_size / 1e6:.1f} MB")
    fetch_etopo()
    fetch_geonames()
    print(f"Cache ready: {CACHE}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
