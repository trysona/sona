#!/usr/bin/env python3
"""Fabrique app/data/cities_100k.csv à partir de GeoNames (CC BY 4.0).

    curl -O https://download.geonames.org/export/dump/cities15000.zip
    python scripts/build_cities.py cities15000.zip

Colonnes : name, country (ISO), lat, lon, country_name (en français). Villes de plus de 100 000 habitants.
"""

from __future__ import annotations

import csv
import re
import sys
import zipfile
from pathlib import Path

OUT = Path(__file__).resolve().parent.parent / "app" / "data" / "cities_100k.csv"

COUNTRIES = dict(pair.split(":", 1) for pair in """
AE:Émirats arabes unis|AF:Afghanistan|AL:Albanie|AM:Arménie|AO:Angola|AR:Argentine|AT:Autriche|AU:Australie|AW:Aruba|AZ:Azerbaïdjan
BA:Bosnie-Herzégovine|BB:Barbade|BD:Bangladesh|BE:Belgique|BF:Burkina Faso|BG:Bulgarie|BH:Bahreïn|BI:Burundi|BJ:Bénin|BN:Brunei
BO:Bolivie|BR:Brésil|BS:Bahamas|BT:Bhoutan|BW:Botswana|BY:Biélorussie|BZ:Belize|CA:Canada|CD:République démocratique du Congo
CF:République centrafricaine|CG:Congo|CH:Suisse|CI:Côte d’Ivoire|CL:Chili|CM:Cameroun|CN:Chine|CO:Colombie|CR:Costa Rica|CU:Cuba
CV:Cap-Vert|CW:Curaçao|CY:Chypre|CZ:Tchéquie|DE:Allemagne|DJ:Djibouti|DK:Danemark|DO:République dominicaine|DZ:Algérie|EC:Équateur
EE:Estonie|EG:Égypte|EH:Sahara occidental|ER:Érythrée|ES:Espagne|ET:Éthiopie|FI:Finlande|FJ:Fidji|FR:France|GA:Gabon|GB:Royaume-Uni
GE:Géorgie|GF:Guyane|GH:Ghana|GM:Gambie|GN:Guinée|GP:Guadeloupe|GQ:Guinée équatoriale|GR:Grèce|GT:Guatemala|GW:Guinée-Bissau
GY:Guyana|HK:Hong Kong|HN:Honduras|HR:Croatie|HT:Haïti|HU:Hongrie|ID:Indonésie|IE:Irlande|IL:Israël|IN:Inde|IQ:Irak|IR:Iran
IS:Islande|IT:Italie|JM:Jamaïque|JO:Jordanie|JP:Japon|KE:Kenya|KG:Kirghizistan|KH:Cambodge|KM:Comores|KP:Corée du Nord
KR:Corée du Sud|KW:Koweït|KZ:Kazakhstan|LA:Laos|LB:Liban|LC:Sainte-Lucie|LK:Sri Lanka|LR:Liberia|LS:Lesotho|LT:Lituanie
LU:Luxembourg|LV:Lettonie|LY:Libye|MA:Maroc|MC:Monaco|MD:Moldavie|ME:Monténégro|MG:Madagascar|MK:Macédoine du Nord|ML:Mali
MM:Birmanie|MN:Mongolie|MO:Macao|MQ:Martinique|MR:Mauritanie|MT:Malte|MU:Maurice|MV:Maldives|MW:Malawi|MX:Mexique|MY:Malaisie
MZ:Mozambique|NA:Namibie|NC:Nouvelle-Calédonie|NE:Niger|NG:Nigeria|NI:Nicaragua|NL:Pays-Bas|NO:Norvège|NP:Népal|NZ:Nouvelle-Zélande
OM:Oman|PA:Panama|PE:Pérou|PF:Polynésie française|PG:Papouasie-Nouvelle-Guinée|PH:Philippines|PK:Pakistan|PL:Pologne|PR:Porto Rico
PS:Palestine|PT:Portugal|PY:Paraguay|QA:Qatar|RE:La Réunion|RO:Roumanie|RS:Serbie|RU:Russie|RW:Rwanda|SA:Arabie saoudite
SB:Îles Salomon|SD:Soudan|SE:Suède|SG:Singapour|SI:Slovénie|SK:Slovaquie|SL:Sierra Leone|SN:Sénégal|SO:Somalie|SR:Suriname
SS:Soudan du Sud|SV:Salvador|SY:Syrie|SZ:Eswatini|TD:Tchad|TG:Togo|TH:Thaïlande|TJ:Tadjikistan|TL:Timor oriental|TM:Turkménistan
TN:Tunisie|TR:Turquie|TT:Trinité-et-Tobago|TW:Taïwan|TZ:Tanzanie|UA:Ukraine|UG:Ouganda|US:États-Unis|UY:Uruguay|UZ:Ouzbékistan
VE:Venezuela|VN:Viêt Nam|VU:Vanuatu|WS:Samoa|XK:Kosovo|YE:Yémen|YT:Mayotte|ZA:Afrique du Sud|ZM:Zambie|ZW:Zimbabwe
""".replace("\n", "|").split("|") if pair)

# Noms français des villes que GeoNames donne autrement.
CITY_NAMES = {"Brussels": "Bruxelles", "London": "Londres", "Geneve": "Genève", "Genève": "Genève", "Antwerpen": "Anvers",
              "Barcelona": "Barcelone", "Lisbon": "Lisbonne", "Vienna": "Vienne", "Warsaw": "Varsovie", "Algiers": "Alger",
              "Tunis": "Tunis", "Marrakesh": "Marrakech", "Fès": "Fès", "Tangier": "Tanger", "Cairo": "Le Caire", "Beijing": "Pékin",
              "Moscow": "Moscou", "Athens": "Athènes", "Rome": "Rome", "Milan": "Milan", "Naples": "Naples", "Copenhagen": "Copenhague"}


def main(archive: str) -> None:
    with zipfile.ZipFile(archive) as z:
        lines = z.read("cities15000.txt").decode("utf-8").splitlines()
    rows, missing = [], set()
    for line in lines:
        f = line.split("\t")
        # f[7] : code du lieu (PPLX = quartier d'une ville, écarté) ; f[14] : population.
        if len(f) < 15 or f[7] == "PPLX" or int(f[14] or 0) <= 100_000 or re.match(r"(Paris|Lyon|Marseille) \d", f[1]):
            continue
        code = f[8]
        if code not in COUNTRIES:
            missing.add(code)
            continue
        rows.append((CITY_NAMES.get(f[1], f[1]), code, f"{float(f[4]):.2f}", f"{float(f[5]):.2f}", COUNTRIES[code]))
    rows.sort(key=lambda r: (r[1], r[0], r[2]))
    OUT.parent.mkdir(parents=True, exist_ok=True)
    with OUT.open("w", encoding="utf-8", newline="\n") as out:
        writer = csv.writer(out, lineterminator="\n")
        writer.writerow(("name", "country", "lat", "lon", "country_name"))
        writer.writerows(rows)
    print(f"{len(rows)} villes -> {OUT}" + (f" (pays sans nom : {sorted(missing)})" if missing else ""))


if __name__ == "__main__":
    main(sys.argv[1])
