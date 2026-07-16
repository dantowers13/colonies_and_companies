#!/usr/bin/env python3
"""Correct per-province sea_zone_access.

generate_world.py assigned every province the union of its *subregion's*
sea zones, which put landlocked steppe on the South China Sea, Egypt on the
West African coast, and Pacific Chile on the North Atlantic. This script
rewrites sea_zone_access per province from real geography. Provinces not
listed here keep their current value.
"""

import re
from pathlib import Path

ZONES = {
    # ── Africa ──────────────────────────────────────────────────────────
    "morocco": ["western_mediterranean", "north_atlantic"],
    "algiers": ["western_mediterranean"],
    "tunis": ["western_mediterranean"],
    "tripoli": ["western_mediterranean", "eastern_mediterranean"],
    "egypt": ["eastern_mediterranean", "red_sea"],
    "senegambia": ["west_africa_coast"],
    "futa_jallon_upper_guinea": ["west_africa_coast"],
    "akan_coast": ["gulf_of_guinea"],
    "aja_coast": ["gulf_of_guinea"],
    "benin": ["gulf_of_guinea"],
    "niger_delta": ["gulf_of_guinea"],
    "kongo": ["south_atlantic"],
    "ndongo_angola": ["south_atlantic"],
    "loango_coast": ["south_atlantic", "gulf_of_guinea"],
    "horn_of_africa": ["red_sea", "east_africa_coast"],
    "swahili_coast": ["east_africa_coast"],
    "kilwa_southern_swahili": ["east_africa_coast"],
    "makua_coast": ["east_africa_coast", "indian_ocean_west"],
    "khoikhoi_lands_cape": ["south_africa_cape"],
    "madagascar": ["indian_ocean_west", "east_africa_coast"],
    # ── Americas ────────────────────────────────────────────────────────
    "new_england": ["north_atlantic"],
    "new_york_new_jersey": ["north_atlantic"],
    "pennsylvania_delaware": ["north_atlantic"],
    "virginia_maryland": ["north_atlantic"],
    "carolinas": ["north_atlantic"],
    "hudson_bay_territory": ["hudson_bay"],
    "canada_new_france": ["north_atlantic"],
    "acadia": ["north_atlantic"],
    "louisiana_illinois_country": ["gulf_of_mexico"],
    "pacific_northwest_nations": ["north_pacific"],
    "jamaica": ["caribbean_sea"],
    "barbados": ["caribbean_sea", "north_atlantic"],
    "leeward_islands_english": ["caribbean_sea", "north_atlantic"],
    "saint_domingue": ["caribbean_sea"],
    "martinique_guadeloupe": ["caribbean_sea", "north_atlantic"],
    "santo_domingo": ["caribbean_sea", "north_atlantic"],
    "cuba": ["caribbean_sea", "gulf_of_mexico"],
    "dutch_antilles": ["caribbean_sea"],
    "danish_west_indies": ["caribbean_sea"],
    "tortuga": ["caribbean_sea"],
    "central_mexico": ["gulf_of_mexico", "north_pacific"],
    "central_america": ["caribbean_sea", "north_pacific"],
    "panama": ["caribbean_sea", "south_pacific"],
    "coastal_peru_lima": ["south_pacific"],
    "rio_de_la_plata": ["south_atlantic"],
    "chile": ["south_pacific"],
    "new_granada": ["caribbean_sea", "south_pacific"],
    "ne_brazil_bahia_pernambuco": ["south_atlantic"],
    "se_brazil_rio_sao_paulo": ["south_atlantic"],
    "grao_para_amazon": ["north_atlantic"],
    "southern_brazil_colonia": ["south_atlantic"],
    "mapuche_araucania": ["south_pacific"],
    "timucua_la_florida": ["north_atlantic", "gulf_of_mexico"],
    "bermuda": ["north_atlantic"],
    "guiana_coast": ["north_atlantic"],
    # ── Asia ────────────────────────────────────────────────────────────
    "western_anatolia": ["eastern_mediterranean", "black_sea"],
    "southern_anatolia_cilicia": ["eastern_mediterranean"],
    "palestine": ["eastern_mediterranean"],
    "lebanon": ["eastern_mediterranean"],
    "basra": ["persian_gulf"],
    "hejaz": ["red_sea"],
    "yemen": ["red_sea", "arabian_sea"],
    "oman": ["arabian_sea", "persian_gulf"],
    "persian_gulf_coast": ["persian_gulf"],
    "eastern_bengal_dhaka": ["bay_of_bengal"],
    "gujarat": ["arabian_sea"],
    "sindh": ["arabian_sea"],
    "maratha_homeland": ["arabian_sea"],
    "malabar_coast": ["arabian_sea"],
    "coromandel_coast": ["bay_of_bengal"],
    "ceylon": ["bay_of_bengal", "arabian_sea"],
    "madurai_deep_south": ["bay_of_bengal"],
    "turkmen_lands": [],  # Caspian only — landlocked in this model
    "kamchatka_pacific_coast": ["north_pacific", "arctic_ocean"],
    "dagestan_north_caucasus": [],  # Caspian only — landlocked in this model
    "circassia": ["black_sea"],
    "zhili_northern_china": ["east_china_sea"],
    "jiangnan_lower_yangtze": ["east_china_sea"],
    "fujian_south_coast": ["east_china_sea", "south_china_sea"],
    "guangdong_canton": ["south_china_sea"],
    "shandong": ["east_china_sea"],
    "manchuria": ["east_china_sea"],
    "taiwan": ["east_china_sea", "south_china_sea"],
    "eastern_japan_kanto": ["north_pacific", "philippine_sea"],
    "western_japan_kansai": ["east_china_sea", "philippine_sea"],
    "kyushu": ["east_china_sea", "philippine_sea"],
    "korea": ["east_china_sea"],
    "ayutthaya_siam": ["south_china_sea", "bay_of_bengal"],
    "toungoo_burma": ["bay_of_bengal"],
    "ang_ngoai_tonkin": ["south_china_sea"],
    "ang_trong_cochinchina": ["south_china_sea"],
    "cambodia": ["south_china_sea"],
    "java_dutch_voc": ["south_china_sea", "indian_ocean_east"],
    "maluku_spice_islands": ["south_china_sea", "philippine_sea"],
    "makassar_sulawesi": ["south_china_sea"],
    "aceh": ["indian_ocean_east", "bay_of_bengal", "south_china_sea"],
    "johor_malay_peninsula": ["south_china_sea", "indian_ocean_east"],
    "banten": ["south_china_sea", "indian_ocean_east"],
    "borneo": ["south_china_sea"],
    "philippines": ["south_china_sea", "philippine_sea"],
    "sulu_mindanao": ["south_china_sea", "philippine_sea"],
    # ── Europe ──────────────────────────────────────────────────────────
    "normandy": ["english_channel"],
    "brittany": ["english_channel", "bay_of_biscay"],
    "picardy": ["english_channel", "north_sea"],
    "languedoc": ["western_mediterranean"],
    "provence": ["western_mediterranean"],
    "guyenne": ["bay_of_biscay"],
    "roussillon": ["western_mediterranean"],
    "poitou": ["bay_of_biscay"],
    "andalusia": ["western_mediterranean", "north_atlantic"],
    "catalonia": ["western_mediterranean"],
    "valencia": ["western_mediterranean"],
    "galicia": ["north_atlantic", "bay_of_biscay"],
    "balearic_islands": ["western_mediterranean"],
    "murcia": ["western_mediterranean"],
    "portugal": ["north_atlantic"],
    "algarve": ["north_atlantic"],
    "spanish_netherlands": ["north_sea", "english_channel"],
    "kingdom_of_naples": ["western_mediterranean", "adriatic_sea"],
    "kingdom_of_sicily": ["western_mediterranean", "eastern_mediterranean"],
    "sardinia": ["western_mediterranean"],
    "london_southeast_england": ["english_channel", "north_sea"],
    "southwest_england": ["english_channel", "irish_sea", "north_atlantic"],
    "northern_england": ["north_sea", "irish_sea"],
    "wales": ["irish_sea"],
    "lowland_scotland": ["north_sea", "irish_sea"],
    "highland_scotland": ["north_atlantic", "north_sea"],
    "the_pale_leinster": ["irish_sea"],
    "western_ireland": ["north_atlantic", "irish_sea"],
    "holland": ["north_sea"],
    "east_prussia": ["baltic_sea"],
    "pomerania": ["baltic_sea"],
    "mecklenburg": ["baltic_sea"],
    "croatia": ["adriatic_sea"],
    "rumelia_thrace": ["black_sea", "eastern_mediterranean"],
    "greece": ["eastern_mediterranean", "adriatic_sea"],
    "albania": ["adriatic_sea"],
    "macedonia": ["eastern_mediterranean"],
    "crete": ["eastern_mediterranean"],
    "morea_peloponnese": ["eastern_mediterranean", "adriatic_sea"],
    "royal_prussia": ["baltic_sea"],
    "courland": ["baltic_sea"],
    "archangelsk": ["arctic_ocean"],
    "denmark": ["north_sea", "baltic_sea"],
    "norway": ["north_sea", "north_atlantic", "arctic_ocean"],
    "iceland": ["north_atlantic", "arctic_ocean"],
    "faroe_islands": ["north_atlantic"],
    "sweden": ["baltic_sea", "north_sea"],
    "scania": ["baltic_sea", "north_sea"],
    "finland": ["baltic_sea"],
    "swedish_baltic_provinces": ["baltic_sea"],
    "republic_of_venice": ["adriatic_sea"],
    "papal_states": ["western_mediterranean", "adriatic_sea"],
    "grand_duchy_of_tuscany": ["western_mediterranean"],
    "republic_of_genoa": ["western_mediterranean"],
    "corsica": ["western_mediterranean"],
    "monaco": ["western_mediterranean"],
    "malta": ["western_mediterranean", "eastern_mediterranean"],
    "ragusa": ["adriatic_sea"],
    "crimea": ["black_sea"],
    # ── Oceania ─────────────────────────────────────────────────────────
    "tonga": ["south_pacific"],
    "samoa": ["south_pacific"],
    "fiji": ["south_pacific"],
    "hawai_i": ["north_pacific"],
    "aotearoa_new_zealand": ["south_pacific"],
    "eora_eastern_nations": ["south_pacific"],
    "yolngu_western_nations": ["indian_ocean_east"],
    "mariana_islands": ["philippine_sea", "north_pacific"],
    "caroline_marshall_islands": ["philippine_sea", "north_pacific"],
}


