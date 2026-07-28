#!/usr/bin/env python3
"""Regenerate docs/PROVINCES.md and docs/FACTIONS.md from the data TOMLs.

Run after editing data/provinces/*.toml or data/factions.toml:
    python3 scripts/generate_docs.py
"""

import re
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def write_lf(path: Path, text: str) -> None:
    """Write text with LF line endings on every platform.

    Path.write_text only grew a `newline` argument in Python 3.10; open() has
    always had one, so route through it to keep working on 3.9.
    """
    with open(path, "w", encoding="utf-8", newline="\n") as fh:
        fh.write(text)


def fmt_pop(value: str) -> str:
    try:
        k = int(value)
    except ValueError:
        return value
    return f"{k / 1000:.1f}M" if k >= 1000 else f"{k}k"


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
        "Pop is real population; Dev is a 1–5 tier. Controller is the 1680 start owner.",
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
                        pop=fmt_pop(p.get("population", "?")),
                        dev=p.get("development", "?"),
                    )
                )
        lines.append("")
        total += len(provinces)

    lines.insert(3, f"**{total} provinces** across {len(files)} continents.")
    write_lf(ROOT / "docs" / "PROVINCES.md", "\n".join(lines) + "\n")
    print(f"docs/PROVINCES.md — {total} provinces")


def parse_towns(block: str) -> list[dict]:
    towns = []
    for tb in block.split("[[provinces.towns]]")[1:]:
        entry = {}
        for line in tb.splitlines():
            if line.startswith("[") :
                break
            m = re.match(r'^(name|good) = "(.*)"$', line)
            if m:
                entry[m.group(1)] = m.group(2)
                continue
            m = re.match(r"^output = (\d)$", line)
            if m:
                entry["output"] = m.group(1)
            if line == "port = true":
                entry["port"] = True
            m = re.match(r'^kind = "(\w+)"$', line)
            if m:
                entry["kind"] = m.group(1)
        if entry:
            towns.append(entry)
    return towns


def generate_towns() -> None:
    files = sorted((ROOT / "data" / "provinces").glob("*.toml"))
    lines = [
        "# Town Reference",
        "",
        "Generated from `data/provinces/*.toml` by `scripts/generate_docs.py` — do not edit by hand.",
        "",
        "ETW-style pre-seeded towns: the first town in each province is its",
        "capital; developed towns carry a working trade, undeveloped towns wait",
        "for population growth. Ports can be trading harbours, fisheries, or naval shipyards.",
        "",
    ]
    total = developed = 0
    for path in files:
        continent = path.stem.replace("_", " ").title()
        lines.append(f"## {continent}")
        lines.append("")
        lines.append("| Province | Pop | Town | Role | Trade | Output |")
        lines.append("|---|---|---|---|---|---|")
        text = path.read_text(encoding="utf-8")
        for b in text.split("[[provinces]]")[1:]:
            pid = re.search(r'^id = "([^"]+)"', b, re.M).group(1)
            pname = re.search(r'^name = "([^"]+)"', b, re.M).group(1)
            pop = re.search(r"^population = (\d+)", b, re.M).group(1)
            for i, t in enumerate(parse_towns(b)):
                total += 1
                role = "capital" if i == 0 else "town"
                if t.get("kind"):
                    role += f" · {t['kind']}"
                elif t.get("port"):
                    role += " · port"
                if t.get("kind") == "shipyard":
                    developed += 1
                    trade = "*naval construction*"
                    output = "—"
                elif "good" in t:
                    developed += 1
                    trade = t["good"].replace("_", " ")
                    output = t.get("output", "1")
                elif "good" not in t:
                    trade = "*undeveloped*"
                    output = "—"
                province_cell = f"{pname} (`{pid}`)" if i == 0 else ""
                pop_cell = fmt_pop(pop) if i == 0 else ""
                lines.append(
                    f"| {province_cell} | {pop_cell} | {t['name']} | {role} | {trade} | {output} |"
                )
        lines.append("")

    lines.insert(
        3,
        f"**{total} towns** ({developed} developed, {total - developed} undeveloped).",
    )
    write_lf(ROOT / "docs" / "TOWNS.md", "\n".join(lines) + "\n")
    print(f"docs/TOWNS.md — {total} towns ({developed} developed)")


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
        "Haven micro-states (single province, under 150k people) sit outside",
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
    write_lf(ROOT / "docs" / "FACTIONS.md", "\n".join(lines) + "\n")
    print(f"docs/FACTIONS.md — {len(factions)} factions")



