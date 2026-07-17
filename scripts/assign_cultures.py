#!/usr/bin/env python3
"""Assign a military_culture to every faction in data/factions.toml."""

import re
from pathlib import Path

CULTURES = {
    "western_european": [
        "france", "england", "scotland", "spain", "portugal", "netherlands",
        "denmark", "sweden", "habsburg", "prussia", "bavaria", "saxony",
        "hanover", "hesse_kassel", "palatinate", "wurttemberg", "wurzburg",
        "cologne", "liege", "mecklenburg", "lorraine", "savoy", "genoa",
        "venice", "tuscany", "modena_parma", "papal_states", "san_marino",
        "monaco", "andorra", "knights_of_st_john", "ragusa", "switzerland",
        "courland", "voc", "wic", "hudsons_bay_company", "pirate_republic",
        "isle_of_man",
    ],
    "eastern_european": ["russia", "poland", "transylvania", "wallachia", "moldavia"],
    "islamic_gunpowder": [
        "ottoman", "safavid", "morocco", "algiers", "tunis", "tripoli",
        "oman", "zaidi_imamate", "mount_lebanon", "harar", "kartli",
    ],
    "south_asian": [
        "mughal", "maratha", "mysore", "golconda", "bijapur", "rajputs",
        "calicut", "madurai", "kandy",
    ],
    "east_asian": [
        "qing", "joseon", "tokugawa", "tibet", "ayutthaya", "toungoo",
        "cambodia", "lan_na", "lan_xang", "tonkin", "cochinchina", "aceh",
        "johor", "banten", "mataram", "gowa", "sulu",
    ],
    "steppe_nomad": [
        "crimean_khanate", "kazakh_great", "kazakh_lesser", "kazakh_middle",
        "kalmyk", "dzungar", "mongolia", "khiva", "bukhara",
    ],
    "indigenous_american": [
        "cherokee", "creek", "haudenosaunee", "comanche", "pawnee", "pueblo",
        "tlingit", "mapuche", "tupi",
    ],
    "african": [
        "ethiopia", "bornu", "kano", "oyo", "benin", "allada", "bonny",
        "cayor", "segou", "susu", "denkyira", "kongo", "loango", "lunda",
        "bunyoro", "kilwa", "rozvi", "sakalava",
    ],
    "oceanian": [
        "tonga", "samoa", "fiji", "hawaii", "maori", "micronesia",
        "aboriginal_eastern", "aboriginal_western",
    ],
}

BY_ID = {fid: culture for culture, ids in CULTURES.items() for fid in ids}


def main() -> None:
    path = Path(__file__).resolve().parent.parent / "data" / "factions.toml"
    text = path.read_text(encoding="utf-8")
    blocks = text.split("[[factions]]")
    out = [blocks[0]]
    missing = []
    for b in blocks[1:]:
        fid = re.search(r'^id = "([^"]+)"', b, re.M).group(1)
        culture = BY_ID.get(fid)
        if culture is None:
            missing.append(fid)
        elif "military_culture" not in b:
            b = re.sub(
                r'(^primary_faith = "[^"]+"$)',
                rf'\1\nmilitary_culture = "{culture}"',
                b,
                count=1,
                flags=re.M,
            )
        out.append(b)
    assert not missing, f"no culture assigned for: {missing}"
    path.write_text("[[factions]]".join(out), encoding="utf-8")
    print(f"Assigned cultures to {len(blocks) - 1} factions.")


if __name__ == "__main__":
    main()
