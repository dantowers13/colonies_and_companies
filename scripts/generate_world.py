"""
Generate data/provinces/*.toml, data/factions.toml, and data/adjacency.toml
from master_provinces_extracted.tsv.

Run from the project root:
    python3 scripts/generate_world.py
"""

import re, os, unicodedata
from collections import defaultdict

# ── Helpers ───────────────────────────────────────────────────────────────────

def slug(s):
    s = unicodedata.normalize('NFD', s)
    s = s.encode('ascii', 'ignore').decode('ascii')
    s = s.lower()
    s = re.sub(r'[^\w]+', '_', s)
    return s.strip('_')

def toml_str(s):
    return '"' + s.replace('\\', '\\\\').replace('"', '\\"') + '"'

def toml_bool(s):
    return 'true' if s.strip().lower() == 'yes' else 'false'

# ── Field mappings ─────────────────────────────────────────────────────────────

def map_terrain(t):
    t = t.lower()
    if 'mountain' in t: return 'mountains'
    if 'jungle' in t or ('forest' in t and 'tropical' in t): return 'jungle'
    if 'tundra' in t: return 'tundra'
    if 'desert' in t: return 'desert'
    if 'steppe' in t or 'grassland' in t or 'savanna' in t: return 'steppe'
    if 'swamp' in t or 'marsh' in t or 'mangrove' in t or 'wetland' in t: return 'swamp'
    if 'hill' in t: return 'hills'
    if 'plateau' in t: return 'hills'
    if 'forest' in t: return 'forest'
    if 'plain' in t or 'basin' in t or 'valley' in t or 'delta' in t: return 'plains'
    if 'coast' in t or 'island' in t or 'lagoon' in t or 'rocky' in t: return 'coast'
    return 'plains'

def map_climate(c):
    c = c.lower()
    if 'arctic' in c and 'sub' not in c: return 'arctic'
    if 'sub-arctic' in c or 'subarctic' in c or 'sub_arctic' in c: return 'subarctic'
    if 'tropical' in c and 'sub' not in c: return 'tropical'
    if 'subtropical' in c: return 'tropical'
    if 'monsoon' in c: return 'monsoon'
    if 'arid' in c: return 'arid'
    if 'mediterranean' in c: return 'mediterranean'
    if 'continental' in c: return 'continental'
    if 'temperate' in c: return 'temperate'
    return 'temperate'

def map_governance(g):
    g = g.lower().strip()
    if 'core' in g: return 'core_territory'
    if 'crown' in g: return 'crown_colony'
    if 'charter' in g: return 'charter_colony'
    if 'trading' in g or 'trade' in g or 'post' in g: return 'trading_post'
    if 'company' in g: return 'company_territory'
    if 'vassal' in g or 'tributary' in g: return 'vassal_tributary'
    if 'mixed' in g: return 'vassal_tributary'
    return 'core_territory'

def map_faith(r):
    r = r.lower()
    if 'catholic' in r and 'protestant' not in r and 'orthodox' not in r: return 'catholic'
    if 'protestant (anglican)' in r or r.strip() == 'protestant (anglican)': return 'anglican'
    if 'protestant (calvinist)' in r or 'dutch reformed' in r or 'calvinist' in r: return 'calvinist'
    if 'protestant' in r: return 'protestant'
    if 'orthodox' in r or 'georgian orthodox' in r or 'armenian' in r or 'ethiopian' in r: return 'orthodox'
    if 'sunni' in r or 'ibadi' in r: return 'sunni'
    if 'shia' in r or 'zaidi' in r: return 'shia'
    if 'hindu' in r: return 'hindu'
    if 'theravada' in r or 'tibetan buddhist' in r or 'buddhist' in r: return 'buddhist'
    if 'confucian' in r or 'shinto' in r or 'daoist' in r or 'manchu' in r: return 'confucian'
    if 'sikh' in r: return 'sikh'
    if 'jewish' in r: return 'jewish'
    if 'mixed' in r or 'syncretic' in r: return 'syncretic'
    if ('indigenous' in r or 'animis' in r or 'aboriginal' in r or 'polynesian' in r
            or 'micronesian' in r or 'longhouse' in r or 'shamanism' in r
            or 'vodun' in r or 'pueblo' in r or 'dreaming' in r): return 'animist'
    return 'syncretic'