def generate_units() -> None:
    units = parse_blocks(ROOT / "data" / "units.toml", "units")
    # parse_blocks misses list values; re-scan cultures/factions per block.
    raw = (ROOT / "data" / "units.toml").read_text(encoding="utf-8")
    lists = []
    for b in raw.split("[[units]]")[1:]:
        m_c = re.search(r'^cultures = \[([^\]]*)\]', b, re.M)
        m_f = re.search(r'^factions = \[([^\]]*)\]', b, re.M)
        lists.append((
            re.findall(r'"([^"]+)"', m_c.group(1)) if m_c else [],
            re.findall(r'"([^"]+)"', m_f.group(1)) if m_f else [],
        ))

    lines = [
        "# Unit Reference",
        "",
        "Generated from `data/units.toml` by `scripts/generate_docs.py` — do not edit by hand.",
        "",
        f"**{len(units)} unit templates**, gated by military culture and era.",
        "Units listed with a Factions entry are exclusive to those factions.",
        "",
        "| Unit | Role | Cultures | Years | Power | Gold | Men | Factions |",
        "|---|---|---|---|---|---|---|---|",
    ]
    for u, (cultures, factions) in zip(units, lists):
        years = f"{u.get('from', '1680')}\u2013{u.get('until', '1820')}"
        lines.append(
            "| {name} | {role} | {cult} | {years} | {power} | {gold} | {men} | {fac} |".format(
                name=u.get("name", "?"),
                role=u.get("role", "?").replace("_", " "),
                cult=", ".join(c.replace("_", " ") for c in cultures),
                years=years,
                power=u.get("power", "?"),
                gold=u.get("gold_cost", "?"),
                men=u.get("men", "?"),
                fac=", ".join(factions) if factions else "\u2014",
            )
        )
    # Naval roster appended from ships.toml
    ships = parse_blocks(ROOT / "data" / "ships.toml", "ships")
    raw_s = (ROOT / "data" / "ships.toml").read_text(encoding="utf-8")
    ship_lists = []
    for b in raw_s.split("[[ships]]")[1:]:
        m_c = re.search(r'^cultures = \[([^\]]*)\]', b, re.M)
        m_f = re.search(r'^factions = \[([^\]]*)\]', b, re.M)
        ship_lists.append((
            re.findall(r'"([^"]+)"', m_c.group(1)) if m_c else [],
            re.findall(r'"([^"]+)"', m_f.group(1)) if m_f else [],
        ))
    lines += [
        "",
        f"## Naval roster ({len(ships)} ship templates)",
        "",
        "| Ship | Role | Cultures | Years | Power | Gold | Crew | Factions |",
        "|---|---|---|---|---|---|---|---|",
    ]
    for u, (cultures, factions) in zip(ships, ship_lists):
        years = f"{u.get('from', '1680')}\u2013{u.get('until', '1820')}"
        lines.append(
            "| {name} | {role} | {cult} | {years} | {power} | {gold} | {crew} | {fac} |".format(
                name=u.get("name", "?"),
                role=u.get("role", "?").replace("_", " "),
                cult=", ".join(c.replace("_", " ") for c in cultures),
                years=years,
                power=u.get("power", "?"),
                gold=u.get("gold_cost", "?"),
                crew=u.get("crew", "?"),
                fac=", ".join(factions) if factions else "\u2014",
            )
        )
    write_lf(ROOT / "docs" / "UNITS.md", "\n".join(lines) + "\n")
    print(f"docs/UNITS.md \u2014 {len(units)} unit + {len(ships)} ship templates")


if __name__ == "__main__":
    (ROOT / "docs").mkdir(exist_ok=True)
    generate_provinces()
    generate_factions()
    generate_towns()
    generate_units()
