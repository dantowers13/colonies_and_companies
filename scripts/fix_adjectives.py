#!/usr/bin/env python3
"""Replace auto-generated faction adjectives ("Francean") with real demonyms."""

import re
from pathlib import Path

DEMONYMS = {
    "aboriginal_eastern": "Aboriginal",
    "aboriginal_western": "Aboriginal",
    "aceh": "Acehnese",
    "algiers": "Algerine",
    "allada": "Allada",
    "andorra": "Andorran",
    "ayutthaya": "Siamese",
    "banten": "Bantenese",
    "bavaria": "Bavarian",
    "benin": "Benin",
    "bonny": "Bonny",
    "bornu": "Bornu",
    "bukhara": "Bukharan",
    "bunyoro": "Bunyoro",
    "calicut": "Calicut",
    "cambodia": "Cambodian",
    "cayor": "Cayor",
    "cherokee": "Cherokee",
    "cochinchina": "Cochinchinese",
    "cologne": "Cologne",
    "comanche": "Comanche",
    "courland": "Courland",
    "creek": "Creek",
    "crimean_khanate": "Crimean",
    "denkyira": "Denkyira",
    "denmark": "Danish",
    "dzungar": "Dzungar",
    "england": "English",
    "ethiopia": "Ethiopian",
    "fiji": "Fijian",
    "france": "French",
    "genoa": "Genoese",
    "golconda": "Golconda",
    "gowa": "Gowa",
    "habsburg": "Habsburg",
    "hanover": "Hanoverian",
    "harar": "Harari",
    "haudenosaunee": "Haudenosaunee",
    "hawaii": "Hawaiian",
    "hesse_kassel": "Hessian",
    "hudsons_bay_company": "Hudson's Bay",
    "johor": "Johor",
    "joseon": "Korean",
    "kalmyk": "Kalmyk",
    "kandy": "Kandyan",
    "kano": "Kano",
    "kartli": "Georgian",
    "kazakh_great": "Kazakh",
    "kazakh_lesser": "Kazakh",
    "kazakh_middle": "Kazakh",
    "khiva": "Khivan",
    "kilwa": "Kilwa",
    "knights_of_st_john": "Maltese",
    "kongo": "Kongolese",
    "lan_na": "Lan Na",
    "lan_xang": "Lao",
    "liege": "Liège",
    "loango": "Loango",
    "lorraine": "Lorraine",
    "lunda": "Lunda",
    "madurai": "Madurai",
    "maori": "Māori",
    "mapuche": "Mapuche",
    "maratha": "Maratha",
    "mataram": "Javanese",
    "mecklenburg": "Mecklenburg",
    "micronesia": "Micronesian",
    "modena_parma": "Modenese",
    "moldavia": "Moldavian",
    "monaco": "Monégasque",
    "mongolia": "Mongol",
    "morocco": "Moroccan",
    "mount_lebanon": "Lebanese",
    "mughal": "Mughal",
    "mysore": "Mysorean",
    "netherlands": "Dutch",
    "oman": "Omani",
    "ottoman": "Ottoman",
    "oyo": "Oyo",
    "palatinate": "Palatine",
    "papal_states": "Papal",
    "pawnee": "Pawnee",
    "pirate_republic": "Pirate",
    "poland": "Polish",
    "portugal": "Portuguese",
    "prussia": "Prussian",
    "pueblo": "Pueblo",
    "qing": "Qing",
    "ragusa": "Ragusan",
    "rajputs": "Rajput",
    "rozvi": "Rozvi",
    "russia": "Russian",
    "safavid": "Persian",
    "sakalava": "Sakalava",
    "samoa": "Samoan",
    "san_marino": "Sammarinese",
    "savoy": "Savoyard",
    "saxony": "Saxon",
    "scotland": "Scottish",
    "segou": "Bambara",
    "spain": "Spanish",
    "sulu": "Sulu",
    "susu": "Susu",
    "sweden": "Swedish",
    "switzerland": "Swiss",
    "tibet": "Tibetan",
    "tlingit": "Tlingit",
    "tokugawa": "Japanese",
    "tonga": "Tongan",
    "tonkin": "Tonkinese",
    "toungoo": "Burmese",
    "transylvania": "Transylvanian",
    "tripoli": "Tripolitan",
    "tunis": "Tunisian",
    "tupi": "Tupi",
    "tuscany": "Tuscan",
    "venice": "Venetian",
    "voc": "VOC",
    "wallachia": "Wallachian",
    "wic": "WIC",
    "wurttemberg": "Württemberg",
    "wurzburg": "Würzburg",
    "zaidi_imamate": "Zaidi",
}


def main() -> None:
    path = Path(__file__).resolve().parent.parent / "data" / "factions.toml"
    lines = path.read_text(encoding="utf-8").splitlines(keepends=True)

    current_id = None
    missing = []
    out = []
    for line in lines:
        m = re.match(r'^id = "([^"]+)"', line)
        if m:
            current_id = m.group(1)
        if line.startswith("adjective = "):
            demonym = DEMONYMS.get(current_id)
            if demonym is None:
                missing.append(current_id)
            else:
                line = f'adjective = "{demonym}"\n'
        out.append(line)

    path.write_text("".join(out), encoding="utf-8")
    if missing:
        print("No demonym for:", ", ".join(missing))
    else:
        print(f"Rewrote adjectives for {len(DEMONYMS)} factions.")


if __name__ == "__main__":
    main()