RESOURCE_MAP = {
    'grain': 'grain', 'wheat': 'grain', 'rice': 'grain', 'maize': 'grain',
    'rye': 'grain', 'barley': 'grain', 'oat': 'grain', 'fish': 'grain',
    'salt': 'grain', 'cattle': 'grain', 'dairy': 'grain', 'wool': 'grain',
    'livestock': 'grain', 'horse': 'grain', 'food': 'grain', 'herd': 'grain',
    'silk': 'silk',
    'spice': 'spices', 'pepper': 'spices', 'nutmeg': 'spices',
    'clove': 'spices', 'cinnamon': 'spices', 'carda': 'spices', 'vanilla': 'spices',
    'sugar': 'sugar',
    'tobacco': 'tobacco',
    'cotton': 'cotton',
    'tea': 'tea_and_coffee', 'coffee': 'tea_and_coffee',
    'gold': 'precious_metals', 'silver': 'precious_metals',
    'precious metal': 'precious_metals', 'emerald': 'precious_metals',
    'gem': 'precious_metals', 'diamond': 'precious_metals', 'jewel': 'precious_metals',
    'textil': 'textiles', 'cloth': 'textiles', 'fabric': 'textiles',
    'manufactur': 'textiles', 'linen': 'textiles', 'dye': 'textiles',
    'indigo': 'textiles', 'woad': 'textiles', 'batik': 'textiles',
    'timber': 'timber_and_naval_stores', 'wood': 'timber_and_naval_stores',
    'naval store': 'timber_and_naval_stores', 'tar': 'timber_and_naval_stores',
    'hemp': 'timber_and_naval_stores', 'pitch': 'timber_and_naval_stores',
    'resin': 'timber_and_naval_stores', 'mast': 'timber_and_naval_stores',
    'fur': 'furs', 'pelt': 'furs', 'beaver': 'furs', 'hide': 'furs',
    'slave': 'enslaved_people', 'enslaved': 'enslaved_people',
    'iron': 'iron_and_armaments', 'copper': 'iron_and_armaments',
    'tin': 'iron_and_armaments', 'bronze': 'iron_and_armaments',
    'weapon': 'iron_and_armaments', 'armament': 'iron_and_armaments',
    'cannon': 'iron_and_armaments', 'steel': 'iron_and_armaments',
    'lead': 'iron_and_armaments', 'coal': 'iron_and_armaments',
    'metal': 'iron_and_armaments', 'zinc': 'iron_and_armaments',
    'porcelain': 'porcelain_and_luxury_goods', 'luxury': 'porcelain_and_luxury_goods',
    'ceramic': 'porcelain_and_luxury_goods', 'lacquer': 'porcelain_and_luxury_goods',
    'ivory': 'porcelain_and_luxury_goods', 'amber': 'porcelain_and_luxury_goods',
    'wine': 'porcelain_and_luxury_goods', 'olive': 'porcelain_and_luxury_goods',
    'brandy': 'porcelain_and_luxury_goods', 'opium': 'porcelain_and_luxury_goods',
    'incense': 'porcelain_and_luxury_goods', 'art': 'porcelain_and_luxury_goods',
    'craft': 'porcelain_and_luxury_goods', 'jewellery': 'porcelain_and_luxury_goods',
    'orange': 'porcelain_and_luxury_goods', 'fruit': 'porcelain_and_luxury_goods',
    'saffron': 'porcelain_and_luxury_goods', 'tapestry': 'porcelain_and_luxury_goods',
    'lapis': 'porcelain_and_luxury_goods', 'carpet': 'porcelain_and_luxury_goods',
    'date': 'porcelain_and_luxury_goods', 'coffee bean': 'tea_and_coffee',
}

def map_resources(resources_str):
    res_str = resources_str.lower()
    found = {}
    for keyword, good in RESOURCE_MAP.items():
        if keyword in res_str:
            found[good] = found.get(good, 0) + 1
    # Return top 3 unique goods by frequency, as output tier 2 or 3
    if not found:
        return []
    goods = sorted(found.keys(), key=lambda g: -found[g])
    result = []
    for g in goods[:3]:
        tier = 3 if found[g] >= 2 else 2
        result.append((g, tier))
    return result

def map_transformation(t):
    t = t.lower()
    if 'colonial independence' in t or 'colonial' in t: return 'colonial_independence'
    if 'national liberation' in t or 'national lib' in t: return 'national_liberation'
    if 'republican' in t or 'republic' in t: return 'republican_revolution'
    if 'frontier' in t: return 'frontier_consolidation'
    if 'separatist' in t or 'separatism' in t: return 'separatist_fragmentation'
    if 'company breakaway' in t or 'company' in t: return 'company_breakaway'
    if 'conquest' in t: return 'conquest'
    if 'succession' in t: return 'succession_crisis'
    if 'tribal' in t or 'consolidation' in t: return 'frontier_consolidation'
    return 'national_liberation'

# ── Sea zone assignment by subregion ──────────────────────────────────────────

SUBREGION_SEA_ZONES = {
    'British Isles':           ['north_sea', 'english_channel', 'irish_sea', 'north_atlantic'],
    'France':                  ['english_channel', 'bay_of_biscay', 'western_mediterranean'],
    'Low Countries':           ['north_sea', 'english_channel'],
    'Iberia':                  ['bay_of_biscay', 'western_mediterranean', 'north_atlantic'],
    'Italy':                   ['western_mediterranean', 'adriatic_sea'],
    'Small States':            ['western_mediterranean', 'adriatic_sea'],
    'Switzerland':             [],
    'HRE / Germany':           ['north_sea', 'baltic_sea'],
    'Habsburg Lands':          ['adriatic_sea'],
    'Scandinavia':             ['north_sea', 'baltic_sea', 'arctic_ocean'],
    'Poland-Lithuania':        ['baltic_sea'],
    'Russia':                  ['black_sea', 'arctic_ocean', 'baltic_sea'],
    'Eastern Europe':          ['black_sea'],
    'Ottoman Europe':          ['adriatic_sea', 'eastern_mediterranean', 'black_sea'],
    'Anatolia':                ['eastern_mediterranean', 'black_sea'],
    'Levant':                  ['eastern_mediterranean'],
    'North Africa':            ['western_mediterranean', 'eastern_mediterranean', 'west_africa_coast'],
    'Arabia':                  ['red_sea', 'arabian_sea', 'persian_gulf'],
    'Persia':                  ['arabian_sea', 'persian_gulf'],
    'Mesopotamia':             ['persian_gulf', 'arabian_sea'],
    'Caucasus':                ['black_sea'],
    'Afghanistan':             [],
    'Afghanistan borderlands': [],
    'Central Asia':            [],
    'Central Asia \u2013 Steppe': [],
    'Central Asia - Steppe':   [],
    'Inner Asia':              [],
    'Steppe':                  [],
    'Siberia':                 ['arctic_ocean', 'north_pacific'],
    'India \u2013 Mughal Core': ['arabian_sea', 'bay_of_bengal'],
    'India - Mughal Core':     ['arabian_sea', 'bay_of_bengal'],
    'India \u2013 Deccan':     ['arabian_sea', 'bay_of_bengal'],
    'India - Deccan':          ['arabian_sea', 'bay_of_bengal'],
    'India \u2013 South':      ['arabian_sea', 'bay_of_bengal'],
    'India - South':           ['arabian_sea', 'bay_of_bengal'],
    'China':                   ['south_china_sea', 'east_china_sea'],
    'East Asia':               ['east_china_sea', 'philippine_sea'],
    'SE Asia \u2013 Mainland': ['bay_of_bengal', 'south_china_sea'],
    'SE Asia - Mainland':      ['bay_of_bengal', 'south_china_sea'],
    'SE Asia \u2013 Maritime': ['south_china_sea', 'indian_ocean_east', 'philippine_sea'],
    'SE Asia - Maritime':      ['south_china_sea', 'indian_ocean_east', 'philippine_sea'],
    'Sahel':                   ['west_africa_coast'],
    'West Africa':             ['west_africa_coast', 'gulf_of_guinea'],
    'Central Africa':          ['south_atlantic', 'gulf_of_guinea'],
    'Southern Africa':         ['south_africa_cape', 'indian_ocean_west', 'south_atlantic'],
    'East Africa':             ['east_africa_coast', 'indian_ocean_west', 'red_sea'],
    'Caribbean':               ['caribbean_sea', 'north_atlantic'],
    'Central America':         ['caribbean_sea', 'gulf_of_mexico', 'north_pacific'],
    'North America \u2013 English': ['north_atlantic', 'hudson_bay', 'caribbean_sea'],
    'North America - English': ['north_atlantic', 'hudson_bay', 'caribbean_sea'],
    'North America \u2013 French':  ['north_atlantic', 'hudson_bay', 'gulf_of_mexico'],
    'North America - French':  ['north_atlantic', 'hudson_bay', 'gulf_of_mexico'],
    'North America \u2013 Spanish': ['gulf_of_mexico', 'north_pacific', 'caribbean_sea'],
    'North America - Spanish': ['gulf_of_mexico', 'north_pacific', 'caribbean_sea'],
    'North America \u2013 Indigenous': ['north_atlantic', 'hudson_bay', 'gulf_of_mexico'],
    'North America - Indigenous': ['north_atlantic', 'hudson_bay', 'gulf_of_mexico'],
    'South America \u2013 Portuguese': ['south_atlantic'],
    'South America - Portuguese': ['south_atlantic'],
    'South America \u2013 Spanish': ['south_atlantic', 'south_pacific', 'caribbean_sea'],
    'South America - Spanish': ['south_atlantic', 'south_pacific', 'caribbean_sea'],
    'South America \u2013 European': ['south_atlantic', 'caribbean_sea'],
    'South America - European': ['south_atlantic', 'caribbean_sea'],
    'South America \u2013 Indigenous': [],
    'South America - Indigenous': [],
    'Atlantic Islands':        ['north_atlantic', 'south_atlantic'],
    'Polynesia':               ['south_pacific'],
    'Polynesia / Melanesia':   ['south_pacific'],
    'Micronesia':              ['north_pacific', 'philippine_sea'],
    'Australasia':             ['south_pacific', 'indian_ocean_east'],
}

