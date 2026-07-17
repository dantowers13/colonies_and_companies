#!/usr/bin/env python3
"""Seed ETW-style named towns into the province data.

Replaces the anonymous [[provinces.resources]] entries with named
[[provinces.towns]] — the first town is the provincial capital. Existing
productions map onto the first towns (developed); remaining names become
undeveloped towns awaiting population growth. Town count per province:
min(max(population, n_productions) + 1, 5) — rich regions get many, Iceland
gets few. Names are 1680-appropriate; several deliberately post-1680
foundations (Calcutta, New Orleans, Kingston, Port-au-Prince, Petropavlovsk,
Yogyakarta) are seeded as undeveloped towns waiting for their moment.
"""

import re
from pathlib import Path

TOWNS = {
    # ── Europe ──────────────────────────────────────────────────────────
    "ile_de_france": ["Paris", "Versailles", "Saint-Denis", "Orléans", "Chartres"],
    "normandy": ["Rouen", "Le Havre", "Caen", "Cherbourg", "Dieppe"],
    "brittany": ["Rennes", "Nantes", "Brest", "Saint-Malo"],
    "picardy": ["Amiens", "Calais", "Abbeville", "Saint-Quentin"],
    "champagne": ["Reims", "Troyes", "Châlons", "Épernay"],
    "burgundy": ["Dijon", "Auxerre", "Beaune", "Mâcon"],
    "languedoc": ["Toulouse", "Montpellier", "Nîmes", "Narbonne", "Béziers"],
    "provence": ["Aix-en-Provence", "Marseille", "Toulon", "Arles"],
    "guyenne": ["Bordeaux", "Bayonne", "Périgueux", "Agen", "Libourne"],
    "dauphine": ["Grenoble", "Valence", "Vienne"],
    "alsace": ["Strasbourg", "Colmar", "Mulhouse", "Haguenau"],
    "franche_comte": ["Besançon", "Dole", "Vesoul", "Salins"],
    "artois": ["Arras", "Béthune", "Saint-Omer", "Lens"],
    "french_flanders": ["Lille", "Dunkirk", "Douai", "Valenciennes"],
    "roussillon": ["Perpignan", "Collioure", "Prades"],
    "auvergne": ["Clermont-Ferrand", "Aurillac", "Le Puy"],
    "poitou": ["Poitiers", "La Rochelle", "Niort", "Fontenay"],
    "old_castile": ["Valladolid", "Burgos", "Salamanca", "Segovia"],
    "new_castile_la_mancha": ["Madrid", "Toledo", "Cuenca", "Ciudad Real"],
    "andalusia": ["Seville", "Cádiz", "Granada", "Córdoba", "Málaga"],
    "aragon": ["Zaragoza", "Huesca", "Teruel"],
    "catalonia": ["Barcelona", "Tarragona", "Girona", "Lleida"],
    "valencia": ["Valencia", "Alicante", "Castellón", "Orihuela"],
    "galicia": ["Santiago de Compostela", "A Coruña", "Vigo", "Ourense"],
    "navarre": ["Pamplona", "Tudela", "Estella"],
    "balearic_islands": ["Palma", "Mahón", "Ibiza"],
    "murcia": ["Murcia", "Cartagena", "Lorca"],
    "spanish_netherlands": ["Brussels", "Antwerp", "Ghent", "Bruges"],
    "duchy_of_milan": ["Milan", "Pavia", "Como", "Cremona"],
    "kingdom_of_naples": ["Naples", "Bari", "Salerno", "Foggia", "Taranto"],
    "kingdom_of_sicily": ["Palermo", "Messina", "Catania", "Syracuse"],
    "sardinia": ["Cagliari", "Sassari"],
    "portugal": ["Lisbon", "Porto", "Coimbra", "Braga"],
    "algarve": ["Faro", "Lagos", "Tavira"],
    "london_southeast_england": ["London", "Canterbury", "Portsmouth", "Oxford", "Dover"],
    "southwest_england": ["Bristol", "Exeter", "Plymouth", "Bath"],
    "northern_england": ["York", "Newcastle", "Liverpool", "Manchester"],
    "wales": ["Cardiff", "Swansea", "Caernarfon"],
    "lowland_scotland": ["Edinburgh", "Glasgow", "Dundee", "Stirling"],
    "highland_scotland": ["Inverness", "Elgin", "Dunvegan"],
    "the_pale_leinster": ["Dublin", "Drogheda", "Kilkenny", "Wexford"],
    "western_ireland": ["Galway", "Limerick", "Sligo"],
    "holland": ["Amsterdam", "Rotterdam", "The Hague", "Leiden", "Haarlem"],
    "united_provinces_east": ["Utrecht", "Groningen", "Arnhem", "Zwolle"],
    "brandenburg": ["Berlin", "Potsdam", "Frankfurt an der Oder"],
    "east_prussia": ["Königsberg", "Memel", "Tilsit", "Insterburg"],
    "pomerania": ["Stettin", "Stralsund", "Greifswald"],
    "saxony": ["Dresden", "Leipzig", "Chemnitz", "Freiberg"],
    "bavaria": ["Munich", "Regensburg", "Landshut", "Ingolstadt"],
    "hanover": ["Hanover", "Brunswick", "Göttingen", "Celle"],
    "palatinate": ["Heidelberg", "Mannheim", "Speyer"],
    "wurttemberg": ["Stuttgart", "Tübingen", "Ulm", "Heilbronn"],
    "hesse": ["Kassel", "Marburg", "Fulda"],
    "rhineland": ["Cologne", "Aachen", "Koblenz", "Bonn"],
    "mecklenburg": ["Schwerin", "Rostock", "Wismar"],
    "franconia": ["Nuremberg", "Würzburg", "Bamberg"],
    "austria": ["Vienna", "Linz", "Wiener Neustadt", "Krems"],
    "bohemia": ["Prague", "Plzeň", "České Budějovice", "Kutná Hora"],
    "moravia": ["Brno", "Olomouc", "Znojmo", "Jihlava"],
    "silesia": ["Breslau", "Oppeln", "Glogau"],
    "tyrol": ["Innsbruck", "Bozen", "Trent", "Brixen"],
    "styria": ["Graz", "Leoben", "Maribor"],
    "carniola": ["Ljubljana", "Novo Mesto", "Kranj"],
    "royal_hungary": ["Pressburg", "Kaschau", "Sopron", "Trencsén"],
    "croatia": ["Zagreb", "Karlovac", "Varaždin"],
    "rumelia_thrace": ["Constantinople", "Adrianople", "Gallipoli", "Plovdiv", "Burgas"],
    "greece": ["Athens", "Larissa", "Thebes"],
    "serbia": ["Belgrade", "Niš", "Smederevo"],
    "bosnia": ["Sarajevo", "Banja Luka", "Mostar"],
    "ottoman_hungary": ["Buda", "Pécs", "Szeged"],
    "wallachia": ["Bucharest", "Craiova", "Târgoviște"],
    "moldavia": ["Iași", "Galați", "Suceava"],
    "transylvania": ["Hermannstadt", "Klausenburg", "Kronstadt"],
    "albania": ["Shkodër", "Durrës", "Vlorë"],
    "macedonia": ["Salonica", "Skopje", "Bitola"],
    "crete": ["Candia", "Chania", "Rethymno"],
    "morea_peloponnese": ["Nauplia", "Patras", "Mistra", "Corinth"],
    "greater_poland": ["Poznań", "Kalisz", "Gniezno"],
    "lesser_poland": ["Kraków", "Lublin", "Sandomierz", "Częstochowa"],
    "masovia": ["Warsaw", "Płock", "Łomża", "Radom"],
    "royal_prussia": ["Danzig", "Thorn", "Elbing", "Marienburg"],
    "lithuania": ["Vilnius", "Kaunas", "Grodno", "Minsk"],
    "ruthenia": ["Lviv", "Kamianets", "Lutsk"],
    "courland": ["Mitau", "Libau", "Windau", "Goldingen"],
    "muscovy": ["Moscow", "Tula", "Yaroslavl", "Vladimir", "Tver"],
    "novgorod": ["Novgorod", "Pskov", "Tikhvin"],
    "archangelsk": ["Archangel", "Kholmogory", "Mezen"],
    "don_region": ["Cherkassk", "Azov"],
    "astrakhan": ["Astrakhan", "Tsaritsyn"],
    "smolensk": ["Smolensk", "Vyazma", "Bryansk"],
    "denmark": ["Copenhagen", "Odense", "Aarhus", "Aalborg"],
    "norway": ["Christiania", "Bergen", "Trondheim", "Stavanger"],
    "iceland": ["Reykjavík", "Akureyri"],
    "faroe_islands": ["Tórshavn", "Kirkjubøur"],
    "sweden": ["Stockholm", "Gothenburg", "Uppsala", "Norrköping"],
    "scania": ["Malmö", "Lund", "Helsingborg"],
    "finland": ["Åbo", "Helsingfors", "Viborg", "Uleåborg"],
    "swedish_baltic_provinces": ["Riga", "Reval", "Dorpat", "Narva"],
    "republic_of_venice": ["Venice", "Verona", "Padua", "Brescia"],
    "papal_states": ["Rome", "Bologna", "Ancona", "Ferrara"],
    "grand_duchy_of_tuscany": ["Florence", "Pisa", "Livorno", "Siena"],
    "republic_of_genoa": ["Genoa", "Savona", "La Spezia"],
    "duchy_of_savoy_piedmont": ["Turin", "Chambéry", "Nice", "Asti"],
    "corsica": ["Bastia", "Ajaccio"],
    "emilia": ["Modena", "Parma", "Reggio", "Piacenza"],
    "swiss_confederation": ["Zurich", "Bern", "Basel", "Geneva"],
    "andorra": ["Andorra la Vella", "Ordino", "Sant Julià"],
    "monaco": ["Monaco", "Menton"],
    "san_marino": ["City of San Marino", "Borgo Maggiore", "Serravalle"],
    "malta": ["Valletta", "Mdina", "Birgu"],
    "ragusa": ["Ragusa", "Cavtat", "Ston"],
    "luxembourg": ["Luxembourg", "Echternach", "Diekirch"],
    "lorraine": ["Nancy", "Metz", "Verdun"],
    "liege": ["Liège", "Verviers", "Huy"],
    "crimea": ["Bakhchisarai", "Kaffa", "Yevpatoria"],
    # ── Africa ──────────────────────────────────────────────────────────
    "morocco": ["Fez", "Marrakesh", "Meknes", "Salé"],
    "algiers": ["Algiers", "Oran", "Constantine"],
    "tunis": ["Tunis", "Kairouan", "Sousse"],
    "tripoli": ["Tripoli", "Benghazi"],
    "egypt": ["Cairo", "Alexandria", "Rosetta", "Asyut", "Damietta"],
    "senegambia": ["Saint-Louis", "Gorée", "Cacheu", "Albreda"],
    "futa_jallon_upper_guinea": ["Timbo", "Labé", "Kankan", "Falaba"],
    "akan_coast": ["Kumasi", "Elmina", "Cape Coast", "Accra"],
    "aja_coast": ["Allada", "Ouidah", "Abomey"],
    "benin": ["Benin City", "Ughoton", "Owo", "Agbor"],
    "niger_delta": ["Bonny", "Calabar", "Brass"],
    "oyo": ["Oyo-Ile", "Ilorin", "Ijebu-Ode", "Ife"],
    "bornu": ["Ngazargamu", "Dikwa", "Mongonu"],
    "hausaland": ["Kano", "Katsina", "Zaria", "Gobir", "Daura"],
    "middle_niger_bambara": ["Ségou", "Djenné", "Timbuktu", "Mopti"],
    "kongo": ["Mbanza-Kongo", "Soyo", "Mbamba", "Nkondo"],
    "ndongo_angola": ["Luanda", "Massangano", "Benguela", "Pungo Andongo"],
    "loango_coast": ["Loango", "Cabinda", "Malemba", "Mayumba"],
    "luba_lunda": ["Musumba", "Kabongo", "Mulundu", "Katanga Camps"],
    "ethiopia": ["Gondar", "Axum", "Debre Berhan", "Lalibela", "Adwa"],
    "horn_of_africa": ["Zeila", "Berbera", "Mogadishu", "Barawa"],
    "swahili_coast": ["Mombasa", "Malindi", "Lamu"],
    "great_lakes": ["Mengo", "Mparo", "Karagwe", "Rubaga"],
    "kilwa_southern_swahili": ["Kilwa Kisiwani", "Songo Mnara", "Mikindani", "Lindi"],
    "mutapa_zimbabwe": ["Zvongombe", "Great Zimbabwe", "Khami", "Dande"],
    "makua_coast": ["Mozambique Island", "Quelimane", "Sofala", "Angoche"],
    "khoikhoi_lands_cape": ["Cape Town", "Stellenbosch", "Saldanha"],
    "madagascar": ["Antananarivo", "Toamasina", "Fort-Dauphin", "Mahajanga"],
    # ── Americas ────────────────────────────────────────────────────────
    "new_england": ["Boston", "Salem", "Newport", "Hartford"],
    "new_york_new_jersey": ["New York", "Albany", "Newark", "Kingston-upon-Hudson"],
    "pennsylvania_delaware": ["Philadelphia", "Chester", "New Castle", "Germantown"],
    "virginia_maryland": ["Jamestown", "St. Mary's City", "Norfolk", "Annapolis"],
    "carolinas": ["Charles Town", "Albemarle", "Port Royal Sound"],
    "hudson_bay_territory": ["York Factory", "Fort Albany", "Moose Factory"],
    "canada_new_france": ["Quebec", "Montreal", "Trois-Rivières", "Tadoussac"],
    "acadia": ["Port Royal", "Canso", "Beaubassin", "Grand-Pré"],
    "louisiana_illinois_country": ["Fort Saint-Louis", "Kaskaskia", "New Orleans", "Biloxi"],
    "haudenosaunee_confederacy": ["Onondaga", "Ganondagan", "Oneida", "Tiononderoge"],
    "cherokee_s_appalachia": ["Chota", "Tanasi", "Keowee"],
    "creek_confederacy": ["Coweta", "Tuckabatchee", "Okmulgee"],
    "great_plains_nations": ["Pawnee Villages", "Mandan Villages", "Osage Towns"],
    "pacific_northwest_nations": ["Yuquot", "Sitka", "Skidegate", "Kitwanga"],
    "jamaica": ["Port Royal", "Spanish Town", "Kingston"],
    "barbados": ["Bridgetown", "Speightstown", "Holetown"],
    "leeward_islands_english": ["St. John's", "Basseterre", "Charlestown", "Plymouth"],
    "saint_domingue": ["Cap-Français", "Léogâne", "Port-au-Prince", "Les Cayes"],
    "martinique_guadeloupe": ["Fort-Royal", "Saint-Pierre", "Basse-Terre"],
    "santo_domingo": ["Santo Domingo", "Santiago de los Caballeros", "Azua", "La Vega"],
    "cuba": ["Havana", "Santiago de Cuba", "Trinidad", "Camagüey"],
    "dutch_antilles": ["Willemstad", "Oranjestad", "Kralendijk"],
    "danish_west_indies": ["Charlotte Amalie", "Christiansted", "Frederiksted", "Coral Bay"],
    "central_mexico": ["Mexico City", "Puebla", "Veracruz", "Guadalajara", "Oaxaca"],
    "northern_mexico_mining_frontier": ["Zacatecas", "Durango", "Chihuahua", "San Luis Potosí"],
    "central_america": ["Santiago de Guatemala", "León", "Granada", "Comayagua"],
    "panama": ["Panama City", "Portobelo"],
    "coastal_peru_lima": ["Lima", "Callao", "Trujillo", "Arequipa"],
    "upper_peru_potosi": ["Potosí", "La Paz", "La Plata", "Oruro"],
    "rio_de_la_plata": ["Buenos Aires", "Córdoba", "Santa Fe", "Corrientes"],
    "chile": ["Santiago", "Valparaíso", "Concepción", "La Serena"],
    "new_granada": ["Bogotá", "Cartagena", "Popayán"],
    "quito": ["Quito", "Guayaquil", "Cuenca"],
    "ne_brazil_bahia_pernambuco": ["Salvador", "Recife", "Olinda", "São Luís"],
    "se_brazil_rio_sao_paulo": ["Rio de Janeiro", "São Paulo", "Santos", "Paraty"],
    "grao_para_amazon": ["Belém", "Manaus"],
    "southern_brazil_colonia": ["Colônia do Sacramento", "Laguna", "Rio Grande", "Curitiba"],
    "mapuche_araucania": ["Arauco", "Tucapel", "Villarrica", "Purén"],
    "comancheria": ["Comanche Rancherías", "Llano Estacado Camps", "Wichita Villages"],
    "amazon_basin_peoples": ["Omagua Villages", "Tapajós Villages", "Marajó Villages"],
    "timucua_la_florida": ["St. Augustine", "San Luis de Apalachee"],
    "spanish_new_mexico": ["Santa Fe", "Taos"],
    "bermuda": ["St. George's", "Hamilton", "Somerset"],
    "guiana_coast": ["Paramaribo", "Cayenne", "Berbice", "Georgetown"],
    "tortuga": ["Cayona", "Basse-Terre"],
    # ── Asia ────────────────────────────────────────────────────────────
    "western_anatolia": ["Smyrna", "Bursa", "Manisa", "Aydın"],
    "central_anatolia": ["Ankara", "Konya", "Kayseri"],
    "eastern_anatolia": ["Erzurum", "Van", "Kars"],
    "southern_anatolia_cilicia": ["Adana", "Tarsus", "Antalya", "Alanya"],
    "syria": ["Damascus", "Homs", "Hama", "Palmyra"],
    "aleppo": ["Aleppo", "Antioch", "Alexandretta", "Urfa"],
    "palestine": ["Jerusalem", "Jaffa", "Gaza", "Acre"],
    "lebanon": ["Beirut", "Sidon", "Tyre"],
    "iraq_baghdad": ["Baghdad", "Mosul", "Kirkuk"],
    "basra": ["Basra", "Qurna", "Zubair"],
    "hejaz": ["Mecca", "Medina", "Jeddah"],
    "yemen": ["Sana'a", "Mocha", "Aden", "Taiz"],
    "oman": ["Muscat", "Nizwa", "Sohar"],
    "inner_arabia_najd": ["Diriyah", "Riyadh", "Ha'il"],
    "azerbaijan_nw_persia": ["Tabriz", "Ardabil", "Urmia", "Ganja"],
    "isfahan_central_persia": ["Isfahan", "Kashan", "Qom", "Yazd"],
    "fars": ["Shiraz", "Lar", "Fasa"],
    "khorasan": ["Mashhad", "Nishapur", "Sabzevar"],
    "persian_gulf_coast": ["Bandar Abbas", "Hormuz"],
    "khuzestan": ["Shushtar", "Dezful", "Ahvaz", "Hawiza"],
    "delhi_upper_doab": ["Delhi", "Agra", "Mathura", "Meerut", "Aligarh"],
    "bihar": ["Patna", "Gaya", "Munger", "Bhagalpur"],
    "western_bengal": ["Hooghly", "Murshidabad", "Burdwan", "Calcutta", "Nadia"],
    "eastern_bengal_dhaka": ["Dhaka", "Chittagong", "Sylhet", "Barisal", "Rajshahi"],
    "awadh": ["Lucknow", "Faizabad", "Ayodhya", "Banaras", "Bareilly"],
    "punjab": ["Lahore", "Multan", "Amritsar", "Sialkot", "Peshawar"],
    "rajputana": ["Amber", "Jodhpur", "Udaipur", "Bikaner"],
    "gujarat": ["Surat", "Ahmedabad", "Cambay", "Baroda", "Bharuch"],
    "sindh": ["Thatta", "Sehwan", "Sukkur", "Shikarpur"],
    "kashmir": ["Srinagar", "Jammu", "Baramulla"],
    "bijapur": ["Bijapur", "Belgaum", "Raichur", "Gulbarga"],
    "golconda_hyderabad": ["Hyderabad", "Golconda", "Machilipatnam", "Warangal"],
    "maratha_homeland": ["Raigad", "Pune", "Chaul", "Satara", "Nashik"],
    "mysore": ["Seringapatam", "Mysore", "Bangalore", "Chitradurga"],
    "malabar_coast": ["Calicut", "Cochin", "Cannanore", "Quilon"],
    "coromandel_coast": ["Madras", "Pondicherry", "San Thome", "Pulicat"],
    "ceylon": ["Kandy", "Colombo", "Galle", "Jaffna"],
    "madurai_deep_south": ["Madurai", "Tanjore", "Tirunelveli"],
    "bukhara": ["Bukhara", "Qarshi", "Termez", "Kerki"],
    "samarkand": ["Samarkand", "Shahrisabz", "Jizzakh", "Panjakent"],
    "ferghana_valley": ["Kokand", "Andijan", "Margilan", "Namangan"],
    "khiva_khorezm": ["Khiva", "Urgench", "Hazarasp", "Kungrat"],
    "kazakh_lesser_horde": ["Saraychik", "Lesser Horde Ordas", "Aral Camps"],
    "kazakh_middle_horde": ["Turkestan", "Middle Horde Ordas", "Sygnak"],
    "kazakh_great_horde": ["Sayram", "Great Horde Ordas", "Taraz"],
    "turkmen_lands": ["Merv", "Konye-Urgench", "Akhal Oases"],
    "kabul": ["Kabul", "Jalalabad", "Ghazni"],
    "kandahar": ["Kandahar", "Qalat", "Girishk"],
    "herat": ["Herat", "Farah", "Sabzawar"],
    "baluchistan": ["Kalat", "Quetta", "Gwadar"],
    "western_siberia": ["Tobolsk", "Tyumen", "Tomsk", "Surgut"],
    "central_siberia": ["Krasnoyarsk", "Yeniseysk", "Irkutsk", "Bratsk"],
    "eastern_siberia_yakutia": ["Yakutsk", "Vilyuysk", "Olyokminsk", "Zhigansk"],
    "transbaikal_dauria": ["Nerchinsk", "Chita", "Selenginsk", "Barguzin"],
    "kamchatka_pacific_coast": ["Okhotsk", "Anadyrsk", "Petropavlovsk", "Bolsheretsk"],
    "kalmyk_steppe": ["Torghut Ordas", "Dörbet Camps"],
    "georgia": ["Tbilisi", "Kutaisi", "Gori", "Telavi"],
    "armenia": ["Yerevan", "Etchmiadzin", "Gyumri", "Nakhichevan"],
    "dagestan_north_caucasus": ["Derbent", "Tarki", "Endirey"],
    "circassia": ["Taman", "Circassian Aouls", "Sunzha Forts"],
    "zhili_northern_china": ["Beijing", "Tianjin", "Baoding", "Zhengding", "Xuanhua"],
    "jiangnan_lower_yangtze": ["Nanjing", "Suzhou", "Hangzhou", "Yangzhou", "Shanghai"],
    "fujian_south_coast": ["Fuzhou", "Amoy", "Quanzhou", "Zhangzhou", "Ningbo"],
    "guangdong_canton": ["Canton", "Foshan", "Macau", "Chaozhou", "Zhaoqing"],
    "sichuan": ["Chengdu", "Chongqing", "Luzhou", "Mianyang"],
    "yunnan": ["Kunming", "Dali", "Lijiang", "Tengchong"],
    "huguang_central_china": ["Wuchang", "Hankou", "Changsha", "Jingzhou", "Xiangyang"],
    "shandong": ["Jinan", "Linqing", "Yanzhou", "Dengzhou", "Qingdao"],
    "manchuria": ["Mukden", "Ningguta", "Jilin", "Aigun"],
    "taiwan": ["Tainan", "Tamsui", "Keelung", "Changhua"],
    "eastern_japan_kanto": ["Edo", "Odawara", "Mito", "Utsunomiya", "Kamakura"],
    "western_japan_kansai": ["Kyoto", "Osaka", "Sakai", "Nara", "Hyogo"],
    "kyushu": ["Nagasaki", "Hakata", "Kagoshima", "Kumamoto"],
    "korea": ["Hanyang", "Pyongyang", "Kaesong", "Busan"],
    "mongolia": ["Urga", "Uliastai", "Khovd"],
    "dzungaria": ["Ghulja", "Chuguchak", "Turfan"],
    "tibet": ["Lhasa", "Shigatse", "Gyantse"],
    "ayutthaya_siam": ["Ayutthaya", "Thonburi", "Phitsanulok", "Lopburi"],
    "lan_na": ["Chiang Mai", "Chiang Rai", "Lampang", "Nan"],
    "lan_xang_laos": ["Vientiane", "Luang Prabang", "Champasak"],
    "toungoo_burma": ["Ava", "Pegu", "Syriam", "Toungoo"],
    "ang_ngoai_tonkin": ["Thăng Long", "Phố Hiến", "Nam Định", "Thanh Hóa"],
    "ang_trong_cochinchina": ["Phú Xuân", "Hội An", "Quy Nhơn", "Saigon"],
    "cambodia": ["Oudong", "Phnom Penh", "Battambang"],
    "java_dutch_voc": ["Batavia", "Semarang", "Surabaya", "Cirebon", "Tegal"],
    "mataram_java_interior": ["Kartasura", "Kediri", "Yogyakarta", "Surakarta", "Malang"],
    "maluku_spice_islands": ["Ambon", "Ternate", "Banda Neira"],
    "makassar_sulawesi": ["Makassar", "Manado", "Palopo"],
    "aceh": ["Banda Aceh", "Pidie", "Meulaboh", "Langsa"],
    "johor_malay_peninsula": ["Johor Lama", "Malacca", "Terengganu", "Patani"],
    "banten": ["Banten", "Serang", "Lampung"],
    "borneo": ["Brunei", "Banjarmasin", "Pontianak", "Kutai"],
    "philippines": ["Manila", "Cebu", "Vigan", "Iloilo"],
    "sulu_mindanao": ["Jolo", "Cotabato"],
    # ── Oceania ─────────────────────────────────────────────────────────
    "tonga": ["Mu'a", "Neiafu", "Nuku'alofa", "Hihifo"],
    "samoa": ["Apia", "Leone", "Mulifanua", "Safotu"],
    "fiji": ["Bau", "Rewa", "Levuka", "Verata"],
    "hawai_i": ["Waipi'o", "Kailua", "Honolulu", "Lahaina"],
    "aotearoa_new_zealand": ["Tāmaki Pā", "Kaiapoi Pā", "Ōtākou"],
    "eora_eastern_nations": ["Warrane", "Kamay", "Burramatta"],
    "yolngu_western_nations": ["Yirrkala", "Galiwin'ku"],
    "mariana_islands": ["Hagåtña", "Umatac", "Rota", "Tinian"],
    "caroline_marshall_islands": ["Nan Madol", "Yap Villages", "Palau Villages", "Kosrae"],
}

