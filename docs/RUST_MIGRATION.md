# Réécriture de Sona en Rust

Code dans `rust/` (une seule crate `sona`), branche `feat/rust-rewrite`.

## Méthode : étrangleur, API identique

Rust se place **devant** le Python et sert les routes déjà portées ; tout le
reste est relayé tel quel à l'API Python (`rust/src/proxy.rs`, flux complet,
`Range` et redirections intacts). Les 4 clients (iOS, desktop, Android TV, web)
ne voient aucune différence : mêmes routes, même JSON, même base `sona.db`.

```
clients ──► Rust :8000 ──► route portée ? ──oui──► réponse Rust
                              └──non──► Python :8001
```

Règles :

- **Le schéma reste au Python** (`app/db/database.py`) jusqu'à la bascule
  finale ; Rust ouvre la base sans la migrer. Aucun `PRAGMA journal_mode`.
- **Chaque route portée = un test de parité** : mêmes requêtes sur Python et
  Rust, réponses comparées (voir le test `auth_me_*` de `rust/src/app.rs`).
- **État en mémoire = piège.** Deux processus ne partagent pas la mémoire
  Python : `presence`, `stream_health`, `party`, `connect`, `tv_cast`, la file
  karaoké, les verrous de préparation. Les routes qui touchent le même état
  se portent **ensemble** (voir groupes ci-dessous), jamais une par une.
- Libs sans équivalent : `yt-dlp` et `ffmpeg` en sous-processus ; `ytmusicapi`
  et la signature Shazam réécrites en Rust ; `edge-tts` → crate ; ONNX → `ort`.

## Phases

| # | Contenu | État |
|---|---------|------|
| 0 | Config (mêmes variables d'env), base partagée, auth (`API_TOKEN` + sessions), `/auth/me`, proxy de repli | **fait** |
| 1 | Routes qui ne lisent que la base. **Portées** : `/auth/me` (GET), `/auth/config`, `/auth/lastfm/callback`, `/auth/logout`, `/admin/accounts` (GET + décisions), `/settings`, `/history`, `GET /library/{kind}`, `/me/public-link`, `/p/{token}`, `/me/playlists` (liste, création, lecture, modification, suppression, pistes, ordre). **Reportées, avec leur groupe** : `/friends` et `/p/{token}/now` (lisent `presence` → phase 4) ; `/me/shares`, `/shares/{token}`, `/s/{token}` (fournisseurs + cache mémoire vidé à la révocation → phase 2) ; `POST /auth/lastfm[/token]` (client Last.fm → phase 2) ; `PUT /auth/me` (efface `presence` → phase 4) ; `POST/DELETE /library` (fournisseurs + Last.fm → phase 2) ; import de playlists et son rapport (→ phase 5) | **fait** |
| 2 | Fournisseurs HTTP à API stable : Deezer, iTunes, Spotify (sans API), MusicBrainz, Last.fm (connexion, ♥). **Fait** : catalogue, recherche, suggestions, résolution de liens, crédits, albums d'un artiste, radios, moments, favoris, playlists, partages (gestion), paroles (cache). **Différé, avec la phase qui en dépend** : page publique `/s/{token}` + extraits (le choix d'un extrait réutilise les comparaisons du résolveur → phase 3), SoundCloud et YouTube (scraping, `client_id` changeant → phases 3 et 5), fournisseurs de paroles (course entre sources non déterministe → tests sur faux fournisseurs), `/home` et `/extras` (stats d'écoute + hasard → phase 4), `/djradio` (hasard) | **fait** |
| 3 | **Groupe lecture** : résolveur, `yt-dlp`, `ytmusicapi`, `/stream`, caches, coffre Drivecord, `/analysis`, `stream_health` + `/health` + `/diagnose`, `youtube_session` | |
| 4a | **Écoutes et présence** (`presence.rs`, `stats.rs`, `artist_photos.rs`, `routes/{plays,friends}.rs`) : `POST /plays`, `POST/DELETE /plays/now`, `GET /plays/recent`, `/stats/live`, `/stats`, `GET /friends`, `/friends/{id}`, `/p/{token}/now`, `PUT /auth/me` (la présence en mémoire est lue par toutes ces routes). Parité réelle : 94 requêtes, **0 écart** | **fait** |
| 4b | **Fait** : `device_login`, `connect`, `party` (état en mémoire, parité réelle). **Reporté en phase 5** (sans état mémoire à partager, donc sans risque de cohabitation) : `tv` (protocole Lounge de YouTube, vérifiable seulement sur une vraie TV), `/home`, `/extras`, `/stats/recap`, `/friends/{id}/blend` (lisent `plays` et appellent des fournisseurs) | **fait** |
| 5 | Exclus, bibliothèque locale, import de playlists, bio, radios, sorties : **faits** (voir les sections « Phase 5 » plus bas). **Reste** : karaoké (`ort`), `/recognize`, `tv`, admin YouTube/yt-dlp, page `/s/{token}`, tâches de nuit : voir « Point de situation » | **en cours** |
| 6 | Bot Telegram (`teloxide`) : 12 modules + 16 handlers, mêmes écrans/callbacks (`docs/UX_FLOW.md`) | **annulée** : bot fermé |
| 7 | Bascule en deux temps (`docs/BASCULE_RUST.md`) : **7a** Rust devant, Python en sidecar sur 8001 (scripts `deploy/rust.sh`, job CI `rust`, `deploy.sh` : **prêt, pas lancé**) ; **7b** retrait du Python (Rust propriétaire du schéma et des tâches de fond) après le reste de la phase 5 | **7a préparée** |

## Point de situation (24/11/2026)

Le bot Telegram est fermé : la phase 6 est annulée (code retiré, `run.py` et `app/bot/*` supprimés sauf `lookup.py` et `deps.py`, `aiogram` retiré).
L'API Python fait maintenant elle-même les sauvegardes et la vérification de la session YouTube.

**151 des 166 routes de l'API sont servies par Rust (15 restantes : karaoké 6, TV 6, `/recognize`, `/web` 2)** (compté sur l'application FastAPI : 170 entrées dont 4 de documentation). Les autres :

| Groupe | Routes | Python à remplacer | État mémoire / dépendances | Taille | Ordre proposé |
|--------|--------|--------------------|----------------------------|--------|---------------|
| Instrumentale | `GET /instrumental/{source}/{id}` | — | **PORTÉE** (`routes/instrumental.rs`) | — | fait |
| Page publique de partage | — | — | **PORTÉE** (`routes/share_page.rs`) | — | fait |
| Paroles (fournisseurs) | — | — | **PORTÉES** (`lyrics/`, `routes/lyrics.rs`) | — | fait |
| Admin YouTube / yt-dlp | — | — | **PORTÉ** (`routes/admin_youtube.rs`, `youtube_session.rs`) ; la mise à jour de yt-dlp lance encore le programme Python | — | fait (reste : mise à jour sans Python en 7b) |
| Imports Last.fm | — | — | **PORTÉS** (`routes/lastfm_import.rs`) : vérifiés contre un faux serveur seulement (pas de clé API en local) | — | fait |
| `/dj/intro` | — | — | **PORTÉE** (`routes/dj.rs`) : même texte que Python (300 tirages vérifiés) ; la voix passe par le programme `edge-tts` (celui du venv, ou `EDGE_TTS_PATH`) : en 7b, le garder installé | — | fait |
| `/recognize` | 1 | `services/recognize.py` (69 l.) + `shazamio` | empreinte audio Shazam (FFT, pics, signature) à réécrire ou à reprendre d'une crate | **M-L** | 7 |
| TV / PS5 | 6 (`/tv/*`) | `services/tv_cast.py` (346 l.) | protocole Lounge de YouTube ; écrans associés en mémoire ; **vérifiable seulement sur une vraie TV** | **M**, non testable ici | 8 |
| Karaoké | 6 (`/karaoke/*`, `/stream/.../karaoke/{stem}`) | `services/karaoke.py` (640 l.) + `separation.py` (247 l.) | séparation MDX-Net ONNX (STFT numpy → `ort` + FFT en Rust, modèles dans `data/models`), file et tâche de nuit en mémoire ; tests numériques par tolérance | **L** | 9 |
| Site statique | `GET /web`, `GET /web/{chemin}` | `app/api/main.py` (sert `web/`) | **hors périmètre : le site est géré à part** ; Rust le relaie à Python tant qu'il n'est pas servi autrement | — | — |