def get_sea_zones(subregion, has_coastline):
    if not has_coastline:
        return []
    zones = SUBREGION_SEA_ZONES.get(subregion, [])
    if not zones and has_coastline:
        # fallback by keyword
        sr = subregion.lower()
        if 'europe' in sr or 'hre' in sr or 'german' in sr: zones = ['north_sea']
        elif 'india' in sr: zones = ['arabian_sea', 'bay_of_bengal']
        elif 'africa' in sr: zones = ['west_africa_coast']
        elif 'america' in sr: zones = ['north_atlantic']
        elif 'asia' in sr: zones = ['south_china_sea']
    return zones

# ── Owner → faction ID mapping ────────────────────────────────────────────────

OWNER_TO_ID = {
    'Kingdom of France': 'france',
    'Kingdom of England': 'england',
    'Kingdom of Spain': 'spain',
    'Ottoman Empire': 'ottoman',
    'Tsardom of Russia': 'russia',
    'Tsardom of Russia (barely)': 'russia',
    'Mughal Empire': 'mughal',
    'Mughal Empire (just conquered)': 'mughal',
    'Habsburg Monarchy': 'habsburg',
    'Qing Empire': 'qing',
    'Qing Empire (just conquered)': 'qing',
    'Safavid Empire': 'safavid',
    'Kingdom of Portugal': 'portugal',
    'Kingdom of Portugal (colony)': 'portugal',
    'Kingdom of Portugal (trading posts)': 'portugal',
    'Polish-Lithuanian Commonwealth': 'poland',
    'Kingdom of Sweden': 'sweden',
    'Kingdom of Denmark-Norway': 'denmark',
    'Dutch Republic (VOC)': 'voc',
    'Dutch Republic (WIC)': 'wic',
    'Tokugawa Shogunate': 'tokugawa',
    'Kingdom of Scotland': 'scotland',
    'Dutch Republic': 'netherlands',
    'Brandenburg-Prussia': 'prussia',
    'Republic of Genoa': 'genoa',
    'Imamate of Oman': 'oman',
    'Khanate of Bukhara': 'bukhara',
    'Khanate of Bukhara (contested)': 'bukhara',
    'Electorate of Saxony': 'saxony',
    'Electorate of Bavaria': 'bavaria',
    'Electorate of Hanover': 'hanover',
    'Electorate of the Palatinate': 'palatinate',
    'Duchy of W\u00fcrttemberg': 'wurttemberg',
    'Duchy of W?rttemberg': 'wurttemberg',
    'Landgraviate of Hesse-Kassel': 'hesse_kassel',
    'Archbishopric of Cologne': 'cologne',
    'Duchy of Mecklenburg': 'mecklenburg',
    'Bishopric of W\u00fcrzburg': 'wurzburg',
    'Bishopric of W?rzburg': 'wurzburg',
    'Wallachia (Ottoman vassal)': 'wallachia',
    'Moldavia (Ottoman vassal)': 'moldavia',
    'Transylvania (Ottoman vassal)': 'transylvania',
    'Duchy of Courland (Polish vassal)': 'courland',
    'Republic of Venice': 'venice',
    'Papal States': 'papal_states',
    'Grand Duchy of Tuscany': 'tuscany',
    'Duchy of Savoy': 'savoy',
    'Duchies of Modena & Parma': 'modena_parma',
    'Swiss Confederation': 'switzerland',
    'Co-Principality of Andorra': 'andorra',
    'Principality of Monaco': 'monaco',
    'Republic of San Marino': 'san_marino',
    'Knights of St John': 'knights_of_st_john',
    'Republic of Ragusa': 'ragusa',
    'Duchy of Lorraine': 'lorraine',
    'Prince-Bishopric of Li\u00e8ge': 'liege',
    'Prince-Bishopric of Li?ge': 'liege',
    'Crimean Khanate (Ottoman vassal)': 'crimean_khanate',
    'Sultanate of Morocco': 'morocco',
    'Regency of Algiers (Ottoman vassal)': 'algiers',
    'Regency of Tunis (Ottoman vassal)': 'tunis',
    'Regency of Tripoli (Ottoman vassal)': 'tripoli',
    'Kingdom of Cayor': 'cayor',
    'Susu Kingdom': 'susu',
    'Kingdom of Denkyira': 'denkyira',
    'Kingdom of Allada': 'allada',
    'Kingdom of Benin': 'benin',
    'Kingdom of Bonny': 'bonny',
    'Oyo Empire': 'oyo',
    'Bornu Empire': 'bornu',
    'Emirate of Kano': 'kano',
    'Kingdom of S\u00e9gou (emerging)': 'segou',
    'Kingdom of S?gou (emerging)': 'segou',
    'Kingdom of Kongo': 'kongo',
    'Kingdom of Loango': 'loango',
    'Lunda Empire': 'lunda',
    'Ethiopian Empire': 'ethiopia',
    'Emirate of Harar': 'harar',
    'Kingdom of Bunyoro': 'bunyoro',
    'Sultanate of Kilwa (Omani influence)': 'kilwa',
    'Rozvi Empire': 'rozvi',
    'Sakalava Kingdom': 'sakalava',
    'Emirate of Mount Lebanon (Ottoman vassal)': 'mount_lebanon',
    'Zaidi Imamate (Ottoman nominal)': 'zaidi_imamate',
    'Rajput kingdoms (Mughal vassals)': 'rajputs',
    'Kingdom of Golconda': 'golconda',
    'Maratha Empire': 'maratha',
    'Kingdom of Mysore': 'mysore',
    'Zamorin of Calicut': 'calicut',
    'Kingdom of Kandy / Dutch VOC (coast)': 'kandy',
    'Madurai Nayak Kingdom': 'madurai',
    'Khanate of Khiva': 'khiva',
    'Kazakh Khanate \u2014 Lesser Zh\u00fcz': 'kazakh_lesser',
    'Kazakh Khanate ? Lesser Zh?z': 'kazakh_lesser',
    'Kazakh Khanate \u2014 Middle Zh\u00fcz': 'kazakh_middle',
    'Kazakh Khanate ? Middle Zh?z': 'kazakh_middle',
    'Kazakh Khanate \u2014 Great Zh\u00fcz': 'kazakh_great',
    'Kazakh Khanate ? Great Zh?z': 'kazakh_great',
    'Kalmyk Khanate (Russian vassal)': 'kalmyk',
    'Kingdom of Kartli': 'kartli',
    'Joseon Dynasty': 'joseon',
    'Khalkha Mongols': 'mongolia',
    'Dzungar Khanate': 'dzungar',
    'Tibet (Dalai Lama)': 'tibet',
    'Kingdom of Ayutthaya': 'ayutthaya',
    'Kingdom of Lan Na (Burmese vassal)': 'lan_na',
    'Kingdom of Lan Xang': 'lan_xang',
    'Toungoo Dynasty': 'toungoo',
    'L\u00ea Dynasty / Tr\u1ecbnh Lords': 'tonkin',
    'L? Dynasty / Tr?nh Lords': 'tonkin',
    'Nguy\u1ec5n Lords': 'cochinchina',
    'Nguy?n Lords': 'cochinchina',
    'Kingdom of Cambodia': 'cambodia',
    'Sultanate of Mataram': 'mataram',
    'Sultanate of Gowa (VOC vassal)': 'gowa',
    'Sultanate of Aceh': 'aceh',
    'Sultanate of Johor': 'johor',
    'Sultanate of Banten': 'banten',
    'Sultanate of Sulu': 'sulu',
    "Hudson's Bay Company": 'hudsons_bay_company',
    'Haudenosaunee Confederacy': 'haudenosaunee',
    'Cherokee Nation': 'cherokee',
    'Creek Confederacy': 'creek',
    'Pawnee Confederacy': 'pawnee',
    'Tlingit Nation': 'tlingit',
    'Mapuche Nation': 'mapuche',
    'Comanche Nation (emerging)': 'comanche',
    'Tup\u00ed Confederations': 'tupi',
    'Tup? Confederations': 'tupi',
    'Pueblo Nations (in revolt)': 'pueblo',
    'Brethren of the Coast': 'pirate_republic',
    "Tu'i Kanokupolu (Tongan Kingdom)": 'tonga',
    'Samoan paramount chiefs (Tama-a-\u0100iga)': 'samoa',
    'Samoan paramount chiefs (Tama-a-?iga)': 'samoa',
    'Various Fijian chiefdoms': 'fiji',
    'Hawaiian Ali\u02bbi (multiple chiefdoms)': 'hawaii',
    'Hawaiian Ali?i (multiple chiefdoms)': 'hawaii',
    'M\u0101ori iwi (tribal nations)': 'maori',
    'M?ori iwi (tribal nations)': 'maori',
    'Aboriginal nations (Eastern)': 'aboriginal_eastern',
    'Aboriginal nations (Western/Northern)': 'aboriginal_western',
    'Kingdom of Spain (+ Chamorro resistance)': 'spain',
    'Various Micronesian chiefdoms': 'micronesia',
    'Frontier': None,
}