# Extra towns for the great provinces (pop tiers 4-5 support 7-10 towns).
EXTEND = {
    "ile_de_france": ["Fontainebleau", "Meaux", "Melun", "Pontoise", "Étampes"],
    "london_southeast_england": ["Southampton", "Windsor", "Rochester", "Reading", "Guildford"],
    "rumelia_thrace": ["Sofia", "Silistra", "Varna", "Üsküdar", "Tekirdağ"],
    "zhili_northern_china": ["Shanhaiguan", "Datong", "Kalgan", "Tongzhou", "Cangzhou"],
    "jiangnan_lower_yangtze": ["Songjiang", "Wuxi", "Changzhou", "Zhenjiang", "Nantong"],
    "normandy": ["Bayeux", "Honfleur"],
    "languedoc": ["Carcassonne", "Albi"],
    "guyenne": ["Bergerac", "Dax"],
    "andalusia": ["Jerez", "Almería", "Gibraltar"],
    "kingdom_of_naples": ["Lecce", "Reggio Calabria"],
    "holland": ["Delft", "Dordrecht"],
    "muscovy": ["Ryazan", "Kaluga"],
    "egypt": ["Suez", "Minya"],
    "hausaland": ["Rano", "Zamfara"],
    "ethiopia": ["Debre Tabor", "Ankober"],
    "central_mexico": ["Querétaro", "Valladolid de Michoacán"],
    "delhi_upper_doab": ["Rohtak", "Saharanpur"],
    "western_bengal": ["Midnapore", "Cossimbazar"],
    "eastern_bengal_dhaka": ["Comilla", "Mymensingh"],
    "awadh": ["Gorakhpur", "Jaunpur"],
    "punjab": ["Gujranwala", "Jalandhar"],
    "gujarat": ["Navsari", "Patan"],
    "fujian_south_coast": ["Putian", "Longyan"],
    "guangdong_canton": ["Huizhou", "Leizhou"],
    "huguang_central_china": ["Yuezhou", "Hengyang"],
    "shandong": ["Jining", "Tai'an"],
    "eastern_japan_kanto": ["Kawagoe", "Chōshi"],
    "western_japan_kansai": ["Wakayama", "Ōtsu"],
    "java_dutch_voc": ["Pekalongan", "Rembang"],
    "mataram_java_interior": ["Ponorogo", "Madiun"],
    "northern_england": ["Hull", "Durham"],
    "sweden": ["Karlskrona"],
}