Cas relayés **à l'intérieur de routes déjà portées** (à porter avec le groupe de leur source, sinon Python reste indispensable) :

- catalogue (`/tracks`, `/albums`, `/artists`, `/playlists`, radios, crédits…) pour les sources `youtube` et `soundcloud` (yt-dlp / ytmusicapi), et pour Spotify **avec** identifiants d'API ;
- `/search` côté YouTube, `/resolve` pour les liens YouTube sans yt-dlp ; `POST/DELETE /library`, partages et `/stream` pour ces mêmes sources ;
- resynchronisation quotidienne (les liens courts sont suivis par Rust) (« coller un lien » est porté).

Tâches de fond qui n'existent que côté Python : sauvegardes quotidiennes (`services/backup.py`, 163 l., portage simple avec `VACUUM INTO`),
vérification de la session YouTube (`youtube_session.py`), resynchronisation quotidienne des playlists, karaoké de nuit, rattrapage du coffre
(Rust en a un, éteint), cron yt-dlp, `playlists_fail_interrupted_imports` au démarrage, **schéma et migrations de la base** (`app/db/database.py`).

Dépendances Python à faire disparaître pour retirer le venv : `fastapi`, `uvicorn`, `aiosqlite`, `httpx`, `ytmusicapi`, `mutagen`, `edge-tts`,
`shazamio`, `numpy`, `onnxruntime`, `yt-dlp` (à installer comme binaire autonome : Rust l'appelle déjà en sous-processus) — plus `deno` pour yt-dlp.

**Retirer Python (7b) suppose donc** : les 9 groupes ci-dessus, les sources `youtube` / `soundcloud` du catalogue, l'import Apple / YouTube,
les 6 tâches de fond, et le schéma. Ordre proposé : instrumentale → paroles → page de partage → admin YouTube/yt-dlp + sauvegardes + session YouTube
→ sources YouTube/SoundCloud du catalogue et imports → `/recognize` → TV → karaoké → schéma et migrations.
Chaque étape garde la méthode : état à un seul propriétaire, parité contre Python (ou faux serveur quand le service externe n'est pas joignable).

**Inconnues à trancher** : garder Python en sidecar de façon permanente pour les 3 groupes les plus coûteux et les moins utilisés (karaoké, TV, Shazam) plutôt que
de les porter ? Cela revient à rester en 7a pour eux (Rust devant, un petit Python derrière) — à décider avec l'usage réel de ces fonctions.

Vérification Linux : la compilation release et les 62 tests passent sous Ubuntu x86_64 (WSL) ; un serveur `ubuntu-latest` est prévu en CI (`.github/workflows/tests.yml`, job `rust`).

## Rattrapage de `master` v3 (fusionné le 29/11) et suite

Toutes les routes de l'API sont portées en Rust.

Portés après la v3 : comptes Sona et amis, chiffrement Discord, Écoute ensemble, Connect et connexion d'appareil, « Mes fichiers »,
routes internes du service de comptes, rattachement d'un ancien compte, fiches album et albums annoncés, pochettes animées, radios,
analyse audio (identique à Python sur 8 titres réels), TV / PS5 (faux serveur seulement), karaoké, reconnaissance et covers de radios.

- **Karaoké** : ONNX Runtime (crate `ort`, chargé à l'exécution depuis le `.venv` ou `ORT_DYLIB_PATH`), séparation dans un processus `sona separate` en
  priorité basse. Sorties identiques à Python sur un extrait réel, mêmes états et durées de bout en bout. Modèles dans `data/models`.
- **Reconnaissance** : empreinte reprise de SongRec (GPL-3.0+), d'où `rust/LICENSE` (AGPL-3.0+) et `rust/NOTICE`. 7 titres sur 7
  reconnus en direct.

- **Covers de radios** : U²-Net dans un processus `sona mask`, images par ffmpeg (`libwebp` requis). Même détourage à l'œil.

Reste la phase 7b (retirer Python : schéma et tâches de fond propres à Rust, mise à jour de yt-dlp, fichiers statiques).

Avant la phase 7a, à vérifier contre le vrai service : comptes Sona, amis, scrobbling, fichiers chiffrés avec la vraie `STORAGE_KEY`.
Sur le VPS : le karaoké et les covers utilisent l'`onnxruntime` du `.venv` (à garder, ou à remplacer par une bibliothèque officielle
quand Python partira) ; le premier karaoké télécharge les modèles. La bibliothèque liée d'`ort` n'est pas utilisée : elle exige
glibc 2.38 (Ubuntu 24.04).

## Lancer en local

```powershell
# Python sur :8001 (comme en prod après bascule), Rust en façade sur :8100
$env:API_PORT=8001; .venv\Scripts\python run_api.py
cd rust; $env:API_PORT=8100; $env:PY_UPSTREAM="http://127.0.0.1:8001"; cargo run
cargo test
```

## Déploiement de la phase 0 (VPS, plus tard)

1. Python passe sur `API_PORT=8001` (PM2 `sona-api`).
2. Binaire Rust (`cargo build --release`, cible `aarch64-unknown-linux-gnu`)
   sous PM2 `sona-rs` sur `API_PORT=8000`, `PY_UPSTREAM=http://127.0.0.1:8001`.
3. Retour arrière : remettre `sona-api` sur 8000 et arrêter `sona-rs`.

## Pièges rencontrés

- **405 au lieu du relais** : une route native `GET` répondait 405 au `POST` du
  même chemin. `method_not_allowed_fallback(proxy::fallback)` dans `app.rs`
  règle ça pour toutes les routes.
- **422 FastAPI** : `int_param` (routes/mod.rs) reproduit les erreurs de
  `Query(ge=, le=)` ; garder ce helper pour toute nouvelle pagination.
- **Ordre des clés JSON** : pydantic suit l'ordre des champs, `serde_json::json!`
  trie alphabétiquement → utiliser des structs `Serialize`, pas `json!`, pour
  les réponses.
- **sqlx 0.9** : le SQL formaté dynamiquement exige `AssertSqlSafe` (seulement
  pour des noms de colonnes écrits dans le code, jamais venus de la requête).
- **Ordre des clés, bis** : la feature `preserve_order` de `serde_json` est
  activée, `json!` garde donc l'ordre d'écriture (indispensable aux 422).
- **Encodage d'URL** : httpx écrit `%20` pour une espace, la crate `url` écrit
  `+` → `url_encode` (routes/mod.rs) reproduit `quote(s, safe="")` de Python.
- **Corps invalides** (`ApiJson`) : corps vide → 422 `missing` ; UTF-8 invalide
  → 400 ; JSON cassé → 422 `json_invalid` ; champ manquant → 422 avec le chemin
  complet (`tracks.0.source_id`). Écarts connus : le texte d'erreur de serde
  n'est pas celui de Python, et une seule erreur est rapportée là où pydantic
  les liste toutes.

## Vérifier la parité

Deux bases identiques (copie de `data/sona.db` + jeu d'essai), le Python seul
sur l'une, Rust + son Python sur l'autre, le même scénario `curl` rejoué sur
les deux, réponses normalisées (dates et jetons masqués) puis `diff`.
Phase 1 : 231 lignes comparées, 4 différences, toutes dans le texte d'erreurs
de corps invalides (voir ci-dessus).

Phase 2, tranche Deezer : 13 requêtes comparées contre le vrai Deezer
(titre ×2, albums, playlist, artistes, populaires, similaires, erreurs 502,
historique, 401) : réponses identiques. Écart connu : le texte d'une erreur
réseau (`httpx` vs `reqwest`) diffère ; `casefold()` de Python est approché
par `to_lowercase()` (clé d'artiste : seul `ß`-like pourrait différer).

### Phase 2, tranche recherche

Portés : `GET /search`, `/search/artists`, `/search/albums`, `/search/suggest`
(`rust/src/search.rs`, `routes/search.rs`). `SequenceMatcher.ratio()` de Python est
réimplémenté à l'identique (plus long bloc commun, premier à égalité) et vérifié
sur des valeurs lues dans Python.

**`query_id`** : chaque processus connaît les siens. Rust sert la cascade Deezer →
artiste Deezer ; dès qu'il faudrait iTunes ou YouTube Music (zéro résultat, panne),
la requête part chez Python avec le texte de la recherche (un `query_id` seul ne lui
apprend rien). Un `query_id` inconnu de Rust part tel quel chez Python. Conséquence :
les pages suivantes d'une recherche servie par Python restent chez Python.
`/search/artists` sans résultat Deezer part aussi chez Python (repli YouTube Music).

Parité réelle (108 lignes, vrai Deezer, pagination comprise) : 1 écart, le nombre de
fans qui bouge entre deux appels. La voie « artiste Deezer » (`deezer_artist`) est
couverte par un test sur faux Deezer, pas par la comparaison réelle (Deezer a trouvé
seul tous les titres des recherches du scénario).

### Phase 2, tranche paroles (cache seulement)

`GET /lyrics` est servi en Rust **quand l'entrée de `lyrics_cache` est valable** (paroles,
ou absence connue → 404) ; la clé (`cache_key` : `clean_title`, `main_artist`, casefold NFKD)
est identique à Python, vérifiée sur 5 cas lus dans Python. Part chez Python : pas
d'entrée, entrée périmée (il sert l'ancienne et en cherche de meilleures en fond),
`refresh=true`, `POST /lyrics/prefetch`.

**Pas porté, volontairement** : les fournisseurs (LRCLIB, NetEase, Musixmatch, Genius) et
`LyricsService` (course entre sources avec délais de grâce, recherche d'amélioration en
arrière-plan, dédoublonnage des demandes simultanées, détection de langue). C'est une
machine d'état concurrente dont la sortie dépend des temps de réponse de services externes
(LRCLIB a déjà été saturé) : une comparaison octet par octet n'y a pas de sens, il faudra
la remplacer par des tests sur faux fournisseurs. À faire avec les autres fournisseurs.

Parité : 17 requêtes sur des caches écrits par Python (mot par mot, ligne par ligne,
approximatif, brut, instrumental, mixte, absence, périmé, 422, 401) : identiques.

### Phase 2, tranche Apple/iTunes

Client iTunes (`rust/src/apple.rs`) : `/tracks`, `/albums`, `/artists` (+ `top-tracks`, `related` = liste vide) pour `source=apple`, et iTunes dans la cascade de `/search` (Deezer, artiste Deezer, iTunes ; YouTube chez Python). Cache de fiches factorisé (`cache.rs`). Parité contre le vrai iTunes : 12 requêtes, 1 écart (texte d'une erreur HTTP, httpx vs reqwest). Restent à Python : pages de playlists Apple (phase 5), `/artists/apple/*/radio` (mélange au hasard), albums d'un artiste.

### Phase 2, tranche Spotify (sans API)

Spotify n'est servi en Rust que **sans identifiants** (`SPOTIFY_CLIENT_ID`/`SECRET` absents ou vides) : titre par oEmbed + balises d'aperçu de la page publique ; albums, artistes, populaires, radio = 502 « Identifiants de l'API Spotify absents » ; proches = `[]`. Avec des identifiants, tout Spotify part chez Python (jeton, refus, délai d'une heure non portés). Piege : le `.env` local contient des identifiants, une comparaison de parité doit les vider (`SPOTIFY_CLIENT_ID= SPOTIFY_CLIENT_SECRET=`) sinon Rust relaie tout et la parité ne prouve rien. `rust/src/http.rs` reproduit le message de `raise_for_status` d'httpx : Deezer, Apple et Spotify sont identiques à Python, erreurs HTTP comprises (Apple 12 requêtes, Spotify 10, vrais services).

### Phase 2, tranche connexion Last.fm

`POST /auth/lastfm/token` et `POST /auth/lastfm` (`rust/src/lastfm.rs`) : jeton, session signée
(MD5 vérifié contre `sign` de Python), profil, création du compte en attente (admin si le
pseudo est dans `ADMIN_LASTFM_USERS`, qui reprend alors l'espace de l'ancien jeton unique),
session, notification Telegram aux admins du bot (une seule fois). Testé sur faux Last.fm
(qui rejette une mauvaise signature) et faux Telegram ; **pas de parité réelle** : pas
d'identifiants Last.fm en local. Piège : le `.env` local contient un `BOT_TOKEN` réel, ne
jamais lancer un test qui crée un compte en attente sans le vider (vraie notification).
Restent à Python : scrobbling, ♥, import des titres aimés (phases 4-5).

### Phase 2, tranche albums d'un artiste

`GET /artists/{source}/{id}/albums` et `/albums/{source}/{id}/versions` pour Deezer, Apple (Spotify sans API : 502), avec `album_versions` porté (`rust/src/versions.rs` : tri stable, regroupement des éditions). Parité réelle : 10 requêtes, identiques.

### Phase 2, tranche partages

`GET/POST /me/shares`, `DELETE /me/shares/{token}`, `GET /shares/{token}` (`rust/src/routes/share.rs`) pour
les titres/albums Deezer, Apple, Spotify (sans API) et les playlists ; les autres sources partent chez
Python (le corps est lu puis rejoué). Restent à Python : la page publique `/s/{token}`, ses extraits de
30 s (`/s/{token}/preview/{i}`), limite de débit par adresse. L'adresse du lien se bâtit sur `Host` et
`X-Forwarded-Proto` (non vérifié : un client direct peut choisir le schéma de son propre lien).
Parité réelle (Deezer, iTunes, Spotify) : 28 requêtes, identiques ; seul le texte d'un JSON cassé
différait, corrigé depuis par `python_json_error` (cas courants, positions comprises).

### Phase 2, tranche crédits (MusicBrainz)

`GET /tracks/{source}/{id}/credits` pour Deezer, Apple, Spotify (sans API) : `rust/src/musicbrainz.rs`
(un appel à la fois espacé de 1,1 s, cache LRU de 512, `parse_credits` vérifié contre Python) et
`Deezer::album_meta` (label, genres).

**Bug trouvé dans le Python existant, corrigé des deux côtés** : MusicBrainz refuse désormais
`inc=recordings` sur `/isrc/{isrc}` (400) et rend déjà les enregistrements sans `inc`. Le Python
avalait l'erreur (log debug) : les crédits MusicBrainz étaient vides en production. Correctif d'une
ligne dans `app/providers/musicbrainz.py` (14 tests Python liés passent) et même appel côté Rust, avec
une assertion de test pour qu'il ne revienne pas. Parité réelle : 9 requêtes identiques ; MusicBrainz
limitait mon adresse (503) après mes essais, donc les crédits réels sont à revérifier à froid.

### Phase 2, tranche favoris

`POST /library/{kind}` et `DELETE /library/{kind}/{source}/{source_id}` : titres, albums, artistes Deezer/Apple/Spotify (sans API) ; autres sources relayées (le corps est lu puis rejoué) ; ? / retrait du ? Last.fm en tâche de fond (formulaire signé, vérifié sur faux Last.fm). Parité réelle : 20 requêtes identiques. Crédits MusicBrainz réels revérifiés une fois le service remis (identiques : auteurs-compositeurs et producteurs de Discovery).

Restent dans la phase 2 : `/resolve` + détection de liens, SoundCloud, page publique `/s/{token}` et extraits, fournisseurs de paroles, `/home`, `/browse`, `/djradio`, `/extras`.

## Clients : tout en Rust (décision du 2026-11-23)

Décision de l'utilisateur : **web, desktop Windows, iOS et Android TV seront aussi réécrits en Rust,
interfaces comprises** (le plan initial laissait les clients inchangés). Conséquences :

- Le contrat reste **l'API identique** : les clients actuels (web JS 8 600 lignes, Electron, SwiftUI,
  Java) continuent de marcher pendant toute la migration, et les nouveaux clients Rust s'y branchent
  un par un. C'est donc toujours le serveur d'abord : un client réécrit contre une API qui bouge
  encore serait refait.
- `rust/` deviendra un **workspace** : `sona-core` (modèles `Track`/`Album`/…, client de l'API,
  signatures, cache) partagé par le serveur et tous les clients, puis un crate par client.
- Pistes d'outils, **à valider par un essai avant de s'engager** (l'état de ces cadres d'applications
  en fin 2026 n'est pas vérifié ici) : Tauri 2 ou Dioxus pour desktop + web (WASM) + mobile ;
  Slint pour du natif.
- **iOS = le risque principal.** À éprouver sur un prototype avant tout portage : lecture audio en
  arrière-plan, commandes AirPods / écran verrouillé (`MPRemoteCommandCenter`), CarPlay, extensions,
  installation par AltStore (cf. mémoire Passcord), rendu « Liquid Glass » (le natif SwiftUI le donne
  gratuitement, une interface en Rust devra l'imiter). Si le prototype échoue, repli : cœur Rust +
  fine couche Swift, à rediscuter.
- Android TV : lanceur Java minimal (NDK) + cœur Rust, ou interface Rust ; à voir après le desktop.

Ordre proposé : serveur et bot (phases 2 à 7) → `sona-core` → desktop + web → prototype iOS → iOS →
Android TV. Ordre à confirmer.

### Phase 2, tranche radios, moments et résolution de liens

- `/browse/radios` (liste fixe) et `/radios/{id}/tracks` (`rust/src/routes/browse.rs`) ; `/djradio` reste à Python (chaîne de tempos tirée au hasard).
- `/moments/*` (`moments.rs`) : emoji posé sur la timeline d'un titre, visible de soi et des amis. Pydantic garde la valeur saisie dans `input` (`-1`, pas `-1.0`) et écrit la borne en flottant (`0.0`) : reproduit.
- `POST /resolve` et la détection de liens (`links.rs`, mêmes regex que `link_detect.py`, 19 cas vérifiés contre Python, y compris la particularité `pl.u` d'Apple) pour Deezer, Apple, Spotify (sans API). YouTube, SoundCloud et les liens courts (`deezer.page.link`, qui suivent une redirection) partent chez Python.
- Parité réelle : radios + moments 19 requêtes, résolution 18 requêtes, identiques.

Reste dans la phase 2 : SoundCloud, page publique `/s/{token}` et extraits, fournisseurs de paroles. `/home` et `/extras` (mixes, titre du jour, défis, carte, DJ vocal) reposent sur les statistiques d'écoute et du hasard : avec la phase 4.

## Phase 3 : la lecture (découpage et état)

**Constat de lecture (2026-11-23).** `/stream`, `/stream/.../prepare`, `/wrong-version`, `/diagnose`,
la file de lecture, `/health` et même l'import de playlists partagent de l'**état en mémoire Python** :
`_failures` (pannes mémorisées), `_live` (flux directs résolus), `_locks` (un téléchargement à la fois),
`_unfaithful`, `_warming`, `stream_health`, `youtube_session`. Un `wrong-version` servi par un processus
n'efface rien dans l'autre. **Tout ce groupe doit donc basculer ensemble**, jamais route par route.

| Étape | Contenu | État |
|-------|---------|------|
| 3a | `GET /stream` sur **fichier déjà en cache** (ligne `stream_cache` + fichier), `Range` simple, `If-Range`, ETag/Last-Modified comme Starlette ; sans état partagé. Cache manquant, exclusifs, musique locale, `Range` multiple/mal formé → Python | **fait** |
| 3b-1 | **Logique de choix du résolveur** (`rust/src/resolver.rs`) : notes, rejets (version dérivée, autre artiste, titre, durée), classement, variantes de requête. Pure, **vérifiée en différentiel** : 12 morceaux x 43 candidats (516 couples dont 3 cas limites : titre vide, durée 0, accents) comparés à `resolver.py` (notes à 1e-9, raisons de rejet, classement, variantes) ; le test casse si on change une constante. Pas encore branchée | **fait** |
| 3b-2 | **Briques réseau** : client YouTube Music (`ytmusic.rs`, remplace `ytmusicapi`), `yt-dlp` en sous-processus (`ytdlp.rs` : recherche, flux direct, téléchargement en cascade de clients), téléchargement + tags + pochette + vignette (`download.rs`), `artwork.rs`. Vérifiées en réel, pas encore branchées | **fait** |
| 3b-3 | **Basculement du groupe lecture** (`playback.rs`, `vault.rs`, `routes/stream.rs`) : `GET /stream` complet (cache, flux direct relayé avec `Range`, repli sur le téléchargement), `POST /prepare`, `GET /analysis`, `POST /wrong-version`, `/health`, `POST /admin/diagnose/{source}/{id}` et `/unreject`, coffre Drivecord, santé + alertes Telegram aux admins. Parité réelle vérifiée (voir ci-dessous) | **fait** |

**3a, ce qui est vérifié.** Parité réelle sur de vrais fichiers (m4a accentué 300 ko, mp3) : mêmes statuts,
mêmes `Content-Range`/`Content-Length`/`Content-Disposition` sur 12 requêtes ; octets identiques au fichier ;
Rust sert seul quand Python est éteint. Écarts sans conséquence : frontière aléatoire d'un `Range` multiple
(relayé à Python), libellé du statut 416 (« Range Not Satisfiable », forme canonique de hyper).

**Particularité du Python reprise telle quelle** : chaque lecture « touche » le fichier (pour que le nettoyage
du cache garde les titres écoutés récemment), donc `ETag` et `Last-Modified` changent à chaque requête et un
`If-Range` renvoyé avec l'étiquette de la réponse précédente est toujours périmé → réponse entière (200) au
lieu de 206. C'est un défaut préexistant à corriger **plus tard, des deux côtés** (étiquette sur la date de
création, pas de modification), pas en silence ici.

**3b : risque.** Le résolveur n'a pas de sortie déterministe (il dépend de YouTube) : pas de parité
octet-à-octet possible, il faudra des tests sur de faux candidats et un corpus de titres réels vérifié à
l'oreille. À faire avec une base et des cookies de test, jamais sur la production en premier.

**3b-1, méthode et limites.** Corpus régénérable : `.venv/Scripts/python rust/tests/gen_resolver_fixture.py`
(à relancer si `resolver.py` change, puis `cargo test resolver`). Les `(?<!\w)…(?!\w)` de Python deviennent
`\b…\b` (équivalent : tous les motifs commencent et finissent par un caractère de mot) ; `_mentions` est une
recherche manuelle. Limites connues : `SequenceMatcher` de Python désactive une heuristique « autojunk » à
partir de 200 caractères (titres de 200+ caractères non couverts), et `lower()`/`\w` de Python et de Rust
diffèrent sur quelques caractères rares (aucun écart sur le corpus accentué).

**3b-2, ce qui est vérifié (2026-11-23, vrais services, cookies de `data/cookies.txt` jamais affichés).**

- *YouTube Music* : `ytmusicapi` utilise `YTMusic()` **sans authentification** (les cookies ne servent pas à la
  recherche). 12 vraies réponses enregistrées (`tests/gen_ytmusic_fixture.py`, 2,2 Mo) : le parseur Rust retrouve
  exactement les candidats de `ytmusicapi` + `_candidate_from_ytmusic` (identifiant, titre, artistes, album, durée,
  pochette en 1000 px, type de vidéo, artiste). La première page renvoie **20 résultats même avec `limit=8`** (le Python
  ne tronque pas) : reproduit. Appel réel comparé en direct : mêmes résultats, même ordre.
- *yt-dlp* : recherche (8 résultats identiques à Python), flux direct (répond en `206` avec `Range`), téléchargement.
  Cascade de 4 tentatives (client par défaut, `tv`, `web_safari`+`mweb`, sans cookies) : sur une vidéo indisponible,
  Python et Rust échouent à l'identique après les 4 tentatives. Piège trouvé : `--ffmpeg-location` veut un chemin
  réel (le Python passe `shutil.which`) → `resolve_ffmpeg()`.
- *Fichier produit* (Big Buck Bunny, licence CC, 10 min) : même codec AAC, même durée (634,62 s), mêmes tags
  (titre, artiste, album, année), pochette intégrée, vignette 320x320 **identique octet pour octet** ; taille à 11 ko
  près (disposition des tags : `lofty` contre `mutagen`).

Tests réels à lancer à la main (marqués `#[ignore]`) : `cargo test live_ -- --ignored --nocapture`
(`SONA_LIVE_OUT=<dossier>` pour le téléchargement).

**3b-3, ce qui est vérifié (2026-11-24, vrais services : Deezer, YouTube Music, yt-dlp, SoundCloud, cookies de `data/cookies.txt`).**
Deux serveurs côte à côte (Python :8001, Rust :8000, bases et caches séparés, coffre coupé), mêmes requêtes sur les deux :

- *Préparation d'un titre Deezer jamais lu* (Tame Impala, « Dracula ») : mêmes sources essayées dans le même ordre, mêmes
  verdicts (« écartée : écart d'empreinte 0.280 », SoundCloud « DRM protected », puis la version retenue), même
  fichier (AAC, 209,72 s, mêmes tags) et **même analyse AutoMix** (`-6.2 / 0.1 / 202.2 / 205.2 / 209.7`).
  Le compte rendu de diagnostic (`/admin/diagnose`) est identique, clés dans le même ordre.
  Seul écart : la liste `found` peut compter un résultat YouTube Music de plus d'un appel à l'autre (les résultats de
  YouTube varient ; `ytmusicapi` le voit aussi sur un appel direct) — scores et décision inchangés.
- *Titre YouTube* (`jNQXAC9IVRw`) : compte rendu identique, même analyse. *Lecture directe* : même `206`, mêmes
  en-têtes (`content-range`, `accept-ranges`, `audio/mp4`), mêmes octets.
- *« Mauvaise version ? »* puis nouveau diagnostic : même identifiant écarté (`6KjVYeQ9SRw`), mêmes tentatives, même
  message final (« Aucune version fidèle… »), analyse et cache supprimés des deux côtés.
- *Erreurs* : 400 (qualité/format), 422 (`live`), 502 « Morceau introuvable : Deezer : no data (code 800) », 401, 404 :
  textes identiques. Vidéo YouTube introuvable : même message, mémorisé de la même façon.

**Qui est propriétaire de l'état.** Les échecs récents, verrous, flux directs, sources écartées et comptes rendus vivent
en mémoire : un titre n'a donc qu'un seul propriétaire. Rust sert Deezer, Apple, Spotify (sans API), YouTube, SoundCloud ;
Python garde exclusifs, musique locale (et **tout** dès que `LOCAL_MUSIC_DIR` est posé : le lossless prime sur le cache),
Spotify avec identifiants d'API, sources inconnues, et tout ce qui n'est pas un `GET` simple. Sans yt-dlp trouvé au
démarrage, Rust ne sert que le cache et relaie le reste.

**Écarts connus pendant la cohabitation** (à fermer avec les phases 5-7, quand `youtube_session` et `ytdlp_updater` sont portés) :
- restent à Python, donc **sans effet sur l'état de Rust** : `POST /admin/youtube-cookies` (les échecs mémorisés, 2 min au
  plus, restent ; les cookies, eux, sont relus à chaque téléchargement), `use-source`, `/admin/streaming`,
  `/admin/streaming/selftest`, `/admin/ytdlp/update`. `/admin/streaming` affiche donc l'état de santé de **Python**, pas celui de Rust ;
- la vérification de session YouTube déclenchée par un mur anti-bot (`youtube_session`) reste dans Python : Rust se contente
  de journaliser ;
- « Mauvaise version ? » efface les pistes karaoké sur disque mais ne vide pas la file de tâches de Python ;
- le rattrapage du coffre (`backfill_loop`) tourne côté Python ; celui de Rust reste éteint tant que
  `SONA_RUST_VAULT_BACKFILL=1` n'est pas posé (pour ne pas envoyer deux fois le même titre) ;
- l'emplacement unique de téléchargement (un à la fois) n'est pas partagé entre les deux processus : un téléchargement
  par processus peut tourner en même temps sur la machine de 1 Go ;
- page publique `/s/{token}` et ses extraits : toujours Python.

## Phase 4a : écoutes, présence, stats, amis (2026-11-24)

Base d'essai synthétique (`seed4.py` : 1 400 écoutes sur 3 comptes, noms accentués, doublons de casse, durées absentes, comptes
amis, playlist partagée) car la base locale n'a ni écoutes ni comptes. Mêmes 94 requêtes sur Python et Rust : `/stats` pour
les 5 périodes x 3 décalages x 4 fuseaux (dont un fuseau inconnu), validations 400/422, `/plays` (doublons ignorés, arrondis
de `lat`/`lon`, dates avec fuseau), présence (`/plays/now` → `/friends`, `/friends/{id}`, `/stats/live`, `/p/{token}/now`),
`PUT /auth/me` : **réponses identiques**. Les photos d'artistes passent par le vrai Deezer.

Points d'attention : `plays_first_by_artist` garde le `lower()` de SQLite (ASCII seulement) comme Python, donc les « découvertes »
d'un artiste à initiale accentuée ne remontent pas, des deux côtés. Le texte d'un 422 sur une date illisible reprend le cas
courant de pydantic (« invalid character in year ») ; d'autres formes de dates invalides peuvent avoir un autre motif.
Reste à Python : `/stats/recap`, l'import Last.fm (`/stats/import/lastfm`), `/friends/{id}/blend`, tout ce qui lit `stats`
sans lire la présence (`/home`, `/extras`).

## Phase 4b : connexion d'appareil et Sona Connect (2026-11-24)

`device_login.rs` + `routes/device_login.rs` et `connect.rs` + `routes/connect.rs` (+ `repo/connect.rs`). Parité réelle contre Python
(mêmes bases d'essai, scénarios `cmp5.py` / `cmp6.py` : sync de plusieurs appareils, `claim`, `transfer`, `play_tracks`, plafond de
20 commandes, attente `wait`, appareils enregistrés, renommage, 422 imbriqués) : tout est identique sauf un point connu, déjà noté
pour la phase 1 : **pydantic liste tous les champs manquants d'un titre, Rust n'en rapporte que le premier**.
Piège trouvé : `sync_wait` doit s'abonner au réveil *après* le `sync` de l'appareil, sinon ses propres changements le réveillent aussitôt.
`rand` 0.10 : `fill` et `random_range` sont dans `RngExt`, pas `Rng`.

`party.rs` + `routes/party.rs` : sessions en mémoire (membres et sessions gardent l'ordre d'arrivée, comme les `dict` de Python : l'hôte
de remplacement et `/party/active` en dépendent). Parité réelle sur 82 étapes (création idempotente, rejoindre/quitter, état de
l'hôte, propositions et votes, plafond de 5 par personne, réactions, discussion, vote pour passer, contrôle partagé, passage de la main,
retrait, attente `since`/`wait`) : identique. Seuls écarts : les codes tirés au hasard d'une session créée en fin de scénario.
`tv` (protocole « Lounge » de YouTube) n'est pas portée : elle ne se vérifie que sur une vraie TV, et elle lit `stream_sources`,
déjà propriété de Rust pour la lecture.

## `/stats/recap` (2026-11-24)

`recap.rs` : le récap en story (personnalité d'écoute, plus gros jour, premier et titre favori, classement parmi les amis).
Parité réelle : 117 requêtes (3 comptes x week/month/year x 4 décalages x 3 fuseaux, plus 409/400/422/401) : **0 écart**.
Reste à Python en phase 5 : `/friends/{id}/blend` (utilise `random.Random(graine)` de Python : il faut reproduire le Mersenne Twister
et le `shuffle` pour obtenir le même mélange), `/home`, `/extras`, `tv`.

## Extras sans fournisseur : playlists intelligentes, souvenirs, carte, défis, Blend (2026-11-24)

`routes/extras.rs` : `/smart`, `/smart/{kind}`, `/memories`, `/map`, `/challenges` (badges + classements d'amis), `/friends/{id}/blend`.
Nouveau `random_py.rs` : `random.Random(graine)` de Python refait à l'identique (Mersenne Twister, graine texte via SHA-512, `random`,
`choice`, `shuffle`), vérifié contre des valeurs lues dans Python (dont la graine vide) : sert au Blend, et servira au titre du jour,
aux mixes et au DJ. Les écarts d'heure d'été suivent Python (`datetime - timedelta` se fait sur l'heure locale : `stats::minus_days`).

Parité réelle : 93 requêtes (3 comptes x 3 fuseaux : playlists intelligentes, souvenirs, carte, défis, erreurs) : **89 identiques**.
Les 4 écarts sont des **Blend** : Python trie les titres communs à égalité de score dans l'ordre d'un `set`, qui dépend du hachage
des chaînes (graine aléatoire à chaque démarrage de Python) : même Python contre lui-même ne donne pas deux fois la même playlist.
Rust garde l'ordre d'arrivée (déterministe). Scores de compatibilité, nombre de titres communs et artistes communs sont identiques.

## Accueil : mixes, titre du jour, humeur (2026-11-24)

`routes/home.rs` : `/home/mixes` (Mix du jour, Découvertes, En boucle ; un calcul par compte et par jour, `?refresh`), `/home/daily`,
`/home/mood` (humeur d'après l'heure, le jour et la météo Open-Meteo). Le tirage « du jour » vient de `random_py.rs`.
Parité réelle, vrais artistes et radios Deezer : mêmes mixes (nom, sous-titre, taille), **« Découvertes » et « En boucle » identiques
titre à titre** (mélange des artistes proches reproduit), **même titre du jour** pour deux comptes, même humeur et même météo, mêmes 422.
Seul le « Mix du jour » ne se compare pas titre à titre : les radios de Deezer sont un nouveau tirage à chaque appel.
Reste à Python (phase 5) : `/releases`, `/dj/intro`, `/instrumental`, `/discover/radio`, `/recognize`, `tv`.

### Sorties et radio de découverte (Rust)

`GET /releases` et `GET /discover/radio/{source}/{artist_id}` sont portés (`routes/extras.rs`). Comparés à Python sur 12 vrais
artistes : 11 sorties identiques (même ordre, même JSON), radios identiques ; seul écart ponctuel = quota Deezer (502 des deux côtés).
`deezer.artist_albums` prend le nom de l'appelant (Python le reporte sur les albums sans artiste). Restent chez Python : `/dj/intro`,
`/instrumental`, `/recognize`, `tv`.

### Phase 5 : exclus (lecture et métadonnées)

`routes/exclusives.rs` + `repo/exclusives.rs` : `/exclusives/status`, `/exclusives`, `/artists/{s}/{id}/{exclusives,personas,discography}`
(GET + PUT personas), `/exclusives/{id}/versions` (GET), `/exclusives/cover/{id}` (SVG neutre ou pochette lue sur Discord), `PATCH /exclusives/{id}`.
Parité : 37 requêtes, 0 écart (qualités FLAC/MP3/WAV, versions ajoutées, identités, discographie, 409/400/422). La lecture de la pochette
Discord réelle n'est pas testée (pas de webhook local). Restent chez Python : ajout, versions (POST/DELETE), remplacement de pochette,
suppression (sonde `mutagen` + envoi Discord) et `/stream/exclusive`. `decode_body` traduit maintenant aussi les 422 de liste, de chaîne et d'entier.

### Biographie et radio DJ (Rust)

`GET /artists/{source}/{id}/bio` (`artist_bio.rs`, Wikipédia, cache 24 h) : 6 vrais artistes + 3 cas d'erreur identiques à Python.
`GET /djradio/{source}/{id}` (`routes/djradio.rs`, chaîne de tempos) : tirage non reproductible comme en Python, donc comparé sur la forme
(15 titres, mêmes clés, artistes jamais consécutifs, `exclude` respecté) ; `chain`/`tempo_distance` testés à part. Quota Deezer épuisé =
liste vide des deux côtés.

### Phase 5 : import de playlists (Rust, Deezer + liste de l'app)

`import_playlist.rs` (rapprochement avec Deezer, rapport, corrections, resynchronisation), `repo/imports.rs`, `routes/playlist_import.rs` :
`POST /me/playlists/import` (liens Deezer), `/import-tracks`, `/{id}/reimport|sync`, `GET /{id}/import[?status=]`, `POST /{id}/import/{item}`
(accept/remove/replace). Parité réelle (vraie playlist Deezer de 23 titres + 10 titres « iPhone » dont un introuvable, doublon, version
remastérisée, corrections, erreurs 400/404/422, autre compte) : **0 écart**. Python reçoit encore : autres plateformes (Spotify, Apple,
YouTube, SoundCloud, liens courts), la resynchronisation d'une playlist non Deezer, et la boucle
quotidienne de resynchronisation. Le cas « incertain » n'est couvert que par les tests unitaires (aucun titre incertain dans le jeu d'essai).

### Import de playlists : Spotify (sans API) et SoundCloud

Même module, sources ajoutées : Spotify sans identifiants (lecteur intégrable, 100 premiers titres, note de plafond), SoundCloud playlists
et likes (`media.rs` : `resolve`, complétion par lots de 50, pagination `next_href`). Parité réelle : Today's Top Hits (50 titres dont 1
incertain), playlist Spotify inexistante, likes du compte SoundCloud officiel (**870 titres**, 2 incertains), sets inexistants, lien
non reconnu : **0 écart**, rapports et playlists identiques. Restent à Python : YouTube (ytmusicapi),
Spotify avec API.

Apple Music est porté depuis (`apple_playlist.rs`) : vraie playlist de 50 titres, 0 écart. Le jeton du lecteur web est introuvable des
deux côtés (au 26/11/2026) : au-delà de 300 titres, l'import s'arrête à ceux de la page, avec une note.

YouTube est porté aussi (`ytmusic.rs`, repli yt-dlp) : playlist officielle de 50 titres, 0 écart ; playlist communautaire de 144 entrées,
Rust en lit 133 (le reste est indisponible), `ytmusicapi` s'arrête à 96 sans le dire. L'import n'est plus relayé que pour Spotify avec
identifiants d'API.

Recherche et partages YouTube / SoundCloud (26/11) : replis de recherche YouTube Music puis yt-dlp et artistes YouTube Music (première
page seulement : 20 titres au lieu de 25), partages de toute source (identiques à Python, ouverture comprise).

### Phase 5 : exclus, écriture et lecture du fichier

`audio_probe.rs` (lofty : codec, qualité, durée, pochette intégrée FLAC/MP3/M4A), `routes/exclusives_write.rs` : `POST /exclusives` (le corps
est le fichier, copié en flux dans un temporaire, 300 Mo max), versions (POST/DELETE), `POST /exclusives/{id}/cover`, `DELETE /exclusives/{id}`,
et `/stream/exclusive/{id}` + `/prepare` (fichier rassemblé depuis Discord, version/qualité, Range, cache disque `EXCLUSIVES_CACHE_DIR`).
Parité contre un **faux webhook Discord** (`mock_discord.py`, pas de vrai salon en local) avec de vrais MP3/FLAC 24 bits/M4A/WAV générés par ffmpeg,
dont des pochettes intégrées : 55 étapes (ajouts, doublon 409, 415/400/422/403, versions, flux + Range + 404, pochettes, suppressions), **0 écart**,
mêmes libellés de qualité (« MP3 64 kbps », « FLAC 24 bits / 96 kHz », « AAC 121 kbps ») et mêmes octets. Non testé : le vrai Discord (URLs CDN signées
expirant, 429), le 503 sans webhook. Reste à Python : la musique locale (`/local*`, qui partage `audio_probe` à terme).

### Phase 5 : musique locale

`local_library.rs` (tags lofty, empreinte du chemin, `normalize`, scan incrémental, pochette intégrée ou `cover.jpg`), `repo/local.rs`,
`routes/local.rs` : `/local/status|scan|tracks|tracks/{id}|cover/{id}`, et dans `routes/stream.rs` : `/stream/local/{id}`, le remplacement par
le fichier local avec la qualité « Lossless » (ISRC puis « artiste titre »), `/prepare` (`local: true`). Avec `LOCAL_MUSIC_DIR` posé, le groupe
lecture reste donc à Rust (l'ancienne exception « tout chez Python » est levée). Parité : arbre de 11 fichiers (FLAC avec ISRC, MP3 ID3, M4A, WAV
sans tags, fichier sans tag → artiste/album déduits des dossiers, albumartist seul, accents + `(feat.)`, caché, non audio, corrompu, titre
blanc), 51 étapes dont recherche, pagination, 422, flux + Range + en-têtes `X-Audio-*`, pochettes (intégrée, dossier, absente), disparition
d'un fichier, remplacement d'un titre Deezer réel : **0 écart**. `LOCAL_MUSIC_DIR` relatif = relatif à la racine du dépôt, comme Python.

### Bot Telegram : fermé (phase 6 annulée)

Décision du 2026-11-24 : le bot n'est pas porté en Rust, il est fermé. Retirés : `run.py`, `app/bot/*` sauf `lookup.py` et `deps.py` 
(utilisés par l'API Python, `Deps` n'a plus de champ Telegram), les tests du bot, `aiogram`, le démarrage PM2 `sona` (install_oracle.sh) et son 
redémarrage (deploy.sh). L'API Python fait désormais les sauvegardes quotidiennes même avec `BOT_TOKEN` et lance la vérification de la session 
YouTube au démarrage (c'était le bot qui s'en chargeait) ; plus de lien « Ouvrir dans Telegram » sur la page de partage. `BOT_TOKEN` reste utile 
aux alertes aux admins (API Python et Rust). **À faire sur le serveur : arrêter le service PM2 `sona` (le bot).**

### Phase 5 : instrumentale (karaoké YouTube)

`GET /instrumental/{source}/{id}` (`routes/instrumental.rs`) : choix de l'instrumentale (nom marqué « instrumental », pas un remix, même titre, écart de durée ≤ 4 s ;
YouTube Music puis repli yt-dlp), résultat gardé en mémoire. Test unitaire sur le choix ; comparaison contre Python sur 11 vrais titres : 6 identiques, 4 vidéos
différentes, 1 « introuvable » identique, erreurs 422/404 identiques. **Les écarts viennent de YouTube, pas du code** : le même Python, relancé dans deux processus
différents, ne choisit pas la même vidéo pour « One More Time » ni pour « Lose Yourself » (les résultats de YouTube Music changent d'une session à l'autre ;
dans un même processus ils sont stables) ; la réponse de Rust pour « Lose Yourself » est celle qu'un second Python redonne.

### Phase 5 : paroles (fournisseurs, choix de la meilleure source, cache)

`rust/src/lyrics/` : `model.rs` (types, LRC, correspondance titre/artiste/durée, niveaux, durées de cache, langue), `lrclib.rs` (recherche en 5 étapes, réessais `Retry-After`,
recherche partagée qui survit à l'appelant pressé), `netease.rs` (yrc mot par mot, crédits filtrés), `musixmatch.rs` (richsync, veille de 30 min sans jeton), `genius.rs`
(texte brut), `service.rs` (course entre sources avec délais de grâce 0,25 s / 0,9 s, sources lentes qui finissent en arrière-plan, amélioration des paroles périmées, préchauffage
`POST /lyrics/prefetch`, cache `lyrics_cache` avec les mêmes durées). Vérifié : 8 tests unitaires dont les correspondances, la langue, les clés de cache, le LRC (décalage, refrains,
mots) et les en-têtes « Artiste - Titre » **comparés à des valeurs calculées par Python** (`src/lyrics/fixtures.json`, régénérable avec `mkfix.py`) ; parité réelle contre LRCLIB
sur 10 titres (dont un inconnu) : mêmes sources, niveaux, nombres de lignes, langues, mêmes 404 et 422, **mêmes entrées de cache** (clé, source, langue). Non vérifié : les cas où
NetEase ou Musixmatch l'emportent (mot par mot) — LRCLIB gagnait sur tous les titres essayés ; la course exacte des délais de grâce (non déterministe).

### Phase 5 : page publique de partage

`routes/share_page.rs` (+ `share_assets.rs`, feuille de style et script extraits tels quels de Python) : `GET /s/{token}` (HTML, aperçu Open Graph, en-têtes de sécurité,
410 expiré/révoqué, 404 inconnu, 429 au-delà de 120 requêtes / 5 min et par adresse `X-Forwarded-For`) et `GET /s/{token}/preview/{i}` (redirection 302 vers l'extrait officiel
Deezer, complété par `complete_preview` pour les autres sources). Titres gardés 5 min, compteur de vues. Les contenus d'une source non portée sont relayés à Python.
Parité contre Python sur 22 étapes (piste, album Deezer, playlist avec HTML spécial dans les titres, lien expiré, révoqué, inconnu, trop court, trop long, extraits valides/hors
plage/négatifs/non entiers, vues, limitation) : **0 écart**, HTML identique à l'octet près (hors port de l'adresse publique, qui vient de l'en-tête `Host`).

### Phase 5 : admin YouTube / yt-dlp, session YouTube

`GET /admin/streaming`, `POST /admin/youtube-cookies` (validation Netscape, écriture atomique 0600, vérification auprès de YouTube, échecs récents oubliés),
`POST /admin/streaming/selftest`, `POST /admin/ytdlp/update` (lance `python -m app.services.ytdlp_updater` : le seul morceau resté en Python), `POST /admin/diagnose/.../use-source`
(`source_from_url` : YouTube, SoundCloud) — **ils agissent maintenant sur l'état de lecture de Rust** (échecs, flux, sources écartées, santé), ce que les routes Python ne pouvaient
pas faire. `youtube_session.rs` : sonde de la page d'accueil avec les cookies, alertes aux admins (changement d'état, rappel 12 h), vérification au démarrage et après une panne
de lecture causée par les cookies (au plus une par quart d'heure) : l'écart signalé dans `BASCULE_RUST.md` est donc comblé. Cookies de la lecture modifiables à chaud
(`Playback::set_cookies`). Parité contre Python, 22 étapes (état, validations 422/403, essai de lecture réel, `use-source` YouTube/SoundCloud, table `stream_sources`) :
**0 écart**, y compris le verdict de la session (« déconnectée » avec les cookies de développement). Non lancés (ils modifieraient les vrais cookies ou le venv) : un envoi de cookies
valides et `/admin/ytdlp/update`.

### Phase 5 : tâches de fond (sauvegardes, resynchronisation, imports interrompus)

`rust/src/tasks.rs`, **éteintes par défaut** (`SONA_RUST_TASKS=1` pour les allumer, uniquement quand Python n'est plus lancé : il garde les siennes et elles se doubleraient) :
sauvegarde quotidienne de la base (`VACUUM INTO`, droits 0600/0700, 7 conservées, envoi gzip optionnel vers `BACKUP_UPLOAD_URL`, une sauvegarde immédiate si la dernière a plus d'un
jour), resynchronisation horaire des playlists importées depuis plus de 24 h (seules les sources lues par Rust : Deezer, Spotify sans API, SoundCloud), import resté « en cours »
marqué en échec au démarrage. Vérifié : test unitaire (ménage, échéance), et un vrai démarrage sur une copie de la base : sauvegarde créée en 20 ms, `integrity_check` « ok », même
nombre de tables et de playlists, import coupé marqué « Import interrompu (redémarrage du serveur) : relance-le. ». Non vérifié : l'envoi distant (pas de bucket), la boucle de
resynchronisation (aucune playlist importée assez ancienne en local). Restent à Python : karaoké de nuit, mise à jour nocturne de yt-dlp (cron), resynchronisation des playlists Apple/YouTube.

### Catalogue : exclus, titres YouTube / SoundCloud, playlists YouTube

`/tracks/{exclusive,youtube,soundcloud}/{id}`, `/albums/youtube/{id}` et `/playlists/youtube/{id}` (yt-dlp « à plat »), `/artists/youtube/{id}/related` et `/albums` (listes vides
comme Python). Parité réelle, 12 requêtes et l'historique : identiques, à la signature `?sqp=` des miniatures YouTube près (elle change d'un appel à l'autre ; 182 titres
identiques sans elle). Restent relayés : artiste / populaires / radio YouTube, fiches d'artiste SoundCloud, crédits et bio de ces sources, recherche et résolution YouTube.

`POST /resolve` : les liens YouTube (vidéo, playlist) sont lus en Rust ; parité réelle 7 liens, 0 écart. SoundCloud et les liens courts restent relayés.

### Pages d'artiste YouTube Music

`ytmusic.rs::parse_artist` (`get_artist` : nom, photo, étagère « Titres ») → `/artists/youtube/{id}`, `/top-tracks`, `/radio` (titres mélangés). Test sur de vraies pages
enregistrées (`tests/fixtures/ytmusic_artist.json`, 6 artistes) comparées à `ytmusicapi` + `_track_from_ytmusic_song` ; parité en direct sur 6 autres artistes et un
identifiant faux (fiche, populaires, radio comparée comme ensemble) : 21 requêtes, **0 écart**.

`POST /library/{kind}` : favoris des titres YouTube et SoundCloud, playlists et artistes YouTube, ajoutés en Rust ; parité 7 ajouts (dont 3 erreurs 502) et les 3 listes : 0 écart.