# ── Faction metadata (government type, faith, aggression, rivals) ──────────────

# Keep existing well-researched data, fill defaults for the rest
EXISTING_FACTION_DATA = {
    'england':     ('absolute_monarchy', 'anglican', 0.70, ['france', 'netherlands', 'spain']),
    'france':      ('absolute_monarchy', 'catholic', 0.75, ['england', 'habsburg', 'netherlands']),
    'spain':       ('absolute_monarchy', 'catholic', 0.60, ['england', 'france', 'netherlands', 'portugal']),
    'netherlands': ('merchant_republic', 'calvinist', 0.55, ['england', 'spain', 'france']),
    'portugal':    ('absolute_monarchy', 'catholic', 0.55, ['spain']),
    'sweden':      ('absolute_monarchy', 'protestant', 0.75, ['russia', 'denmark', 'poland']),
    'denmark':     ('absolute_monarchy', 'protestant', 0.55, ['sweden']),
    'prussia':     ('absolute_monarchy', 'calvinist', 0.75, ['habsburg', 'france', 'sweden']),
    'habsburg':    ('absolute_monarchy', 'catholic', 0.60, ['france', 'ottoman', 'prussia']),
    'russia':      ('absolute_monarchy', 'orthodox', 0.80, ['ottoman', 'sweden', 'poland']),
    'ottoman':     ('theocratic_state', 'sunni', 0.80, ['habsburg', 'safavid', 'russia']),
    'mughal':      ('absolute_monarchy', 'sunni', 0.65, ['maratha', 'safavid']),
    'qing':        ('absolute_monarchy', 'confucian', 0.55, []),
    'safavid':     ('theocratic_state', 'shia', 0.60, ['ottoman', 'mughal']),
    'tokugawa':    ('military_junta', 'buddhist', 0.30, []),
    'voc':         ('charter_company', 'calvinist', 0.65, ['england', 'portugal']),
    'scotland':    ('absolute_monarchy', 'calvinist', 0.45, ['england']),
    'andorra':     ('absolute_monarchy', 'catholic', 0.10, []),
    'malta':       ('theocratic_state', 'catholic', 0.50, ['ottoman']),
    'ragusa':      ('merchant_republic', 'catholic', 0.30, []),
    'venice':      ('merchant_republic', 'catholic', 0.45, ['ottoman', 'genoa']),
    'genoa':       ('merchant_republic', 'catholic', 0.40, ['venice']),
    'papal_states':('theocratic_state', 'catholic', 0.30, []),
    'savoy':       ('absolute_monarchy', 'catholic', 0.50, ['france']),
    'monaco':      ('absolute_monarchy', 'catholic', 0.15, []),
    'san_marino':  ('merchant_republic', 'catholic', 0.10, []),
    'courland':    ('absolute_monarchy', 'protestant', 0.40, ['poland', 'russia']),
    'poland':      ('absolute_monarchy', 'catholic', 0.55, ['russia', 'sweden', 'ottoman']),
    'crimean_khanate': ('absolute_monarchy', 'sunni', 0.75, ['russia']),
    'morocco':     ('absolute_monarchy', 'sunni', 0.60, ['spain', 'portugal']),
    'kongo':       ('absolute_monarchy', 'catholic', 0.50, []),
    'ethiopia':    ('theocratic_state', 'orthodox', 0.60, []),
    'oman':        ('absolute_monarchy', 'sunni', 0.65, ['portugal', 'mughal']),
    'maratha':     ('absolute_monarchy', 'hindu', 0.70, ['mughal']),
    'mapuche':     ('tribal_confederacy', 'animist', 0.75, ['spain']),
    'pirate_republic': ('pirate_haven', 'syncretic', 0.90, ['spain', 'england']),
    'cherokee':    ('indigenous_chiefdom', 'animist', 0.55, []),
    'creek':       ('tribal_confederacy', 'animist', 0.55, ['cherokee']),
    'haudenosaunee': ('tribal_confederacy', 'animist', 0.60, []),
}

