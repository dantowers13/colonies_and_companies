#!/usr/bin/env python3
"""Set every province to a historically defensible c.1680 population.

Values in thousands. Anchors: world ~600M; China ~140M (Kangxi recovery);
India ~150M; Europe ~100M (France 20M, England+Wales 5.4M, Spain 7M,
HRE ~20M, PLC ~10M, Russia ~14M); Japan ~26M; Korea ~11M; Ottoman ~25M;
Africa (modelled coast/kingdom coverage) ~47M; post-Columbian-collapse
Americas ~12M. Modelled world total lands near ~430M because interior
coverage is partial. Run once; later edits go direct to the TOMLs.
"""

import re
from pathlib import Path

POP = {
    # ── Europe ── France (sums ~20.4M)
    "ile_de_france": 3400, "normandy": 1700, "brittany": 1900, "picardy": 1300,
    "champagne": 1200, "burgundy": 1300, "languedoc": 1600, "provence": 700,
    "guyenne": 1900, "dauphine": 600, "alsace": 300, "franche_comte": 400,
    "artois": 700, "french_flanders": 900, "roussillon": 150, "auvergne": 1000,
    "poitou": 1400,
    # Spain (~6.9M) & Portugal (~1.9M)
    "old_castile": 1300, "new_castile_la_mancha": 1200, "andalusia": 1300,
    "aragon": 350, "catalonia": 500, "valencia": 450, "galicia": 1000,
    "navarre": 300, "balearic_islands": 150, "murcia": 300,
    "portugal": 1800, "algarve": 100,
    # British Isles (E+W 5.4M, Scot 1.2M, Ire 2M)
    "southwest_england": 1200, "northern_england": 1300, "wales": 400,
    "lowland_scotland": 900, "highland_scotland": 300,
    "the_pale_leinster": 900, "western_ireland": 1100,
    # Low Countries
    "spanish_netherlands": 1600, "holland": 900, "united_provinces_east": 1000,
    # HRE (~10.3M) + Habsburg lands (~9.8M)
    "brandenburg": 700, "east_prussia": 400, "pomerania": 400, "saxony": 2000,
    "bavaria": 2000, "hanover": 700, "palatinate": 500, "wurttemberg": 500,
    "hesse": 500, "rhineland": 1500, "mecklenburg": 250, "franconia": 900,
    "austria": 1800, "bohemia": 2000, "moravia": 900, "silesia": 1400,
    "tyrol": 500, "styria": 600, "carniola": 300, "royal_hungary": 1800,
    "croatia": 500,
    # Italy & the Alps
    "duchy_of_milan": 1100, "kingdom_of_naples": 3000, "kingdom_of_sicily": 1100,
    "sardinia": 300, "republic_of_venice": 2200, "papal_states": 1800,
    "grand_duchy_of_tuscany": 900, "republic_of_genoa": 500,
    "duchy_of_savoy_piedmont": 1300, "corsica": 120, "emilia": 800,
    "swiss_confederation": 1200,
    # Ottoman Europe (~10.6M)
    "rumelia_thrace": 3800, "greece": 800, "serbia": 800, "bosnia": 700,
    "ottoman_hungary": 900, "wallachia": 800, "moldavia": 500,
    "transylvania": 800, "albania": 300, "macedonia": 700, "crete": 250,
    "morea_peloponnese": 300,
    # Poland-Lithuania (~10.1M)
    "greater_poland": 1500, "lesser_poland": 1800, "masovia": 1200,
    "royal_prussia": 600, "lithuania": 2300, "ruthenia": 2500, "courland": 200,
    # Russia (~8.9M European core)
    "muscovy": 6000, "novgorod": 1200, "smolensk": 900, "archangelsk": 300,
    "don_region": 300, "astrakhan": 200,
    # Scandinavia
    "denmark": 700, "norway": 450, "sweden": 1300, "scania": 400,
    "finland": 400, "swedish_baltic_provinces": 700,
    # Minors
    "ragusa": 35, "luxembourg": 130, "lorraine": 900, "liege": 400,
    "crimea": 500,
    # ── Asia ── Ottoman Anatolia/Levant/Arabia/Iraq
    "western_anatolia": 3000, "central_anatolia": 2500, "eastern_anatolia": 1500,
    "southern_anatolia_cilicia": 700, "syria": 1500, "aleppo": 1200,
    "palestine": 300, "lebanon": 350, "iraq_baghdad": 1200, "basra": 500,
    "hejaz": 400, "yemen": 2500, "oman": 300, "inner_arabia_najd": 200,
    # Persia (~6.8M)
    "azerbaijan_nw_persia": 1800, "isfahan_central_persia": 2200, "fars": 1000,
    "khorasan": 1200, "persian_gulf_coast": 200, "khuzestan": 400,
    # India (~108M modelled)
    "delhi_upper_doab": 12000, "bihar": 8000, "western_bengal": 12000,
    "eastern_bengal_dhaka": 10000, "awadh": 10000, "punjab": 8000,
    "rajputana": 5000, "gujarat": 6000, "sindh": 1500, "kashmir": 1500,
    "bijapur": 4000, "golconda_hyderabad": 5000, "maratha_homeland": 5000,
    "mysore": 3000, "malabar_coast": 2500, "coromandel_coast": 4000,
    "ceylon": 1200, "madurai_deep_south": 3000,
    # Central Asia & Afghanistan
    "bukhara": 1200, "samarkand": 800, "ferghana_valley": 800,
    "khiva_khorezm": 500, "kazakh_lesser_horde": 300, "kazakh_middle_horde": 300,
    "kazakh_great_horde": 300, "turkmen_lands": 250, "kabul": 1500,
    "kandahar": 500, "herat": 800, "baluchistan": 300,
    # Caucasus & steppe
    "kalmyk_steppe": 200, "georgia": 700, "armenia": 700,
    "dagestan_north_caucasus": 300, "circassia": 300,
    # China (~113M modelled; Sichuan low from the Ming-Qing devastation)
    "zhili_northern_china": 22000, "jiangnan_lower_yangtze": 32000,
    "fujian_south_coast": 9000, "guangdong_canton": 9000, "sichuan": 4000,
    "yunnan": 3000, "huguang_central_china": 18000, "shandong": 13000,
    "manchuria": 500, "taiwan": 250,
    # Japan (~25M) & Korea
    "eastern_japan_kanto": 9000, "western_japan_kansai": 11000, "kyushu": 5000,
    "korea": 11000,
    # Inner Asia
    "mongolia": 600, "dzungaria": 600, "tibet": 1000,
    # Southeast Asia
    "lan_na": 400, "lan_xang_laos": 500, "toungoo_burma": 2000,
    "ang_ngoai_tonkin": 4000, "ang_trong_cochinchina": 1000, "cambodia": 1200,
    "java_dutch_voc": 2000, "mataram_java_interior": 2500,
    "maluku_spice_islands": 150, "makassar_sulawesi": 500, "aceh": 500,
    "johor_malay_peninsula": 300, "banten": 600, "borneo": 700,
    "philippines": 600, "sulu_mindanao": 150,
    # ── Africa (~47M modelled) ──
    "morocco": 3000, "algiers": 1500, "tunis": 1000, "tripoli": 300,
    "senegambia": 800, "futa_jallon_upper_guinea": 800, "akan_coast": 1500,
    "aja_coast": 500, "benin": 1500, "niger_delta": 800, "oyo": 2000,
    "bornu": 1500, "middle_niger_bambara": 1500, "kongo": 1500,
    "ndongo_angola": 1000, "loango_coast": 500, "luba_lunda": 2000,
    "ethiopia": 4000, "horn_of_africa": 800, "swahili_coast": 500,
    "great_lakes": 3000, "kilwa_southern_swahili": 200, "mutapa_zimbabwe": 1500,
    "makua_coast": 500, "khoikhoi_lands_cape": 50, "madagascar": 1500,
    # ── Americas (post-collapse ~12M modelled) ──
    "haudenosaunee_confederacy": 25, "cherokee_s_appalachia": 30,
    "creek_confederacy": 30, "great_plains_nations": 200,
    "pacific_northwest_nations": 150, "comancheria": 40,
    "amazon_basin_peoples": 1000, "mapuche_araucania": 200,
    "louisiana_illinois_country": 30, "spanish_new_mexico": 15,
    "jamaica": 20, "santo_domingo": 70, "cuba": 200,
    "leeward_islands_english": 40, "martinique_guadeloupe": 40,
    "dutch_antilles": 20, "danish_west_indies": 5, "tortuga": 5,
    "guiana_coast": 60,
    "central_mexico": 3500, "northern_mexico_mining_frontier": 300,
    "central_america": 600, "panama": 100, "coastal_peru_lima": 800,
    "upper_peru_potosi": 1500, "rio_de_la_plata": 150, "chile": 500,
    "new_granada": 800, "quito": 500, "ne_brazil_bahia_pernambuco": 400,
    "se_brazil_rio_sao_paulo": 150, "grao_para_amazon": 100,
    # ── Oceania ──
    "aotearoa_new_zealand": 120, "eora_eastern_nations": 300,
    "yolngu_western_nations": 150,
}


def main() -> None:
    root = Path(__file__).resolve().parent.parent
    changed = 0
    applied = set()
    for path in sorted((root / "data" / "provinces").glob("*.toml")):
        text = path.read_text(encoding="utf-8")
        blocks = text.split("[[provinces]]")
        out = [blocks[0]]
        for b in blocks[1:]:
            pid = re.search(r'^id = "([^"]+)"', b, re.M).group(1)
            if pid in POP:
                new = POP[pid]
                old = int(re.search(r"^population = (\d+)", b, re.M).group(1))
                if old != new:
                    b = re.sub(r"^population = \d+$", f"population = {new}", b, count=1, flags=re.M)
                    changed += 1
                applied.add(pid)
            out.append(b)
        path.write_text("[[provinces]]".join(out), encoding="utf-8")
    unknown = set(POP) - applied
    assert not unknown, f"unknown province ids: {unknown}"
    print(f"Updated {changed} provinces ({len(POP)} audited).")


if __name__ == "__main__":
    main()