# Historical naval bases seeded as working shipyards (developed, no trade
# good — their business is the fleet). Karlskrona was founded in exactly 1680.
SHIPYARDS = {
    "london_southeast_england": "Portsmouth",
    "brittany": "Brest",
    "provence": "Toulon",
    "murcia": "Cartagena",
    "sweden": "Karlskrona",
    "rumelia_thrace": "Gallipoli",
}

# Real-population conversion: tier → thousands, with a deterministic
# per-province jitter so the world doesn't look quantised.
POP_BASELINE = {1: 100, 2: 300, 3: 1000, 4: 4000, 5: 12000}


def convert_population(pid: str, tier: int) -> int:
    import zlib

    jitter = 0.8 + (zlib.crc32(pid.encode()) % 41) / 100.0  # 0.80–1.20
    value = POP_BASELINE[tier] * jitter
    step = 10 if value < 1000 else 100
    return int(round(value / step) * step)


def population_index(thousands: int) -> float:
    return min(max((thousands / 100.0) ** 0.45, 0.5), 10.0)


# The towns that anchor each coastal province's sea trade — coastal provinces
# can have several working ports (Northern England: Newcastle, Liverpool,
# Hull). Curated; provinces with has_port and no entry default to the
# capital. Names must be in TOWNS (after EXTEND).
PORTS = {
    "normandy": "Le Havre",
    "brittany": "Nantes",
    "picardy": "Calais",
    "provence": "Marseille",
    "poitou": "La Rochelle",
    "andalusia": "Cádiz",
    "galicia": "A Coruña",
    "spanish_netherlands": "Antwerp",
    "kingdom_of_sicily": "Messina",
    "northern_england": "Newcastle",
    "papal_states": "Ancona",
    "grand_duchy_of_tuscany": "Livorno",
    "duchy_of_savoy_piedmont": "Nice",
    "mecklenburg": "Rostock",
    "courland": "Libau",
    "morea_peloponnese": "Patras",
    "albania": "Durrës",
    "crimea": "Kaffa",
    "norway": "Bergen",
    "egypt": "Alexandria",
    "morocco": "Salé",
    "senegambia": "Gorée",
    "akan_coast": "Elmina",
    "aja_coast": "Ouidah",
    "benin": "Ughoton",
    "kongo": "Soyo",
    "madagascar": "Toamasina",
    "central_mexico": "Veracruz",
    "panama": "Portobelo",
    "coastal_peru_lima": "Callao",
    "chile": "Valparaíso",
    "new_granada": "Cartagena",
    "quito": "Guayaquil",
    "louisiana_illinois_country": "New Orleans",
    "southern_anatolia_cilicia": "Antalya",
    "aleppo": "Alexandretta",
    "palestine": "Jaffa",
    "hejaz": "Jeddah",
    "yemen": "Mocha",
    "eastern_bengal_dhaka": "Chittagong",
    "ceylon": "Colombo",
    "golconda_hyderabad": "Machilipatnam",
    "maratha_homeland": "Chaul",
    "western_japan_kansai": "Osaka",
    "korea": "Busan",
    "zhili_northern_china": "Tianjin",
    "jiangnan_lower_yangtze": "Shanghai",
    "fujian_south_coast": "Amoy",
    "shandong": "Dengzhou",
    "toungoo_burma": "Syriam",
    "ang_ngoai_tonkin": "Phố Hiến",
    "ang_trong_cochinchina": "Hội An",
    "cambodia": "Phnom Penh",
    "johor_malay_peninsula": "Malacca",
}