def gov_type_for_faction(name, fid):
    n = name.lower()
    if fid in EXISTING_FACTION_DATA: return EXISTING_FACTION_DATA[fid][0]
    if 'pirate' in n or 'brethren' in n: return 'pirate_haven'
    if 'company' in n or 'voc' in n or 'wic' in n or 'hbc' in n or "hudson" in n: return 'charter_company'
    if ('confederacy' in n or 'confederation' in n or 'horde' in n
            or 'kazakh' in n or 'mongol' in n or 'dzungar' in n): return 'tribal_confederacy'
    if ('nation' in n and 'united' not in n) or 'peoples' in n or 'chiefdom' in n \
            or 'aboriginal' in n or 'iwi' in n or 'ali' in n or 'tama' in n \
            or 'fijian' in n or 'micronesian' in n or 'polynesian' in n: return 'indigenous_chiefdom'
    if ('republic' in n and 'pirate' not in n) or 'swiss' in n: return 'merchant_republic'
    if ('imamate' in n or 'theocratic' in n or 'caliphate' in n
            or 'bishop' in n or 'archbishop' in n or 'papal' in n
            or 'knights' in n or 'dalai' in n): return 'theocratic_state'
    if 'junta' in n or 'shogunate' in n: return 'military_junta'
    return 'absolute_monarchy'

def faith_for_faction(fid, province_faiths):
    if fid in EXISTING_FACTION_DATA: return EXISTING_FACTION_DATA[fid][1]
    if not province_faiths: return 'animist'
    # Most common faith
    counts = defaultdict(int)
    for f in province_faiths: counts[f] += 1
    return max(counts, key=counts.__getitem__)

# ── Province loyalty/grievance defaults ───────────────────────────────────────

def default_loyalty(governance):
    return {
        'core_territory': 0.78, 'vassal_tributary': 0.60,
        'crown_colony': 0.62,   'charter_colony': 0.58,
        'trading_post': 0.72,   'company_territory': 0.62,
        'frontier': 0.50,
    }.get(governance, 0.65)

def default_grievance(governance, dev_tier):
    base = {
        'core_territory': 0.08, 'vassal_tributary': 0.20,
        'crown_colony': 0.22,   'charter_colony': 0.28,
        'trading_post': 0.12,   'company_territory': 0.22,
        'frontier': 0.10,
    }.get(governance, 0.15)
    # lower dev = slightly more grievance
    return round(base + max(0, (3 - dev_tier) * 0.03), 2)

