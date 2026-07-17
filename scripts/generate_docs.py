#!/usr/bin/env python3
"""Regenerate docs/PROVINCES.md and docs/FACTIONS.md from the data TOMLs.

Run after editing data/provinces/*.toml or data/factions.toml:
    python3 scripts/generate_docs.py
"""

import re
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def parse_blocks(path: Path, header: str) -> list[dict]:
    """Cheap single-level TOML array-of-tables parser (no dependencies)."""
    blocks = path.read_text(encoding="utf-8").split(f"[[{header}]]")
    out = []
    for b in blocks[1:]:
        entry = {}
        for line in b.splitlines():
            # A nested table ([[provinces.emerging_nations]], [events.trigger]…)
            # ends the top-level key section — stop before its keys shadow ours.
            if line.startswith("["):
                break
            m = re.match(r'^([a-z_]+) = "(.*)"$', line)
            if m:
                entry[m.group(1)] = m.group(2)
                continue
            m = re.match(r"^([a-z_]+) = ([0-9.]+)$", line)
            if m:
                entry[m.group(1)] = m.group(2)
        if entry:
            out.append(entry)
    return out


def generate_provinces() -> None:
    files = sorted((ROOT / "data" / "provinces").glob("*.toml"))
    lines = [
        "# Province Reference",
        "",
        "Generated from `data/provinces/*.toml` by `scripts/generate_docs.py` — do not edit by hand.",
        "",
        "Governance: core = Core territory, crown/charter = colony, trading_post,",
        "company = Company territory, vassal = Vassal/tributary, frontier = ungoverned.",
        "Pop/Dev are 1–5 tiers. Controller is the 1680 start owner.",
        "",
    ]
    total = 0
    for path in files:
        provinces = parse_blocks(path, "provinces")
        continent = path.stem.replace("_", " ").title()
        lines.append(f"## {continent} ({len(provinces)} provinces)")
        lines.append("")
        lines.append("| ID | Name | Subregion | Controller (1680) | Governance | Pop | Dev |")
        lines.append("|---|---|---|---|---|---|---|")
        by_subregion = defaultdict(list)
        for p in provinces:
            by_subregion[p.get("subregion", "?")].append(p)
        for subregion in sorted(by_subregion):
            for p in sorted(by_subregion[subregion], key=lambda x: x.get("id", "")):
                lines.append(
                    "| {id} | {name} | {sub} | {ctrl} | {gov} | {pop} | {dev} |".format(
                        id=p.get("id", "?"),
                        name=p.get("name", "?"),
                        sub=subregion,
                        ctrl=p.get("controller", "—"),
                        gov=p.get("governance", "?").replace("_", " "),
                        pop=p.get("population", "?"),
                        dev=p.get("development", "?"),
                    )
                )
        lines.append("")
        total += len(provinces)

    lines.insert(3, f"**{total} provinces** across {len(files)} continents.")
    (ROOT / "docs" / "PROVINCES.md").write_text("\n".join(lines) + "\n", encoding="utf-8")
    print(f"docs/PROVINCES.md — {total} provinces")


def generate_factions() -> None:
    factions = parse_blocks(ROOT / "data" / "factions.toml", "factions")

    # Count starting provinces per controller.
    counts: dict[str, int] = defaultdict(int)
    for path in (ROOT / "data" / "provinces").glob("*.toml"):
        for p in parse_blocks(path, "provinces"):
            if "controller" in p:
                counts[p["controller"]] += 1

    lines = [
        "# Faction Reference",
        "",
        "Generated from `data/factions.toml` by `scripts/generate_docs.py` — do not edit by hand.",
        "",
        f"**{len(factions)} factions.** Provinces = starting count in 1680.",
        "Haven micro-states (single province, population tier 1) sit outside",
        "great-power war and diplomacy and earn a neutral-flag trade premium.",
        "",
        "| ID | Name | Adjective | Government | Capital | Provinces (1680) |",
        "|---|---|---|---|---|---|",
    ]
    for f in sorted(factions, key=lambda x: x.get("id", "")):
        fid = f.get("id", "?")
        lines.append(
            "| {id} | {name} | {adj} | {gov} | {cap} | {n} |".format(
                id=fid,
                name=f.get("name", "?"),
                adj=f.get("adjective", "?"),
                gov=f.get("government_type", "?").replace("_", " "),
                cap=f.get("capital", "?"),
                n=counts.get(fid, 0),
            )
        )
    (ROOT / "docs" / "FACTIONS.md").write_text("\n".join(lines) + "\n", encoding="utf-8")
    print(f"docs/FACTIONS.md — {len(factions)} factions")


if __name__ == "__main__":
    (ROOT / "docs").mkdir(exist_ok=True)
    generate_provinces()
    generate_factions()