# Multi-port provinces (overrides the single entries above where present).
PORTS.update({
    "northern_england": ["Newcastle", "Liverpool", "Hull"],
    "london_southeast_england": ["London", "Portsmouth", "Dover"],
    "southwest_england": ["Bristol", "Plymouth"],
    "brittany": ["Nantes", "Saint-Malo", "Brest"],
    "normandy": ["Le Havre", "Cherbourg", "Dieppe"],
    "provence": ["Marseille", "Toulon"],
    "holland": ["Amsterdam", "Rotterdam"],
    "andalusia": ["Cádiz", "Seville", "Málaga", "Gibraltar"],
    "portugal": ["Lisbon", "Porto"],
    "murcia": ["Cartagena"],
    "guangdong_canton": ["Canton", "Macau"],
    "fujian_south_coast": ["Amoy", "Fuzhou", "Quanzhou"],
    "western_japan_kansai": ["Osaka", "Sakai", "Hyogo"],
    "kyushu": ["Nagasaki", "Kagoshima", "Hakata"],
    "kingdom_of_naples": ["Naples", "Bari", "Taranto"],
    "sweden": ["Stockholm", "Gothenburg", "Karlskrona"],
    "denmark": ["Copenhagen", "Aalborg"],
    "ne_brazil_bahia_pernambuco": ["Salvador", "Recife", "São Luís"],
    "cuba": ["Havana", "Santiago de Cuba"],
    "new_england": ["Boston", "Salem", "Newport"],
    "virginia_maryland": ["Jamestown", "Norfolk", "Annapolis"],
    "rumelia_thrace": ["Constantinople", "Gallipoli", "Varna"],
    "java_dutch_voc": ["Batavia", "Semarang", "Surabaya"],
    "gujarat": ["Surat", "Cambay", "Bharuch"],
    "malabar_coast": ["Calicut", "Cochin", "Cannanore"],
    "coromandel_coast": ["Madras", "Pondicherry", "Pulicat"],
    "ceylon": ["Colombo", "Galle", "Jaffna"],
})