# Starting Enlightenment by subregion — 1680 reflects early Scientific Revolution,
# concentrated in NW Europe and spreading outward.
ENLIGHTENMENT_BY_SUBREGION = {
    # Vanguard of the Scientific Revolution
    'Low Countries':         0.18,
    'British Isles':         0.16,
    'France':                0.15,
    'Italy':                 0.14,
    'HRE / Germany':         0.13,
    'Iberia':                0.10,
    'Scandinavia':           0.10,
    # Eastern and Southern Europe — lagging
    'Poland-Lithuania':      0.07,
    'Eastern Europe':        0.06,
    'Ottoman Europe':        0.05,
    'Russia':                0.04,
    # Middle East — some intellectual tradition but not yet Enlightenment
    'Anatolia':              0.03,
    'Levant':                0.03,
    'Arabia':                0.02,
    'Persia':                0.03,
    # Asia — own intellectual traditions, low European-Enlightenment penetration
    'India - Mughal Core':   0.02,
    'India - Deccan':        0.02,
    'India - South':         0.02,
    'India - Bengal':        0.02,
    'India - Rajputana':     0.01,
    'India - Maratha':       0.02,
    'China':                 0.01,
    'Japan':                 0.02,
    'SE Asia - Mainland':    0.01,
    'SE Asia - Maritime':    0.01,
    # Americas — minimal before colonial contact deepens
    'Caribbean':             0.04,
    'North America - East Coast': 0.05,
    'North America - New France': 0.04,
    # Africa, Oceania — negligible
}

def default_enlightenment(subregion, dev_tier):
    base = ENLIGHTENMENT_BY_SUBREGION.get(subregion, 0.0)
    # Higher development amplifies slightly — literate merchant classes
    bonus = max(0, dev_tier - 2) * 0.01
    return round(min(base + bonus, 0.30), 3)

# ── Parse TSV ─────────────────────────────────────────────────────────────────

def parse_tsv(path):
    with open(path, encoding='utf-8') as f:
        lines = f.readlines()
    provinces = []
    for line in lines:
        parts = line.strip().split('\t')
        if len(parts) >= 13 and len(parts[0]) >= 4 and parts[0][2:3].isdigit():
            provinces.append(parts)
    return provinces

# ── Province ID generation ────────────────────────────────────────────────────

def make_province_id(name, used_ids):
    base = slug(name)
    if base and base not in used_ids:
        used_ids.add(base)
        return base
    # Try with a numeric suffix
    i = 2
    while f'{base}_{i}' in used_ids:
        i += 1
    used_ids.add(f'{base}_{i}')
    return f'{base}_{i}'

# ── Province TOML entry ───────────────────────────────────────────────────────

def province_entry(p, pid, faction_id):
    excel_id = p[0].strip()
    name     = p[1].strip()
    subregion= p[2].strip()
    owner    = p[3].strip()
    gov_raw  = p[4].strip()
    terrain  = p[6].strip()
    climate  = p[7].strip()
    coastline= p[8].strip()
    port     = p[9].strip()
    resources= p[10].strip() if len(p) > 10 else ''
    faith    = p[11].strip() if len(p) > 11 else 'Animist'
    pop      = int(p[12].strip()) if len(p) > 12 and p[12].strip().isdigit() else 2
    dev      = int(p[13].strip()) if len(p) > 13 and p[13].strip().isdigit() else 2

    emerging_name = p[15].strip() if len(p) > 15 else ''
    trans_type    = p[16].strip() if len(p) > 16 else ''
    key_triggers  = p[17].strip() if len(p) > 17 else ''

    governance = map_governance(gov_raw)
    has_coast  = coastline.strip().lower() == 'yes'
    has_port   = port.strip().lower() == 'yes'
    sea_zones  = get_sea_zones(subregion, has_coast)

    mapped_terrain  = map_terrain(terrain)
    mapped_climate  = map_climate(climate)
    mapped_faith    = map_faith(faith)
    resource_list   = map_resources(resources)
    loyalty         = default_loyalty(governance)
    grievance       = default_grievance(governance, dev)
    enlightenment   = default_enlightenment(subregion, dev)

    lines = [f'[[provinces]]']
    lines.append(f'id = {toml_str(pid)}')
    lines.append(f'name = {toml_str(name)}')
    lines.append(f'subregion = {toml_str(subregion)}')
    lines.append(f'terrain = {toml_str(mapped_terrain)}')
    lines.append(f'climate = {toml_str(mapped_climate)}')
    lines.append(f'has_coastline = {toml_bool(coastline)}')
    lines.append(f'has_port = {toml_bool(port)}')

    if sea_zones:
        zones_str = ', '.join(f'"{z}"' for z in sea_zones)
        lines.append(f'sea_zone_access = [{zones_str}]')
    else:
        lines.append(f'sea_zone_access = []')

    if faction_id:
        lines.append(f'controller = {toml_str(faction_id)}')
    lines.append(f'governance = {toml_str(governance)}')
    lines.append(f'population = {pop}')
    lines.append(f'development = {dev}')
    lines.append(f'loyalty = {loyalty}')
    lines.append(f'grievance = {grievance}')
    if enlightenment > 0.0:
        lines.append(f'enlightenment = {enlightenment}')
    lines.append(f'dominant_faith = {toml_str(mapped_faith)}')

    for good, tier in resource_list:
        lines.append(f'\n[[provinces.resources]]')
        lines.append(f'good = {toml_str(good)}')
        lines.append(f'output = {tier}')

    # Emerging nations: handle multiple separated by '; ' or ','
    if emerging_name and emerging_name.strip() not in ('', '-', 'N/A', 'None'):
        names = [n.strip() for n in re.split(r'[;]', emerging_name) if n.strip()]
        types = [t.strip() for t in re.split(r'[;,]', trans_type) if t.strip()]
        # Just use first name and type for simplicity
        for i, en_name in enumerate(names[:2]):
            ttype = types[i] if i < len(types) else (types[0] if types else 'national_liberation')
            mapped_ttype = map_transformation(ttype)
            trigger_text = key_triggers[:200].replace('"', "'") if key_triggers else 'conditions met'
            lines.append(f'\n[[provinces.emerging_nations]]')
            lines.append(f'name = {toml_str(en_name)}')
            lines.append(f'transformation_type = {toml_str(mapped_ttype)}')
            lines.append(f'key_triggers = [{toml_str(trigger_text)}]')

    return '\n'.join(lines)

