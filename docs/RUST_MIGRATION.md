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
| 4 | **Groupe temps réel** : `stats`/`plays` + `presence`, `party`, `connect`, `tv`, `device_login`, partage public `/s/` `/p/` | |
| 5 | Exclus, bibliothèque locale, karaoké (`ort`), `/recognize` (Shazam), import de playlists, tâches de nuit (backups, màj yt-dlp, sync) | |
| 6 | Bot Telegram (`teloxide`) : 12 modules + 16 handlers, mêmes écrans/callbacks (`docs/UX_FLOW.md`) | |
| 7 | Bascule : Rust propriétaire du schéma et des migrations, `deploy.sh` + CI + `install_oracle.sh` en cargo, retrait du Python | |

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

Client iTunes (`rust/src/apple.rs`) : `/tracks`, `/albums`, `/artists` (+ `top-tracks`, `related` = liste vide) pour `source=apple`, et iTunes dans la cascade de `/search` (Deezer, artiste Deezer, iTunes ; YouTube chez Python). Cache de fiches factoris� (`cache.rs`). Parit� contre le vrai iTunes : 12 requ�tes, 1 �cart (texte d'une erreur HTTP, httpx vs reqwest). Restent � Python : pages de playlists Apple (phase 5), `/artists/apple/*/radio` (m�lange au hasard), albums d'un artiste.

### Phase 2, tranche Spotify (sans API)

Spotify n'est servi en Rust que **sans identifiants** (`SPOTIFY_CLIENT_ID`/`SECRET` absents ou vides) : titre par oEmbed + balises d'aper�u de la page publique ; albums, artistes, populaires, radio = 502 � Identifiants de l'API Spotify absents � ; proches = `[]`. Avec des identifiants, tout Spotify part chez Python (jeton, refus, d�lai d'une heure non port�s). Piege : le `.env` local contient des identifiants, une comparaison de parit� doit les vider (`SPOTIFY_CLIENT_ID= SPOTIFY_CLIENT_SECRET=`) sinon Rust relaie tout et la parit� ne prouve rien. `rust/src/http.rs` reproduit le message de `raise_for_status` d'httpx : Deezer, Apple et Spotify sont identiques � Python, erreurs HTTP comprises (Apple 12 requ�tes, Spotify 10, vrais services).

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

`GET /artists/{source}/{id}/albums` et `/albums/{source}/{id}/versions` pour Deezer, Apple (Spotify sans API : 502), avec `album_versions` port� (`rust/src/versions.rs` : tri stable, regroupement des �ditions). Parit� r�elle : 10 requ�tes, identiques.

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

`POST /library/{kind}` et `DELETE /library/{kind}/{source}/{source_id}` : titres, albums, artistes Deezer/Apple/Spotify (sans API) ; autres sources relay�es (le corps est lu puis rejou�) ; ? / retrait du ? Last.fm en t�che de fond (formulaire sign�, v�rifi� sur faux Last.fm). Parit� r�elle : 20 requ�tes identiques. Cr�dits MusicBrainz r�els rev�rifi�s une fois le service remis (identiques : auteurs-compositeurs et producteurs de Discovery).

Restent dans la phase 2 : `/resolve` + d�tection de liens, SoundCloud, page publique `/s/{token}` et extraits, fournisseurs de paroles, `/home`, `/browse`, `/djradio`, `/extras`.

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

### Phase 2, tranche radios, moments et r�solution de liens

- `/browse/radios` (liste fixe) et `/radios/{id}/tracks` (`rust/src/routes/browse.rs`) ; `/djradio` reste � Python (cha�ne de tempos tir�e au hasard).
- `/moments/*` (`moments.rs`) : emoji pos� sur la timeline d'un titre, visible de soi et des amis. Pydantic garde la valeur saisie dans `input` (`-1`, pas `-1.0`) et �crit la borne en flottant (`0.0`) : reproduit.
- `POST /resolve` et la d�tection de liens (`links.rs`, m�mes regex que `link_detect.py`, 19 cas v�rifi�s contre Python, y compris la particularit� `pl.u` d'Apple) pour Deezer, Apple, Spotify (sans API). YouTube, SoundCloud et les liens courts (`deezer.page.link`�, qui suivent une redirection) partent chez Python.
- Parit� r�elle : radios + moments 19 requ�tes, r�solution 18 requ�tes, identiques.

Reste dans la phase 2 : SoundCloud, page publique `/s/{token}` et extraits, fournisseurs de paroles. `/home` et `/extras` (mixes, titre du jour, d�fis, carte, DJ vocal) reposent sur les statistiques d'�coute et du hasard : avec la phase 4.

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
| 3b-3 | Basculement du groupe : SoundCloud, assemblage `live_stream` + cache + verrous, vérification acoustique (`audio_match`, chromaprint), coffre Drivecord, pannes/santé, `/prepare`, `/wrong-version`, `/diagnose`, page publique `/s/{token}` et ses extraits | à faire |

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

**Reste à brancher (3b-3).** SoundCloud, assemblage de `live_stream` (cache d'adresses, verrou d'extraction unique,
`warm`), `ensure_file` (verrous par morceau, pannes mémorisées, coffre Drivecord, nettoyage du cache, analyse),
vérification acoustique (`audio_match`, chromaprint), `/prepare`, `/wrong-version`, `/diagnose`, santé et cookies,
page `/s/{token}`. Puis bascule du groupe entier et mise hors service du Python pour ces routes.