RES_RE = re.compile(r'\[\[provinces\.resources\]\]\ngood = "(\w+)"\noutput = (\d)\n?')


def short_name(province_name: str) -> str:
    """'Kilwa / Southern Swahili' → 'Kilwa'; 'NE Brazil (Bahia…)' → 'NE Brazil'."""
    name = re.sub(r"\s*\(.*\)", "", province_name)
    return re.split(r"\s*[/&]\s*", name)[0].strip()


def filler_names(province_name: str, terrain: str, coastal: bool, count: int) -> list[str]:
    base = short_name(province_name)
    pool = []
    if coastal:
        pool.append(f"{base} Fisheries")
    if terrain in ("mountains", "hills"):
        pool.append(f"{base} Hill Country")
    if terrain == "forest":
        pool.append(f"{base} Forests")
    pool += [f"{base} Farmland", f"{base} Pastures", f"{base} Backcountry"]
    # Dedup while preserving order.
    seen, out = set(), []
    for n in pool:
        if n not in seen:
            seen.add(n)
            out.append(n)
    return out[:count]


def build_towns_text(names, resources, target, port_names, shipyard):
    """Emit town blocks: productions fill non-shipyard towns in order."""
    lines = []
    res = list(resources)
    for i in range(target):
        name = names[i]
        lines.append("[[provinces.towns]]")
        lines.append(f'name = "{name}"')
        if name == shipyard:
            lines.append("port = true")
            lines.append('kind = "shipyard"')
        else:
            if res:
                good, output = res.pop(0)
                lines.append(f'good = "{good}"')
                lines.append(f"output = {output}")
            if name in port_names:
                lines.append("port = true")
        lines.append("")
    assert not res, f"productions left unassigned: {res}"
    return "\n".join(lines)