# ── Faction TOML entry ───────────────────────────────────────────────────────

def faction_entry(fid, name, capital_pid, gov_type, faith, aggression, rivals,
                  province_count, avg_dev, avg_pop):
    treasury = round(500 + province_count * avg_dev * 120, 0)
    manpower = int(province_count * avg_pop * 250)
    adjective = slug(name).replace('_', ' ').title().split()
    # Rough adjective: drop "Kingdom of", "Empire of", etc.
    adj_words = [w for w in name.split() if w.lower() not in
                 ('kingdom', 'of', 'the', 'empire', 'republic', 'duchy', 'sultanate',
                  'electorate', 'archbishopric', 'bishopric', 'principality', 'grand',
                  'regency', 'imamate', 'emirate', 'khanate', 'confederacy', 'confederation',
                  'company', 'tsardom', 'shogunate', 'dynasty')]
    adjective = (adj_words[0] if adj_words else name.split()[0]) + 'an'
    adjective = adjective.rstrip('aan') + 'an' if adjective.endswith('aan') else adjective

    rivals_str = ', '.join(f'"{r}"' for r in rivals)
    lines = [f'[[factions]]']
    lines.append(f'id = {toml_str(fid)}')
    lines.append(f'name = {toml_str(name)}')
    lines.append(f'adjective = {toml_str(adjective)}')
    lines.append(f'government_type = {toml_str(gov_type)}')
    lines.append(f'capital = {toml_str(capital_pid)}')
    lines.append(f'treasury = {treasury}')
    lines.append(f'stability = 0.70')
    lines.append(f'prestige = 0.65')
    lines.append(f'manpower = {manpower}')
    lines.append(f'naval_manpower = {int(manpower * 0.3)}')
    lines.append(f'aggression = {aggression}')
    lines.append(f'primary_faith = {toml_str(faith)}')
    lines.append(f'rivals = [{rivals_str}]')
    return '\n'.join(lines)

# ── Main ──────────────────────────────────────────────────────────────────────

def main():
    tsv_path = 'master_provinces_extracted.tsv'
    out_dir  = 'data/provinces'
    os.makedirs(out_dir, exist_ok=True)

    raw_provinces = parse_tsv(tsv_path)
    print(f'Parsed {len(raw_provinces)} province rows')

    used_ids = set()
    # Group by region prefix
    region_map = {'EU': [], 'AF': [], 'AM': [], 'AS': [], 'OC': [], 'PA': []}
    faction_provinces = defaultdict(list)  # faction_id -> list of province dicts

    all_province_data = []
    for p in raw_provinces:
        excel_id = p[0].strip()
        region   = excel_id[:2].upper() if len(excel_id) >= 2 else 'EU'
        owner    = p[3].strip()
        faction_id = OWNER_TO_ID.get(owner)
        # Try normalizing encoding issues
        if faction_id is None:
            # Try to match with replacement characters
            for k, v in OWNER_TO_ID.items():
                if slug(k) == slug(owner):
                    faction_id = v
                    break

        pid = make_province_id(p[1].strip(), used_ids)
        entry_str = province_entry(p, pid, faction_id)

        faith  = map_faith(p[11].strip() if len(p) > 11 else '')
        pop    = int(p[12].strip()) if len(p) > 12 and p[12].strip().isdigit() else 2
        dev    = int(p[13].strip()) if len(p) > 13 and p[13].strip().isdigit() else 2

        all_province_data.append({
            'pid': pid, 'region': region, 'entry': entry_str,
            'faction_id': faction_id, 'faith': faith, 'pop': pop, 'dev': dev,
            'name': p[1].strip(), 'owner': owner,
            'capital_city': p[5].strip() if len(p) > 5 else '',
            'governance': map_governance(p[4].strip()),
        })
        if faction_id:
            faction_provinces[faction_id].append(all_province_data[-1])

    # Write province files
    groups = {'europe': [], 'africa': [], 'americas': [], 'asia': [], 'oceania': []}
    prefix_to_file = {
        'EU': 'europe', 'AF': 'africa', 'AM': 'americas',
        'AS': 'asia', 'OC': 'oceania', 'PA': 'oceania'
    }
    for pd_ in all_province_data:
        key = prefix_to_file.get(pd_['region'])
        if key is None:
            # Never silently misfile a province (this once put Tortuga in
            # asia.toml). Warn and fall back by subregion keyword.
            print(f"WARNING: unknown region prefix {pd_['region']!r} for "
                  f"{pd_.get('id', '?')} — check prefix_to_file mapping")
            key = 'americas' if 'caribbean' in pd_['entry'].lower() else 'asia'
        groups[key].append(pd_['entry'])

    for continent, entries in groups.items():
        path = f'{out_dir}/{continent}.toml'
        with open(path, 'w', encoding='utf-8') as f:
            f.write('\n\n'.join(entries) + '\n')
        print(f'  Wrote {len(entries)} provinces → {path}')

    # Build factions
    # Collect all unique owners that map to a faction ID
    all_factions = {}  # fid -> (display_name, [province_dicts])
    for pd_ in all_province_data:
        fid = pd_['faction_id']
        if fid is None: continue
        if fid not in all_factions:
            all_factions[fid] = (pd_['owner'], [])
        all_factions[fid][1].append(pd_)

    # Clean up display names (remove parenthetical suffixes)
    canonical_names = {}
    for fid, (name, _) in all_factions.items():
        clean = re.sub(r'\s*\([^)]+\)\s*$', '', name).strip()
        # Prefer shorter / cleaner name
        if fid not in canonical_names or len(clean) < len(canonical_names[fid]):
            canonical_names[fid] = clean

    faction_lines = []
    for fid in sorted(all_factions.keys()):
        name = canonical_names.get(fid, fid)
        provs = all_factions[fid][1]
        faiths = [p['faith'] for p in provs]

        # Capital: highest dev core territory province, or first province
        core_provs = [p for p in provs if p['governance'] == 'core_territory']
        if not core_provs: core_provs = provs
        capital_prov = max(core_provs, key=lambda p: p['dev'])
        capital_pid  = capital_prov['pid']

        avg_dev = sum(p['dev'] for p in provs) / len(provs) if provs else 2
        avg_pop = sum(p['pop'] for p in provs) / len(provs) if provs else 2

        gov_type   = gov_type_for_faction(name, fid)
        faith      = faith_for_faction(fid, faiths)
        existing   = EXISTING_FACTION_DATA.get(fid)
        aggression = existing[2] if existing else (
            0.65 if len(provs) >= 8 else 0.50 if len(provs) >= 3 else 0.40)
        rivals     = existing[3] if existing else []

        faction_lines.append(faction_entry(
            fid, name, capital_pid, gov_type, faith, aggression, rivals,
            len(provs), avg_dev, avg_pop
        ))

    with open('data/factions.toml', 'w', encoding='utf-8') as f:
        f.write('\n\n'.join(faction_lines) + '\n')
    print(f'  Wrote {len(faction_lines)} factions → data/factions.toml')

    # Also write new adjacency.toml with updated subregion names
    write_adjacency()

    print(f'\nDone. {len(all_province_data)} provinces, {len(faction_lines)} factions.')

