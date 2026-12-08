# Sonadump

Le récap de l'année de Sona, en story : noir, blanc, argent. Première édition : **Sonadump26**.

## Le principe

C'est le récap `year` existant (`GET /stats/recap?period=year`), enrichi d'un bloc `sonadump` quand la
période est l'année de l'édition. Les récaps de la semaine et du mois ne changent pas.

Écrans, dans l'ordre : intro, minutes (échelle de paliers), artiste n°1, top 5 titres, heure d'écoute,
série de jours (sautée sous 3 jours), « pionnier » (ou découvertes), sosie musical, Sonotype, un titre par
mois, place parmi les amis, carte à partager. Un écran sans donnée est sauté.

## Quand il s'ouvre

| Réglage | Effet |
|---|---|
| `SONADUMP_OPEN_FROM` (`.env` du serveur) | Date d'ouverture, `AAAA-MM-JJ`. Défaut : `2026-12-01`. |
| Compte administrateur | Voit le Sonadump avant la date. |
| Année suivante | L'édition passée reste consultable. |

`GET /stats/sonadump` répond `{available, name, year, offset}` : les clients affichent la grande carte dans
les Stats seulement si `available` est vrai.

## Champs ajoutés au récap

```jsonc
"sonadump": {
  "name": "Sonadump26", "year": 2026,
  "minutes_ladder": [{ "minutes": 1000, "duration": {"days": 0, "hours": 16, "minutes": 40},
                       "label": "16 h 40", "phrase": "…", "intensity": 0.14 }],
  "minutes_per_day": 141,
  "listeners_percentile": 92,        // null sous 10 comptes actifs
  "daily_minutes": [{ "date": "2026-01-01", "minutes": 120 }],
  "streak": { "days": 12, "start": "2026-03-01", "end": "2026-03-12" },
  "hour_histogram": [/* 24 valeurs, en minutes */],
  "top_hour": 0,
  "longest_session": { "minutes": 564, "date": "2026-07-14" },
  "discovered_count": 41,
  "pioneer": { "artist": "…", "rank": 1, "listeners_now": 13, "first_play": "…" },  // ou null
  "pioneer_percentile": null,        // seulement à partir de 20 auditeurs
  "monthly_tracks": [{ "month": 1, "title": "…", "artist": "…", "cover_url": null, "plays": 80 }],
  "sonotype": { "name": "L'Obsessionnel", "description": "…", "traits": {}, "tags": ["Nocturne"] },
  "sosie": { "percent": 87, "shared_artists": ["…"], "country": "FR", "area": "Près de Lyon, France",
             "can_say_hello": true, "state": "none" },
  "sosie_status": "ready",           // unavailable | disabled | not_enough_people | computing | no_match | ready
  "sosie_message": null
}
```

Règles : « pionnier » exige au moins 5 auditeurs et un rang qui reste vrai (1er, ou dans le premier
quart). Le calcul est dans `app/services/sonadump.py`, son miroir Rust dans `rust/src/sonadump.rs` (même
résultat, vérifié par `rust/tests/fixtures/sonadump_cases.json`).

## Sosie musical et vie privée

- **Désactivé par défaut** (`sosie_enabled`). Seuls les comptes qui l'ont activé sont comparés.
- Il faut au moins 20 comptes participants, 8 artistes en commun et 50 écoutes.
- On ne montre jamais d'adresse ni de coordonnées. La zone (`sosie_show_location`) est la grande ville la
  plus proche, ou seulement le pays (peu de points, ou ville à plus de 150 km) ; rien sous 5 écoutes
  géolocalisées ou au-delà de 300 km.
- Aucun pseudo avant acceptation : « Lui dire coucou » (`POST /stats/sosie/hello`) crée une demande d'ami
  **anonyme** (migration `supabase/migrations/20261208000100_sosie.sql`). Blocages, refus récents, réglage
  « qui peut me demander » et limites d'envoi s'appliquent.
- La carte à partager ne contient ni le nom ni la zone du sosie.
- Couper l'option efface les correspondances. Supprimer ses données aussi.
- Le calcul tourne en tâche de fond côté Python ; le serveur Rust lit le résultat et revérifie les règles.

La liste des villes (`app/data/cities_100k.csv`) vient de GeoNames (CC BY 4.0, voir `NOTICE`) et se
régénère avec `scripts/build_cities.py`.

## Voir la story sans attendre décembre

```
python scripts/seed_sonadump_demo.py --db demo.db --json demo.json
```

Données fictives (48 213 minutes pile). Le script refuse d'écrire dans une base existante. Dans la console
du site : `openSonadump(<contenu de demo.json>)`.

## Ajouter l'édition 2027

1. `app/services/sonadump.py` et `rust/src/sonadump.rs` : `RECAP_EDITION` (nom, année).
2. `web/sonadump.js` : une entrée dans `RECAP_THEMES`.
3. `ios/…/SonadumpView.swift` : un cas dans `SonadumpTheme.theme(for:)`.
4. `SONADUMP_OPEN_FROM` : la nouvelle date d'ouverture.

## Mise en service

1. Appliquer la migration Supabase `20261208000100_sosie.sql` et redéployer `sona-accounts`.
2. Redéployer le serveur et le site (fusion sur `master`).
3. Facultatif : `SONADUMP_OPEN_FROM` dans le `.env` du serveur.

Sans l'étape 1, tout fonctionne sauf « Lui dire coucou ».
