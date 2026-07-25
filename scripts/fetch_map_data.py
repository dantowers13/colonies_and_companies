#!/usr/bin/env python3
"""Download the Natural Earth vectors the map pipeline builds from.

These files are large, upstream, and identical for everyone, so they are not
committed. The committed artefact is data/map/provinces.png and the TOML
derived from it — this script only refills the cache the raster was built from.

    python scripts/fetch_map_data.py
    cargo run --release -p mapgen -- build

Natural Earth is public domain (https://www.naturalearthdata.com/about/terms-of-use/).
"""

import sys
import urllib.request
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
}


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
    print(f"Cache ready: {CACHE}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