def write_adjacency():
    borders = [
        # British Isles / France / Low Countries / HRE
        ('British Isles', 'France'),
        ('British Isles', 'Low Countries'),
        ('France', 'Low Countries'),
        ('France', 'Iberia'),
        ('France', 'Italy'),
        ('France', 'HRE / Germany'),
        ('France', 'Small States'),
        ('Low Countries', 'HRE / Germany'),
        ('Iberia', 'North Africa'),
        # Italy
        ('Italy', 'Habsburg Lands'),
        ('Italy', 'Ottoman Europe'),
        ('Italy', 'Small States'),
        # HRE / Scandinavia / Baltic
        ('HRE / Germany', 'Habsburg Lands'),
        ('HRE / Germany', 'Poland-Lithuania'),
        ('HRE / Germany', 'Scandinavia'),
        ('HRE / Germany', 'Small States'),
        # Habsburg / Balkans / Ottoman
        ('Habsburg Lands', 'Ottoman Europe'),
        ('Habsburg Lands', 'Poland-Lithuania'),
        ('Ottoman Europe', 'Poland-Lithuania'),
        ('Ottoman Europe', 'Anatolia'),
        ('Ottoman Europe', 'Caucasus'),
        ('Ottoman Europe', 'Russia'),
        # Scandinavia / Baltic / Poland / Russia
        ('Scandinavia', 'Poland-Lithuania'),
        ('Scandinavia', 'Russia'),
        ('Poland-Lithuania', 'Russia'),
        # Russia / Caucasus / Steppe
        ('Russia', 'Caucasus'),
        ('Russia', 'Central Asia - Steppe'),
        ('Russia', 'Siberia'),
        ('Russia', 'Eastern Europe'),
        # North Africa / Levant / Anatolia
        ('North Africa', 'Sahel'),
        ('North Africa', 'Levant'),
        ('North Africa', 'Anatolia'),
        ('Levant', 'Anatolia'),
        ('Levant', 'Arabia'),
        ('Levant', 'Mesopotamia'),
        # Arabia / Persia / Caucasus
        ('Arabia', 'Persia'),
        ('Arabia', 'Mesopotamia'),
        ('Arabia', 'East Africa'),
        ('Persia', 'Mesopotamia'),
        ('Persia', 'Afghanistan'),
        ('Persia', 'Central Asia'),
        ('Persia', 'Caucasus'),
        ('Persia', 'Afghanistan borderlands'),
        ('Caucasus', 'Anatolia'),
        # Central Asia
        ('Central Asia', 'Afghanistan'),
        ('Central Asia', 'Afghanistan borderlands'),
        ('Central Asia', 'Central Asia - Steppe'),
        ('Central Asia', 'India - Mughal Core'),
        ('Central Asia - Steppe', 'Inner Asia'),
        ('Central Asia - Steppe', 'Siberia'),
        ('Central Asia - Steppe', 'Steppe'),
        ('Afghanistan', 'Afghanistan borderlands'),
        ('Afghanistan', 'India - Mughal Core'),
        ('Inner Asia', 'China'),
        ('Inner Asia', 'Siberia'),
        # India
        ('India - Mughal Core', 'India - Deccan'),
        ('India - Mughal Core', 'India - South'),
        ('India - Mughal Core', 'SE Asia - Mainland'),
        ('India - Deccan', 'India - South'),
        # East / SE Asia
        ('SE Asia - Mainland', 'China'),
        ('SE Asia - Mainland', 'SE Asia - Maritime'),
        ('China', 'East Asia'),
        # Africa
        ('Sahel', 'West Africa'),
        ('West Africa', 'Central Africa'),
        ('Central Africa', 'East Africa'),
        ('Central Africa', 'Southern Africa'),
        ('East Africa', 'Southern Africa'),
        # Americas
        ('North America - English', 'North America - French'),
        ('North America - English', 'North America - Indigenous'),
        ('North America - French', 'North America - Indigenous'),
        ('North America - Spanish', 'North America - Indigenous'),
        ('North America - Spanish', 'Central America'),
        ('Central America', 'South America - Spanish'),
        ('South America - Spanish', 'South America - Portuguese'),
        ('South America - Spanish', 'South America - Indigenous'),
        ('South America - Portuguese', 'South America - Indigenous'),
        ('South America - Spanish', 'South America - European'),
        ('South America - Portuguese', 'South America - European'),
    ]

    lines = ['# Subregion land border adjacency (updated to match master_provinces_1680.xlsx subregion names)',
             '# Sea connectivity is derived automatically from sea_zone_access on province data.\n']
    for a, b in borders:
        lines.append('[[land_borders]]')
        lines.append(f'a = {toml_str(a)}')
        lines.append(f'b = {toml_str(b)}')
        lines.append('')

    with open('data/adjacency.toml', 'w', encoding='utf-8') as f:
        f.write('\n'.join(lines))
    print(f'  Wrote {len(borders)} subregion borders → data/adjacency.toml')

if __name__ == '__main__':
    main()