def main() -> None:
    root = Path(__file__).resolve().parent.parent
    seen = set()
    total_towns = 0
    total_undeveloped = 0

    for path in sorted((root / "data" / "provinces").glob("*.toml")):
        text = path.read_text(encoding="utf-8")
        blocks = text.split("[[provinces]]")
        out = [blocks[0]]
        for b in blocks[1:]:
            pid = re.search(r'^id = "([^"]+)"', b, re.M).group(1)
            pname = re.search(r'^name = "([^"]+)"', b, re.M).group(1)
            pop_raw = int(re.search(r"^population = (\d+)", b, re.M).group(1))
            terrain = re.search(r'^terrain = "([^"]+)"', b, re.M).group(1)
            has_port = 'has_port = true' in b
            coastal = 'has_coastline = true' in b
            resources = RES_RE.findall(b)
            names = list(TOWNS.get(pid) or []) + list(EXTEND.get(pid, []))
            assert names, f"no towns curated for {pid}"
            seen.add(pid)

            # Convert tier populations (1-5) to real thousands; leave already
            # converted values untouched so the script is re-runnable.
            pop_k = convert_population(pid, pop_raw) if pop_raw <= 5 else pop_raw
            b = re.sub(r"^population = \d+$", f"population = {pop_k}", b, count=1, flags=re.M)

            shipyard = SHIPYARDS.get(pid)
            n_developed = len(resources) + (1 if shipyard else 0)

            # Town count: 4 minimum everywhere, up to 10 for the great
            # provinces, never fewer than the towns already working.
            index = population_index(pop_k)
            target = max(n_developed, min(round(index) + 2, 10), 4)
            target = min(target, 10)
            if len(names) < target:
                names += filler_names(pname, terrain, coastal, target - len(names))
            assert len(names) >= target, f"{pid}: still short of names"

            # Ports: curated list, else the capital of any has_port province.
            port_names = PORTS.get(pid) or ([names[0]] if has_port else [])
            if isinstance(port_names, str):
                port_names = [port_names]
            for port in port_names:
                assert port in names, f"{pid}: port town {port!r} not in town list"
            if shipyard:
                assert shipyard in names, f"{pid}: shipyard {shipyard!r} not in town list"

            # The principal port must be developed at start whenever the
            # province has 2+ productions (trade topology depends on it).
            main_port = next((p for p in port_names if p != shipyard), None)
            if main_port is not None and len(resources) >= 2:
                idx = names.index(main_port)
                non_shipyard_prefix = [n for n in names[: len(resources)] if n != shipyard]
                if main_port not in non_shipyard_prefix:
                    names.insert(1, names.pop(idx))
            # Shipyard towns must sit inside the emitted range.
            if shipyard:
                idx = names.index(shipyard)
                if idx >= target:
                    names.insert(min(2, target - 1), names.pop(idx))

            towns_text = build_towns_text(names, resources, target, set(port_names), shipyard)
            total_towns += target
            total_undeveloped += target - n_developed

            # Strip old resources blocks, then insert towns before the first
            # emerging_nations block (or at the end of the province block).
            b = RES_RE.sub("", b)
            marker = "[[provinces.emerging_nations]]"
            if marker in b:
                b = b.replace(marker, towns_text + marker, 1)
            else:
                b = b.rstrip() + "\n\n" + towns_text
            out.append(b)
        path.write_text("[[provinces]]".join(out), encoding="utf-8")

    unused = set(TOWNS) - seen
    assert not unused, f"curated towns for unknown provinces: {unused}"
    print(f"Seeded {total_towns} towns ({total_undeveloped} undeveloped) across {len(seen)} provinces.")


if __name__ == "__main__":
    main()