def main() -> None:
    root = Path(__file__).resolve().parent.parent
    valid = set(
        re.findall(r'^id = "([^"]+)"', (root / "data" / "sea_zones.toml").read_text(), re.M)
    )
    for zones in ZONES.values():
        bad = set(zones) - valid
        assert not bad, f"unknown sea zones: {bad}"

    changed = 0
    applied = set()
    for path in sorted((root / "data" / "provinces").glob("*.toml")):
        text = path.read_text(encoding="utf-8")
        out_lines = []
        current_id = None
        for line in text.splitlines(keepends=True):
            m = re.match(r'^id = "([^"]+)"', line)
            if m:
                current_id = m.group(1)
            if line.startswith("sea_zone_access = ") and current_id in ZONES:
                zones = ZONES[current_id]
                zone_str = ", ".join(f'"{z}"' for z in zones)
                new_line = f"sea_zone_access = [{zone_str}]\n"
                if new_line != line:
                    changed += 1
                line = new_line
                applied.add(current_id)
            out_lines.append(line)
        path.write_text("".join(out_lines), encoding="utf-8")

    missing = set(ZONES) - applied
    print(f"Corrected {changed} provinces.")
    if missing:
        print("Never matched (check ids!):", ", ".join(sorted(missing)))


if __name__ == "__main__":
    main()
