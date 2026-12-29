# Sona v2

Bot Telegram musical privé : recherche et écoute de musique directement dans
Telegram, avec une interface pensée pour ressembler à une application plutôt
qu'à une liste de commandes.

Voir [docs/UX_FLOW.md](UX_FLOW.md) pour le détail complet du parcours
utilisateur (écrans, navigation, callbacks).

## Fonctionnement

- **Métadonnées** (recherche, covers, tracklists, infos artiste) : API
  publique Deezer, iTunes/Apple Music, et l'API Spotify (ou son oEmbed public
  si aucune credential n'est configurée).
- **Recherche** : Deezer en premier (métadonnées riches, vraie pagination),
  puis iTunes et YouTube Music en secours si Deezer ne répond pas ou ne
  connaît pas le titre. La source qui a répondu est conservée pour toute la
  pagination de la recherche.
- **Audio** : le morceau trouvé (Deezer/Spotify/Apple/YouTube) est résolu vers
  son équivalent YouTube — plusieurs formulations de requête sont essayées sur
  YouTube Music (`ytmusicapi`), puis sur la recherche de `yt-dlp` si besoin —
  téléchargé avec `yt-dlp`, puis tagué (titre/artiste/album/cover) avec
  `mutagen` avant d'être envoyé comme fichier audio Telegram natif. Le
  téléchargement réessaie avec plusieurs clients YouTube (défaut, `tv`,
  `web_safari`, puis sans cookies) : quand l'un est cassé, un autre passe
  généralement.
- **Bot privé** : seuls les `user_id` Telegram listés dans `ALLOWED_USER_IDS`
  (les admins de départ) et les personnes qu'ils ont ajoutées depuis le bot
  peuvent l'utiliser. Voir [Inviter quelqu'un](#inviter-quelquun).
- **Cache** : une fois un morceau envoyé, son `file_id` Telegram est mis en
  cache (par source/format/qualité) — les demandes suivantes du même morceau
  sont donc instantanées, sans re-télécharger.
  Depuis fin 2025, `yt-dlp` doit exécuter le JavaScript du lecteur YouTube :
  `requirements.txt` installe donc **Deno** avec lui (`yt-dlp[default,deno]`,
  binaire placé dans le venv) ; Node/Bun, s'ils sont présents, servent de
  secours. Sans moteur JavaScript, *tous* les téléchargements échouent.
- **Lecture instantanée (app iOS)** : un morceau pas encore en cache est
  relayé directement depuis YouTube (démarrage en quelques secondes) pendant
  que le fichier vérifié se prépare en arrière-plan ; le morceau suivant de
  la file est préparé à l'avance.

## Prérequis

- Python 3.11–3.13 (le projet a été développé et testé avec **3.12** ; les
  dépendances comme `pydantic`/`aiohttp` n'ont pas encore de wheels pour
  Python 3.14, évite cette version pour l'instant).
- [FFmpeg](https://ffmpeg.org/) installé et accessible (dans le PATH, ou via
  `FFMPEG_PATH` dans `.env`).
- Un bot Telegram créé via [@BotFather](https://t.me/BotFather) (token).
- Ton `user_id` Telegram (demande-le par exemple à [@userinfobot](https://t.me/userinfobot)).

## Installation

```bash
py -3.12 -m venv .venv
.venv\Scripts\pip install -r requirements.txt
copy .env.example .env
```

Édite `.env` :

```
BOT_TOKEN=<token @BotFather>
ALLOWED_USER_IDS=<ton_user_id>,<autre_user_id_si_besoin>
```

`SPOTIFY_CLIENT_ID` / `SPOTIFY_CLIENT_SECRET` sont optionnels. Sans eux, un
lien de morceau Spotify est résolu par les données publiques : l'oEmbed
(titre, pochette) et les balises d'aperçu de la page du morceau (artistes,
album, année, durée). Les pages album et artiste Spotify, elles, demandent
l'API.

Avec des identifiants [Spotify for Developers](https://developer.spotify.com/dashboard)
(Client Credentials Flow), les pages album/artiste Spotify fonctionnent et
Sona connaît l'ISRC du morceau. **Spotify exige un abonnement Premium pour le
compte propriétaire de l'app** : sinon le jeton est bien délivré, mais chaque
requête répond 403 (« Active premium subscription required for the owner of
the app », avec un délai de quelques heures après un changement
d'abonnement). Sona le détecte, l'écrit une fois dans les logs, n'interroge
plus l'API pendant une heure et repasse par les données publiques pour les
morceaux : des identifiants refusés ne cassent pas les liens de morceaux.

Ils changent aussi la **vérification de l'audio** : avec l'ISRC, Sona retrouve
à coup sûr l'extrait officiel sur Deezer et compare le fichier téléchargé (voir
ci-dessous). Sans lui, la recherche se fait par artiste et titre.

### Cookies YouTube (quasi obligatoire en hébergement VPS)

Depuis un serveur (IP de datacenter), YouTube bloque presque systématiquement
les téléchargements avec *"Sign in to confirm you're not a bot"* — ça ne se
voit généralement pas en local (IP résidentielle) mais ça bloque tout en
production. Le contournement documenté par `yt-dlp` est de fournir des
cookies d'un compte YouTube connecté.

**L'export doit suivre une procédure précise.** Si le navigateur continue à
se servir de la session après l'export, Google fait tourner ses cookies et
invalide ceux du fichier. Le fichier reste en place, mais YouTube traite Sona
comme un visiteur anonyme et tout retombe sur le mur anti-bot : c'est ce qui
s'est produit le 2026-09-15. Procédure du
[wiki yt-dlp](https://github.com/yt-dlp/yt-dlp/wiki/Extractors#exporting-youtube-cookies) :

1. Installe une extension d'export au format Netscape, par exemple
   [Get cookies.txt LOCALLY](https://chromewebstore.google.com/detail/get-cookiestxt-locally/cclelndahbckbenkjhflpdbgdldlbecc)
   (Chrome/Edge) ou un équivalent Firefox, et **autorise-la en navigation
   privée** (réglage de l'extension).
2. Ouvre une **nouvelle fenêtre de navigation privée** et connecte-toi sur
   [youtube.com](https://www.youtube.com) avec le compte Google du bot.
3. **Dans le même onglet**, ouvre
   [youtube.com/robots.txt](https://www.youtube.com/robots.txt).
4. Exporte **uniquement les cookies de youtube.com** (l'export du site
   courant). **Pas** « Export All Cookies », qui embarque ceux de tous les
   sites.
5. **Ferme la fenêtre privée** tout de suite, et **ne la rouvre jamais** : la
   session exportée ne doit plus servir à aucun navigateur.
6. Place le fichier dans `data/cookies.txt` (déjà exclu de git), sur le VPS
   pour la production, puis redémarre Sona.

Sona le détecte automatiquement à ce chemin (ou via `YOUTUBE_COOKIES_FILE`
dans `.env` pour un autre emplacement). Une session finit quand même par
expirer : refais alors un export avec la même procédure.

#### Vérifier que la session est connectée

Au démarrage, puis quand un téléchargement bute sur le mur anti-bot à toutes
les tentatives (au plus une fois par quart d'heure), Sona charge une copie
temporaire de `cookies.txt` dans `yt-dlp`, ouvre youtube.com et lit
l'indicateur `"LOGGED_IN"` de la page. Dans les logs (`pm2 logs sona`) :

- `Session YouTube active` : les cookies sont bons ;
- `Cookies YouTube déconnectés` : YouTube renvoie `"LOGGED_IN": false`
  malgré le fichier. La session Google est morte, refais un export.

Pas besoin de surveiller les logs : dès que la session tombe, **chaque
administrateur reçoit un message privé de Sona** avec la marche à suivre, puis
un rappel toutes les 12 h tant que rien ne change, et un message quand tout
est rentré dans l'ordre. Le message ne contient jamais la moindre valeur de
cookie.

Les avertissements de `yt-dlp` liés aux cookies (par exemple *"The provided
YouTube account cookies are no longer valid"*) apparaissent aussi dans les
logs, sous le nom `yt_dlp`.

Pour vérifier à la main sans redémarrer le bot, par exemple juste après avoir
déposé un nouvel export, lance depuis le dossier de Sona avec le Python du
venv :

```bash
.venv/bin/python -m app.services.youtube_session
```

(`.venv\Scripts\python` sous Windows.) Code de sortie : `0` connecté, `1`
déconnecté ou indéterminé, `2` aucun fichier de cookies.

**Ne teste pas avec la vidéo `dQw4w9WgXcQ`** (Rick Astley) : elle se
télécharge depuis le VPS même quand tout le reste est bloqué, cookies morts
compris. La voir passer ne prouve rien : teste un autre morceau, ou la
commande ci-dessus.

**Avec des cookies, `yt-dlp` a aussi besoin d'un moteur JavaScript** (pour
déchiffrer les flux YouTube — voir le
[wiki EJS de yt-dlp](https://github.com/yt-dlp/yt-dlp/wiki/EJS)), sans quoi
le téléchargement échoue avec *"Requested format is not available"*. Le plus
simple est [Deno](https://deno.com/) (détecté automatiquement s'il est dans
le `PATH`, aucune configuration `yt-dlp` supplémentaire nécessaire) :

```bash
curl -fsSL https://deno.land/install.sh | sh
sudo ln -sf ~/.deno/bin/deno /usr/local/bin/deno   # pour qu'il soit trouvable par tous les process (ex: PM2)
```

`requirements.txt` installe déjà `yt-dlp[default]`, qui inclut les scripts de
déchiffrement (EJS) nécessaires — pas d'étape supplémentaire côté Python.

Même avec cookies + Deno, le déchiffrement échoue parfois de façon
intermittente (observé en usage réel) ; Sona réessaie automatiquement
jusqu'à 3 fois avant d'afficher "indisponible".

## Lancer le bot

```bash
.venv\Scripts\python run.py
```

Le bot tourne en *polling* (pas besoin de serveur public / webhook). Arrête-le
avec Ctrl+C.

## Déploiement

Une fusion sur `master` lance les tests, puis — s'ils passent — le
déploiement sur le VPS : GitHub se connecte en SSH et le serveur exécute
`~/sona/deploy.sh`. La marche à suivre (clé dédiée, commande forcée dans
`authorized_keys`, empreinte du serveur, secrets du dépôt) est dans
[docs/DEPLOIEMENT.md](DEPLOIEMENT.md). Tant que les secrets ne sont pas
créés, l'étape de déploiement est ignorée avec un avertissement.

## Vérification de l'audio sans extrait officiel

Avant d'envoyer un fichier, Sona le compare à l'extrait officiel de 30 s du
morceau (empreinte acoustique) : c'est ce qui écarte les instrus, remixes et
reposts retouchés. Encore faut-il avoir un extrait — Spotify n'en sert plus
pour une bonne partie de son catalogue, et pas du tout sans identifiants API.

Quand un morceau n'en a pas, Sona va donc le chercher sur Deezer avant de
télécharger quoi que ce soit : par **ISRC** (l'identifiant de
l'enregistrement, pas du titre) quand il est connu, sinon par une recherche
« artiste titre » (Deezer ne répond plus à la syntaxe `artist:"…" track:"…"`),
sans les invités « feat. ». L'extrait et la durée ne sont repris que si le
résultat passe les mêmes contrôles que le résolveur (pas une version dérivée,
même artiste, titre assez proche, durée compatible). Sinon, rien n'est
inventé : le morceau part sans vérification, comme avant.

Sans nom d'artiste (lien Spotify dont la page publique n'a pas répondu),
aucune recherche n'est tentée : un titre seul ne prouve rien.

## Annonces (admins)

Paramètres > Gestion des accès > **Envoyer une annonce** : écris le texte dans
la conversation, relis l'aperçu, puis envoie. Le message part à tous les
utilisateurs autorisés qui ont gardé leurs notifications, et Sona renvoie le
bilan (envoyés, notifications désactivées, échecs). Quelqu'un qui a bloqué le
bot n'interrompt pas la diffusion.

**Dans l'application** (propriétaire) : Administration > **Annonces**, affichées à l'ouverture de Sona, une fois par appareil.
Trois formes : *Simple*, *Changelog* (une ligne par rubrique, puis ses nouveautés avec « • ») et *Sonadump*.

## Réglages

Dans **Paramètres**, chacun règle pour lui-même la qualité, le format, les
notifications et la **lecture automatique**. Cette dernière est active par
défaut : choisir un morceau (résultat de recherche, album, historique,
suggestion, lien collé) ouvre sa carte et envoie le son dans la foulée.
Désactivée, seule la carte s'ouvre et c'est le bouton « Écouter » qui
déclenche l'envoi — pratique pour parcourir un album sans recevoir chaque
titre.

## Sauvegardes de la base

`data/sona.db` porte les accès, la bibliothèque, l'historique et le cache des
`file_id` Telegram : la perdre, ce sont toutes les invitations à refaire et
tous les morceaux à retélécharger. Sona en fait donc une copie par jour, dans
`data/backups/` (modifiable avec `BACKUP_DIR` dans `.env`) :

- la copie passe par l'API `backup` de SQLite, qui sait copier une base
  ouverte — un `cp` pendant une écriture donnerait un fichier tronqué ;
- les fichiers sont en `600`, les 7 plus récents sont conservés ;
- la première copie part dès le démarrage si la dernière date de plus de 24 h ;
- chaque sauvegarde et chaque échec sont journalisés (`pm2 logs sona`), et un
  échec n'arrête jamais le bot.

Pour restaurer, bot arrêté : remplace `data/sona.db` par la sauvegarde
choisie, puis redémarre (`pm2 restart sona`).

## Commandes

| Commande | Qui | Effet |
|---|---|---|
| `/start` | tout le monde | Ouvre l'accueil ; hors whitelist, utilise le jeton d'invitation ou envoie une demande d'accès |
| `/search` | autorisés | Ouvre l'écran de recherche |
| `/search <requête>` | autorisés | Affiche directement le menu des morceaux trouvés |
| `@<bot> <requête>` | autorisés | Suggestions en direct au-dessus du champ de saisie (voir ci-dessous) |
| `/help` | autorisés | Revient à l'accueil |
| `/id` | tout le monde | Affiche son identifiant Telegram |
| `/invite` | admins | Crée un lien d'invitation |
| `/allow <id>` | admins | Autorise un identifiant Telegram directement |

Ces commandes sont déclarées auprès de Telegram au démarrage : elles
apparaissent dans le bouton « Menu » de la conversation (les deux dernières
uniquement pour les admins).

## Suggestions en direct (mode inline)

Sona peut afficher un **panneau de suggestions au-dessus du champ de saisie**,
rafraîchi à chaque lettre tapée — comme la recherche de GIF de Telegram. C'est
le chemin le plus rapide : on tape, on touche le morceau, c'est fini.

Ça demande une activation côté Telegram, une seule fois :

1. Ouvre [@BotFather](https://t.me/BotFather) → `/setinline`
2. Choisis ton bot
3. Entre le texte d'invite affiché dans le champ, par exemple
   `Un titre, un artiste…`

Ensuite, dans la conversation avec Sona :

- soit tu touches **« 🔍 Suggestions en direct »** sur l'écran Recherche
  (bouton « Rechercher » ou `/search`) — Telegram pré-remplit le champ et
  ouvre le panneau ;
- soit tu tapes `@<nom_du_bot> ` suivi de ta recherche, depuis n'importe
  quelle conversation.

Un morceau déjà envoyé une fois (donc présent dans le cache) apparaît
directement comme fichier audio prêt à envoyer : un seul tap et il arrive,
sans re-téléchargement. Les autres renvoient leur lien, que Sona redétecte
aussitôt pour ouvrir l'écran Morceau.

Le mode inline est soumis à la même whitelist que le reste : quelqu'un qui
n'est pas autorisé ne voit aucun résultat, juste un bouton pour demander
l'accès.

Sans cette activation, rien n'est cassé — le bouton « Suggestions en direct »
renvoie simplement une erreur Telegram, et la recherche classique (taper le
titre dans la conversation, ou `/search <titre>`) fonctionne comme avant.

## Inviter quelqu'un

Trois chemins, à utiliser dans cet ordre :

1. **Lien d'invitation.** Paramètres > Gestion des accès > « Inviter
   quelqu'un » (ou `/invite`). Le lien vaut 7 jours, en usage unique ou pour
   10 personnes. Si l'invité a **déjà une conversation ouverte** avec le bot,
   Telegram n'envoie pas toujours le paramètre du lien et son `/start` arrive
   sans jeton : il peut alors simplement **coller le lien dans la
   conversation**, Sona le reconnaît.
2. **Demande d'accès.** L'invité envoie `/start` : Sona enregistre sa demande
   et notifie les admins en message direct, avec un bouton « Autoriser ».
   Validée, la personne reçoit un message et arrive sur l'accueil.
3. **Ajout manuel.** L'invité envoie `/id` et communique le nombre affiché ;
   l'admin fait `/allow <id>`.

Un refus explique toujours sa raison (lien inconnu, expiré, déjà utilisé) —
jamais un simple « bot privé » qui laisserait croire à une panne.

## Sona web (ordinateur et téléphone)

Le dossier `web/` est servi par le serveur sur `/web/` (et peut aussi être
hébergé sur Vercel). Même compte, mêmes playlists et mêmes stats que l'app :

- **Sur ordinateur** : barre latérale, lecteur en haut, paroles et file
  d'attente en plein écran.
- **Sur téléphone** : la même allure que l'app iOS — onglets Écouter,
  Bibliothèque, Amis, Stats et Rechercher en bas, mini-lecteur flottant,
  lecteur plein écran qu'on ferme en le glissant vers le bas, menus en
  feuilles du bas, tirer pour recharger.
- **Installable** comme une vraie appli (PWA, `manifest.webmanifest` +
  `sw.js`) : sur iPhone, Safari → Partager → « Sur l'écran d'accueil » ;
  sur Android, « Installer l'appli ». Depuis l'appli installée, la connexion
  Last.fm passe par `POST /auth/lastfm/token` (le retour de Last.fm ne
  revient pas dans une appli installée sur iPhone).

Fonctions reprises de l'app : mix, radios, radio DJ et lecture automatique,
paroles synchronisées, karaoké, Sona Connect, diffusion TV/PS5, playlists
(création, import, visibilité, collaboratives), bibliothèque (titres,
albums, artistes), amis et Blend, stats, défis et badges (et classements de la semaine entre amis), récaps en story
(et [Sonadump](SONADUMP.md), le récap de l'année, avec le sosie musical),
écoute ensemble, moments, DJ vocal, minuteur de sommeil,
réglages et administration. Restent propres à l'app iOS : les
téléchargements hors ligne, les widgets, les notifications et les Live
Activities.

## Sona pour Windows

Le dossier `desktop-rs/` est l'app d'ordinateur : Sona web dans une vraie
fenêtre Windows, habillée en verre liquide (la pochette en cours en fond,
panneaux translucides). En plus du site :

- **Sona Connect** : le PC apparaît sur l'iPhone, qui peut y envoyer la
  musique et le piloter, même fenêtre fermée (Sona reste dans la zone de
  notification) ;
- **Son** (iPhone : lecteur › Son ; ordinateur : Réglages › Son) :
  égaliseur 5 bandes avec préréglages (Basses, Voix, Voiture, Casque,
  Soirée…), volume égalisé (tous les titres au même niveau), fondu entre
  les titres ; sur ordinateur, Sona reprend au démarrage le dernier titre
  à la seconde près. **Réveil musical** sur l'iPhone (vraie alarme, le mix
  du jour qui monte doucement) ;
- **iPhone, au quotidien** :
  - **minuteur de sommeil intelligent** : à l'heure dite, le titre en cours
    se termine en fondu au lieu d'être coupé ; aussi « fin du titre » et
    « fin de l'album » (lecteur › ⋯ › Minuteur de sommeil) ;
  - **widget « Titre du jour »** (écran d'accueil et écran verrouillé) : un
    appui lance la découverte du jour ;
  - **mode voiture** (accueil, lecteur › ⋯, Réglages) : écran à très gros
    boutons, et la musique qui repart en se connectant au Bluetooth de la
    voiture (choisie une fois dans Réglages › Mode voiture ; pour que ça
    marche à chaque fois, automatisation Raccourcis « Bluetooth → Mode
    voiture Sona ») ;
  - **Siri / bouton Action** : « Lance le titre du jour sur Sona », « Mets
    ma playlist Sport sur Sona », « Envoie la musique sur le PC avec Sona »,
    plus Mode voiture et Reconnaître un titre dans Raccourcis ;
  - **reconnaître un titre** (accueil, aussi sur le site et le PC) : le
    micro écoute 8 s, le serveur identifie l'extrait (service de Shazam,
    bibliothèque `shazamio`, sans clé ni compte Apple) et le retrouve dans
    Sona ; il est rangé dans la playlist « Entendu dehors ».
- **État de Sona** (Réglages → État de Sona) : serveur, lecture, Sona
  Connect et, sur Windows, télécommande, Stream Deck, Discord, raccourcis,
  paroles et iPhone — chacun en vert, orange ou rouge, avec la raison ;
- **Appareils** (app iPhone : bouton en haut à gauche ; site : menu ou
  en-tête) : le PC s'y inscrit tout seul et y reste, même éteint (on peut
  le renommer). Un appui dessus et l'iPhone le pilote, d'où qu'on soit
  (pas de QR code, pas besoin du même Wi-Fi) : lecture, position, volume,
  j'aime, aléatoire, répéter, et sa file « À suivre ». Pendant qu'on le
  pilote, l'écran verrouillé de l'iPhone montre le titre du PC (et ses
  boutons le pilotent), les boutons de volume règlent le PC, un titre
  touché se lance sur le PC, et Siri (« Pause Sona », « Titre suivant
  Sona ») ou l'action « Piloter mon PC » (Raccourcis, bouton Action) aussi,
  tout comme le widget « Mon PC » (⏮ ⏯ ⏭ sur l'écran d'accueil) et les
  commandes « Lecture/pause » et « Suivant sur mon PC » du Centre de
  contrôle ;
- **télécommande du téléphone**, à la Cider Remote : un QR code dans l'app,
  le téléphone le scanne et pilote le PC sur le Wi-Fi (pochette, paroles,
  file, recherche) ;
- mini-lecteur toujours au premier plan, boutons dans l'aperçu de la barre
  des tâches, touches multimédia du clavier, lancement avec Windows.
- **Sona sur l'iPhone**, comme CordLauncher : l'app installe Sona sur
  l'iPhone avec ton compte Apple (câble ou Wi-Fi), la met à jour et la
  renouvelle avant qu'elle expire ;
- recherche de mises à jour (Windows et iPhone) et **plugin Stream Deck**.

L'installateur `.exe` est fabriqué par GitHub Actions (workflow
`windows-rust.yml`) et publié dans la version « Sona pour Windows » du dépôt.
Détails, sécurité de la télécommande et développement :
[desktop/README.md](../desktop/README.md) et [desktop-rs/README.md](../desktop-rs/README.md).

### Clips (lecteur plein écran)

Le lecteur web (navigateur, appli installée, app Windows) lit le **clip officiel** du titre en cours : bouton
« Clip » en haut à droite (sur téléphone, dans la barre du bas), touche `K`, ou « Voir le clip » dans le menu ⋯ du
titre. L'image peut aller jusqu'à la 4K. Le lecteur garde le son du clip pour les dialogues et les introductions,
puis utilise le morceau de Sona sur les passages reconnus. « Quitter le clip » (`K` à nouveau) reprend le morceau
à la position correspondante.

Le choix est gardé : les titres suivants démarrent directement sur leur clip quand ils en ont un (le titre d'après est
cherché à l'avance), et se lisent normalement sinon. Rien n'est cherché ni chargé tant qu'on n'a pas choisi le clip, ni
dans un onglet caché ou un lecteur fermé. Aller voir les paroles, les crédits ou la file ne coupe pas le clip.

Côté navigateur, le son du clip est lu par le même `<audio>` que d'habitude, donc barre de progression, file d'attente,
titre suivant, égaliseur et écoutes comptées fonctionnent comme avant. L'image est une `<video>` muette asservie à
l'horloge de l'audio (les deux viennent du même clip) : saut quand elle s'écarte de plus de 0,35 s, rattrapage de
vitesse (±12 % au plus) sinon, pause avec l'audio. Si l'image ne charge pas, le son continue ; si c'est le son qui ne
charge pas, le morceau reprend. Le clip ne se lance que sur l'appareil qui joue (pas en télécommande ; en écoute entre potes, les invités suivent le pilote).

**Image qui tarde ou qui se fige.** L'appli surveille l'image : si le son du clip joue depuis 7 s sans que l'image soit
arrivée, elle la redemande ; si l'image s'arrête alors que le son avance (plus d'avancée pendant 2,5 s), elle saute à la
position du son, puis redemande la vidéo si ça ne suffit pas. Au bout de 5 redemandes elle abandonne l'image (le son
continue, avec un message). Plus besoin de passer au titre suivant et de revenir.

**Passer du clip au morceau (et inversement)** garde l'endroit où on en est, au décalage du clip près (celui des paroles,
voir plus bas) ; si on arrive dans les 3 dernières secondes de l'autre version, elle repart du début. Le **volume** reste
réglable devant le clip (ordinateur : sous les commandes ; téléphone : sa rangée habituelle).

**Le son de Sona dans le clip.** Pendant un clip, le son est celui de YouTube là où le clip a autre chose que le morceau (intro
parlée, sketch, fin) et celui de Sona là où c'est le morceau. Quand tu regardes un clip, le serveur télécharge le son du clip et le
morceau, les compare par empreinte (chromaprint, comme pour vérifier les sources), retrouve où le morceau commence dans le clip et
fabrique **un seul fichier son de la durée du clip**, qui passe de l'un à l'autre en fondu de 0,15 s
(`GET /stream/{source}/{id}/clip-mix`, gardé dans `clips_cache_dir`, une fois par clip et par qualité d'écoute).
Le mélange en **FLAC** évite une nouvelle compression avec perte. Il conserve la fréquence du morceau quand elle est connue
et jusqu'à 24 bits en stéréo. Les routes `clip`, `clip-audio` et `clip-mix` reçoivent la qualité audio dans `q`
(`best` par défaut, `standard` ou `lossless`). Les mélanges issus de la bibliothèque locale restent réservés aux administrateurs.
La préparation prend quelques dizaines de secondes.
Le clip démarre tout de suite avec le son de YouTube, puis l'appli passe au son mélangé au même endroit (la fiche du clip dit
`mix: "pending"`, `"ready"` ou `"none"` quand le morceau ne se retrouve pas dans le clip). Les paroles se calent toutes seules sur
l'arrivée du morceau (`shift` de la fiche) ; un réglage ± fait à la main passe avant, tant que ce calage ne change pas (réglé avant que le serveur ait trouvé l'intro, il est oublié). « Infos sur le clip » dit où en est le mélange (actif, avec la part du clip en son de Sona, en préparation, ou pourquoi il n'a pas eu lieu : morceau introuvable, son du clip non téléchargé, autre version…) ; une panne passagère est retentée au bout de 10 minutes. La ligne « En ce moment » dit ce qu'on entend (Sona, ou YouTube hors du morceau). Un mélange déjà fabriqué est annoncé dès la fiche du clip : il joue dès la première seconde. Des bruitages posés sur la musique du clip n'interrompent pas le son de Sona (ils sont perdus pendant ce temps : jusqu'à 30 s d'écart sont comblés). Limites : un seul décalage par clip (un sketch
au milieu qui décale la suite n'est repris que sur le plus long passage), précision d'environ un dixième de seconde, pas d'égalisation
du volume entre les deux sons.

**Ce n'est pas le bon clip ?** Le propriétaire peut coller le lien de la bonne vidéo YouTube (menu « ⋯ » du lecteur :
« Choisir un autre clip (lien YouTube) », ou « Choisir le clip » quand il n'y en avait aucun). `POST
/tracks/{source}/{id}/clip/url` `{"url": …}` (propriétaire seulement) accepte watch, youtu.be, shorts, embed, live,
music.youtube.com ou l'identifiant seul, lit son titre chez YouTube (avec les cookies du serveur ; s'il n'y arrive pas, le lien est gardé avec un titre générique et c'est la lecture qui dira s'il ne passe pas), et la retient à la place du clip trouvé (gardée en base,
plus de recherche pour ce titre).

**Fichiers de la personne.** Les envois, les exclus (« Prohibé »…), les CD et la musique locale n'ont pas de clip (voulu).

**La page Clips et les clips d'un album** (`web/vitrine.js`). La page « Clips » (`#/clips`) propose des clips à la une qui
défilent, des mixes faits uniquement de clips (comme ceux de l'accueil : le moment, tes titres, les nouveautés, un artiste)
et trois rubriques : les titres les plus écoutés sur Sona ces derniers jours (classés), ceux que tu écoutes le plus, et les
sorties récentes de tes artistes. En bas d'un album ou d'un single (pas d'une playlist), au-dessus de « Autres versions »,
la section « Clips de l'album » montre ses clips ; la page d'un artiste a aussi son rayon « Clips ». Dans les listes, une
petite icône marque les titres dont le clip est déjà connu.
`GET /clips/home`, `GET /clips/album/{source}/{id}` et `GET /clips/artist/{source}/{id}` répondent tout de suite avec les
clips connus, cherchent les autres en tâche de fond (deux à la fois) et disent combien il en reste (`pending`) : l'appli
redemande tant qu'il en reste. `POST /clips/which` `{"items": [{source, source_id}], "hunt"}` dit lesquels ont un clip ; la
fiche du titre vient toujours de la source, jamais de l'appli (le clip retenu est le même pour tous les comptes).

**File de clips terminée.** Si la lecture automatique est activée et qu'un clip joue sur le dernier titre, la suite est
choisie parmi les titres proches qui ont un clip.

**Regarder à plusieurs.** Dans une écoute entre potes, quand le pilote regarde le clip, les invités y passent aussi (`clip`
dans l'état de la session) ; il le quitte, ils reprennent le morceau. Leur réglage personnel n'est pas touché.

**Stations publiques.** Tout le monde entend la même chose au même moment : pendant une station il ne reste que la pause (pas
de barre de temps, de précédent, de suivant, d'aléatoire, de répétition ni de clip). Passer un titre se vote.

Côté serveur (`app/services/clips.py`, `app/api/routers/clips.py`) :

- `GET /tracks/{source}/{id}/clip?h=1080` renvoie le clip retenu (cherché avec tous les artistes crédités du titre) (`available`, `video_id`, `kind`, `video_path`, `audio_path`…).
  Dès qu'un
  clip est connu, le serveur **prépare l'image et le son en tâche de fond** à la hauteur `h` (extraction `yt-dlp`, ou
  téléchargement quand le relais direct est en échec) : quand l'app demande l'image, elle est prête. La
  première fois, il est cherché sur YouTube Music (type « clip officiel », ou chaîne de l'artiste), jamais un live, un
  remix, une reprise, une vidéo de paroles ni une copie de fan. Un clip plus court que l'album est accepté jusqu'à la
  moitié du morceau (le clip est souvent monté sur la version single). « Aucun clip » est une réponse normale (retentée au
  bout de 6 h) ; une recherche qui échoue (réseau, YouTube) ne l'est pas : retentée au bout d'une minute. Dans les deux
  cas la réponse porte `reason` et `notes`, que le propriétaire lit dans « Pas de clip : pourquoi ? » (menu ⋯). Si un clip est trouvé mais que son son ne vient pas, le menu devient « Clip illisible : pourquoi ? » et donne le code HTTP et le message du serveur.
  Résultat gardé dans `clip_sources`. 60 recherches par 10 minutes et par compte (hors administrateurs).
- `GET /stream/{source}/{id}/clip.mp4?h=1080` relaie l'image avec prise en charge de `Range` et du jeton dans l'adresse.
  `h` vaut 360, 480, 720, 1080, 1440 ou 2160 (1080 par défaut). Jusqu'à 1080p, Sona privilégie le H.264 en MP4.
  À 1440p et 2160p, Sona choisit la plus haute résolution disponible sous le plafond demandé, avec une préférence pour le VP9
  à résolution égale. Si le navigateur refuse de décoder la piste, il réessaie en 1080p. Le menu « Qualité de l'image »
  affiche aussi les dimensions reçues. L'app demande le 1080p en « Automatique » (et 480 si la personne a activé l'économiseur
  de données du navigateur) : 1440p et la 4K se choisissent dans le menu, le temps de chargement est bien plus long quand
  le serveur doit télécharger le fichier.
- `GET /stream/{source}/{id}/clip-audio?h=1080` : le relais du son (M4A/AAC, sinon la meilleure piste disponible,
  `Range` compris, même jeton). `h` est la même hauteur que celle de l'image : l'image et le son sortent d'**une seule
  extraction** `yt-dlp` (format `(image)+(son)`), partagée entre les deux routes.
- **Repli : le clip téléchargé.** YouTube refuse souvent le relais direct d'une adresse depuis un serveur (la route répond
  alors 502 « Le flux du clip est interrompu »). Dans ce cas, et pour 30 minutes, le clip est téléchargé par `yt-dlp`
  lui-même, avec le même plafond de résolution qu'en direct, **jusqu'à 2160p**. En direct comme en repli, un client YouTube
  qui n'offre que du 360p ne suffit pas : les suivants sont essayés avant de s'en contenter. Le relais direct écarte les flux
  découpés (HLS), qu'il ne sait pas transmettre, et le son se télécharge dans sa propre file, sans attendre l'image. Le serveur conserve chaque résolution
  séparément dans `data/clips/` (`CLIPS_CACHE_DIR`), puis la sert depuis le disque avec `Range`. Le son (quelques Mo) arrive
  en quelques secondes, l'image (des dizaines de Mo) un peu plus tard : l'app affiche « Chargement du clip… » sur la
  pochette. Les clips les moins récemment regardés sont supprimés au-delà de `CLIPS_CACHE_MAX_MB` (3072 par défaut).
- Les adresses de YouTube sont liées à l'IP du serveur, d'où le relais : **la vidéo et le son passent par le serveur**
  (environ 15 à 30 Mo par minute en 1080p). Même cascade de clients `yt-dlp` et mêmes cookies que l'audio ; une seule
  extraction à la fois.
- `POST /tracks/{source}/{id}/clip/wrong` (propriétaire) : « Mauvais clip ? ». Ce clip n'est plus jamais proposé pour
  ce titre (`rejected_clips`), un autre est cherché.

Pas dans cette version : l'app iOS, la TV et le Quest (le web en est la seule interface), les titres des fichiers
envoyés, de la musique locale et des exclus (aucun clip à retrouver), ni le 4K (YouTube ne le sert pas en H.264). Le
serveur Rust relaie ces routes à Python (elles ne sont pas encore portées).

### Diffusion sur la TV ou la PS5 (appli YouTube de l'écran)

L'écran s'associe une fois avec le code affiché par YouTube (Paramètres → Associer avec un code TV). Tant qu'il est
choisi, un titre lancé dans Sona part dessus, à la même seconde ; la barre, le mini-lecteur, la page « Appareils »
(paroles et file comprises) et les raccourcis le pilotent. De la musique lancée ici arrête la diffusion.

- Interface : `web/diffusion.js` (chargé avant `app.js`). La file de Sona fait foi : ses changements partent à l'écran
  (`PUT /tv/{id}/queue`), et Sona suit l'écran quand il avance tout seul.
- Serveur : `rust/src/tv_cast.rs` et `app/services/tv_cast.py`, au même comportement. Dix titres d'avance sur l'écran,
  complétés au fil de la lecture même téléphone en veille ; écran fermé signalé au lieu d'envoyer dans le vide.
- Les diffusions sont en mémoire : après un redémarrage du serveur, l'écran finit sa file mais il faut appuyer sur
  lecture dans Sona pour reprendre la main.
- Tests : `tests/test_tv_cast.py`, `cargo test tv_cast`, `node tests/ui/diffusion.mjs`. Tous contre un faux écran : le
  protocole de YouTube n'est pas documenté, un essai sur une vraie TV reste nécessaire après un changement.

### Lecteur plein écran : immersion et raccourcis

Le code est dans `web/lecteur.js` et `web/lecteur.css` (chargés avant `app.js`, comme `clips.js`).

- **Mode immersif** : touche `H`, bouton « œil barré » en haut à droite, ou double clic sur l'image. Tout s'efface en fondu
  (barre du haut, onglets, titre, barre de lecture, boutons, curseur de la souris et boutons de la fenêtre de l'app Windows) :
  il ne reste que le clip, ou les paroles. Il se cache tout de suite quand on l'allume, puis revient au moindre mouvement de
  souris (plus de 4 px), à un appui sur une touche ou à un toucher, et se recache après 3 s de lecture. **Jamais en pause**.
  Sur ordinateur il passe aussi la page en plein écran (API Fullscreen) ; sans cette API (iPhone) seule l'interface se
  cache. `Échap` sort d'abord de l'immersion, puis ferme le lecteur ; sortir du plein écran avec `Échap` sort aussi de l'immersion.
- **Titre qui s'annonce** : quand le morceau change pendant que tout est caché, son titre et sa pochette s'affichent quelques
  secondes en bas à gauche (en haut sur téléphone), sans ramener l'interface.
- **Mode cinéma** (réglage du style immersif, app Windows) : dans les styles immersifs et devant un clip, les commandes
  s'effacent après 4 s sans mouvement. C'est la même mécanique, sans le plein écran.
- **Format de l'image du clip** : bouton « format » en haut à droite ou touche `Z` ; *Auto* (défaut), *Adapter*, *Remplir*,
  *Étirer*, gardé d'une fois sur l'autre (`sona.clipFit`). En *Auto*, l'image remplit l'écran sauf si sa forme s'en écarte de
  plus de 25 % en largeur manquante ou 30 % en trop (clip vertical, presque carré, 4:3, ultra-large) : on la voit alors
  entière. Un clip volontairement renversé ou tourné n'est jamais « corrigé ».
- **Mode carte** (ordinateur) : bouton en haut à droite du lecteur, menu « ⋯ » ou Réglages › Lecture (`sona.clipSides`).
  *Automatique* (défaut) : en carte seulement quand le clip ne remplit pas l'écran (des bandes sur les côtés ou en haut et en
  bas) ; *Carte* : tous les clips ; *Sans carte* : aucun. Le bouton passe de la carte au plein écran et inversement.
  Les bandes noires incrustées dans la vidéo sont retirées après quelques secondes : sur les côtés (clip carré ou vertical
  livré en 16:9), le clip est alors traité comme une image étroite ; en haut et en bas, seulement sur la carte.
  **En carte** : la carte reste sous la barre du haut ; l'image entière aux coins ronds, à sa forme exacte, posée sur le fond animé de Sona qui prend en direct
  les couleurs du clip (style « Liquide » à la place du « Maillage »). La carte et son halo battent avec les basses : le son
  est écouté sur une copie (`captureStream`), sans passer par l'égaliseur ; là où le navigateur ne sait pas la donner, le fond
  suit seulement l'image. **Commandes devant un clip** (avec ou sans carte) : le nécessaire, centré en bas (dans la carte, ou
  dans la place à gauche de la colonne) ; titre, artiste, barre, boutons, curseur de volume au survol. **Sans carte, image en
  réduit** : l'image garde toute sa hauteur et les couleurs de ses bords continuent jusqu'à ceux de
  l'écran ; étroite, elle est au centre, ou à gauche quand la colonne est à côté.
- **Onglets devant un clip** (ordinateur) : « Paroles », « Crédits » et « À suivre » ouvrent leur colonne à côté de l'image
  sans quitter le clip. Retoucher « Paroles » les cache ; retoucher « Crédits » ou « À suivre » revient aux paroles.
  Sur téléphone, la scène prend la forme de l'image (un clip vertical y est plus haut).
- **Ambiance** : deux choses. Le halo (autour de la carte, ou dans les bandes) suit **chaque image de la vidéo**
  (30 par seconde au plus ; une miniature de 64 × 36 est dessinée, aucun pixel n'est lu). La force du voile derrière les
  textes, plus marqué sur une scène claire que sur une scène sombre, est mesurée 4 fois par seconde sur 32 × 18 pixels.
  Figée sur la dernière image en pause ; coupée quand l'onglet est caché, sur téléphone, avec l'économiseur de données ou une batterie sous 20 % non
  branchée ; coupée à la main avec `sona.ambient = "0"` (le réglage « Lecteur » viendra). L'image est lue en CORS pour que le
  navigateur laisse lire ses couleurs ; si le serveur ne répondait pas en CORS, elle se lit sans et l'ambiance s'éteint.
  Rien ne quitte l'appareil. La couleur d'accent des commandes reste blanche : lisibilité d'abord.
- **Image dans l'image** : bouton ou touche `I` (ordinateur, navigateurs qui savent le faire ; masqué sinon). La vidéo (muette)
  flotte au-dessus des autres fenêtres, le son reste celui de l'appli et ses commandes (lecture, suivant, précédent, saut) sont
  celles de `mediaSession`. Le lecteur peut être fermé : la fenêtre continue, et change de clip avec le titre ; elle se ferme
  quand le titre n'a plus de clip. Chrome la propose aussi tout seul quand on quitte l'onglet (action `enterpictureinpicture`).
  Pas sur téléphone (la disposition y est refaite à chaque rendu, ce qui retirerait la vidéo de la page).
- **Gestes sur le clip (téléphone)** : un toucher masque l'interface (immersif), un second la ramène ; un double toucher à gauche
  / à droite saute de −10 s / +10 s avec une pastille « ±10 s ». Le balayage horizontal sur l'image change toujours de titre et
  le balayage vers le bas ferme le lecteur : on n'y a pas ajouté de saut ni de volume au glissement, qui se marcheraient dessus
  (et iOS ne laisse pas la page régler le volume).
- **Qualité de l'image** (menu « ⋯ » du lecteur ou Réglages › Lecture) : Auto (1080p, 480p en économiseur de données), 360p, 480p, 720p, 1080p, et 1440p / 2160p si le navigateur lit le VP9.
  Seule l'image se recharge, à la même position ; le son du clip, lui, ne change pas en cours de titre (le titre suivant prend le nouveau choix).
- **Infos sur le clip** (menu « ⋯ ») : titre de la vidéo, chaîne, type (clip, live, visualizer…), durée, taille de l'image reçue, lien « Voir sur YouTube ».
- **Réglages › Lecture › Lecteur plein écran** : clip d'office, paroles sur le clip, ambiance, mode cinéma, format, fond et qualité de l'image, et « Réinitialiser le lecteur »
  (tout reste sur l'appareil ; les décalages par titre ne sont pas touchés).
- **Raccourcis** (`?` pour les voir, rangés par famille) : `Espace` lecture/pause, `←`/`→` ±10 s, `N`/`P` titre suivant/précédent,
  `↑`/`↓` volume (lecteur ouvert, 5 % par appui, 10 % avec Maj), `M` muet (le volume d'avant revient, le réglage gardé
  n'est pas écrasé), `L` paroles, `C` crédits, `Q` à suivre, `K` clip, `T` paroles du clip (à côté de l'image → une ligne → masquées), `H` immersif, `F` plein écran.
  `C` reste réservé aux crédits : le clip a `K`.

### Paroles : sous-titres du clip, romanisation, traduction, extrait à partager

Le bouton « ⋯ » du panneau « Paroles » (et l'entrée « Paroles du clip » du menu « ⋯ » du lecteur) ouvre la feuille **Paroles** :

- **Paroles pendant le clip** : trois façons, au choix (touche `T`, onglet « Paroles » pour les montrer ou les cacher, feuille Paroles, Réglages). Par défaut
  sur ordinateur, **les vraies paroles** : la colonne de l'onglet « Paroles » (ligne chantée remplie mot à mot, lignes qui défilent,
  toucher une ligne y emmène le clip, romanisation / traduction) passe par-dessus le clip, à droite, sur un dégradé sombre ; les
  commandes restent à gauche. Sur téléphone (pas la place), ou au choix, **une seule ligne** en sous-titre, remontée au-dessus
  des commandes et redescendue quand l'interface se cache. Ou **masquées** (`sona.clipLyr` = `panel` par défaut, `subs`, `off`). Le son du clip n'a pas la chronologie du titre
  (intro, version différente) : un **décalage propre au clip**, par pas de 0,5 s, est gardé par titre (`sona.clipLyrOffset.<titre>`) et ne touche
  pas au décalage de l'onglet « Paroles ». Une ligne ne reste pas plus de 9 s à l'écran (passage instrumental). Ni lecture ni calcul
  quand le clip ne joue pas ou que l'onglet est caché.
- **Romanisation** (hangul, cyrillique, kana sans kanji) : calculée sur l'appareil. Approximative (pas d'assimilation entre syllabes en coréen) ;
  une ligne avec des kanji n'est pas romanisée plutôt que fausse. Proposée seulement si 40 % des lignes s'y prêtent.
- **Traduction** : par le traducteur intégré du navigateur (API `Translator` + `LanguageDetector`, Chrome / Edge récents), donc sur l'appareil :
  les paroles ne sont envoyées à aucun service. Masquée ailleurs. La langue cible est celle du navigateur ; le modèle peut se télécharger la première fois.
  Le choix (`sona.lyrAlt`) vaut pour le panneau et les sous-titres, où la seconde ligne s'affiche sous la première.
- **Carte d'un extrait** : jusqu'à 6 lignes au choix, image 1080 × 1350 dessinée sur l'appareil (pochette, titre, artiste, signature),
  partagée par le menu de partage du système, sinon enregistrée. Sans accès à la pochette (CORS), la carte est faite sans elle.
- **Chercher avec un autre titre** : quand aucune parole n'est trouvée, on peut relancer la recherche avec un titre ou un artiste
  réécrit ; le résultat est gardé sur l'appareil.

Le serveur n'a pas changé : l'analyse des LRC (`tests/test_lrc_formats.py`) couvre minutes sans zéro, fractions à 3 chiffres ou avec `:`,
fins de ligne Windows, BOM, métadonnées, lignes vides et `[offset:]`.

## API (backend pour une app iPhone)

En plus du bot Telegram, Sona expose une API HTTP privée qui réutilise les
mêmes providers (Deezer/Apple/Spotify/YouTube), le même résolveur, le même
pipeline de téléchargement + vérification acoustique, et la même base
SQLite — pensée pour servir de backend à une app iOS façon Spotify. Usage
strictement **personnel** : pas de whitelist ni d'invitations comme le bot,
un seul jeton fixe protège toutes les routes, et un seul « utilisateur »
(`API_USER_ID`, `1` par défaut) porte la bibliothèque, l'historique et les
réglages.

**Ne l'expose pas publiquement sans y réfléchir** : comme le bot, elle
télécharge l'audio depuis YouTube/SoundCloud, ce qu'Apple n'autorise pas sur
l'App Store — un usage privé (build Xcode ou TestFlight perso) n'a pas ce
souci.

### Lancer l'API

```bash
copy .env.example .env   # si ce n'est pas déjà fait pour le bot
```

Renseigne `API_TOKEN` dans `.env` (génère-le par exemple avec
`python3 -c "import secrets; print(secrets.token_urlsafe(32))"`) puis :

```bash
.venv\Scripts\python run_api.py
```

Par défaut elle n'écoute qu'en local (`API_HOST=127.0.0.1`, `API_PORT=8000`) ;
expose-la via un reverse proxy HTTPS (nginx/Caddy) plutôt que directement sur
`0.0.0.0`. `BOT_TOKEN` n'est pas nécessaire pour la faire tourner seule — elle
partage juste `data/sona.db` avec le bot si les deux tournent en parallèle.
Toutes les routes (sauf `/health`) exigent l'en-tête
`Authorization: Bearer <API_TOKEN>`. La doc interactive (Swagger) est sur
`/docs` une fois l'API lancée.

| Route | Effet |
|---|---|
| `GET /search?q=…` | Recherche (Deezer → iTunes → YouTube Music, comme le bot). Renvoie un `query_id` à repasser avec `offset` pour paginer. |
| `POST /resolve` | Résout un lien Deezer/Spotify/Apple Music/YouTube collé dans l'app (`{"text": "…"}`). |
| `GET /search/artists\|albums?q=…` | Recherche d'artistes (tolérante aux fautes, repli YouTube Music) ou d'albums. |
| `GET /tracks\|albums\|playlists\|artists/{source}/{id}` | Fiche détaillée (et sous-routes `/top-tracks`, `/albums`, `/related`, `/radio` pour un artiste). |
| `GET /browse/radios`, `GET /radios/{id}/tracks` | Radios thématiques Deezer triées à la main ; chaque appel à `/tracks` est un nouveau tirage. |
| `GET /lyrics?title=&artist=&album=&duration=&refresh=` | Paroles de la meilleure source ([LRCLIB](https://lrclib.net), NetEase, Musixmatch avec `MUSIXMATCH_TOKEN`), vérifiées sur le titre, l'artiste et la durée (±2 s) : mot par mot quand elles existent (`words`, avec `time` et `end`), sinon ligne par ligne, sinon brutes. `sync` (`word`, `line`, `none`), `source` et `language` (ISO 639-1) disent ce qu'on a eu. Gardées en base, absences comprises ; `refresh=true` cherche de nouveau. 404 si inconnues. |
| `POST /me/playlists/import` (`{"url": …}`) | Importe une playlist Deezer, Spotify, Apple Music, YouTube / YouTube Music ou SoundCloud (playlist ou likes publics) en tâche de fond : chaque titre est rapproché de Deezer (ISRC, titre, artiste, version, durée). |
| `GET /me/playlists/{id}/import?status=` | Rapport d'import titre par titre : `found` (sûr), `uncertain` (retenu, à vérifier : durée un peu différente, titre approchant, pas d'équivalent au catalogue), `missing` (introuvable), avec la raison. |
| `POST /me/playlists/{id}/import/{item}` | Corrige un titre : `{"action": "accept"}`, `"remove"`, `"replace"` (+ `track` choisi dans la recherche) ou `"link"` (+ `url` YouTube / SoundCloud ; pour un admin, sur un titre du catalogue, le lien devient sa source audio comme « Choisir la source » du diagnostic). |
| `POST /me/playlists/{id}/sync` | Resynchronise : relit la playlist d'origine et n'ajoute que les nouveaux titres (corrections et ordre gardés). Se fait aussi tout seul une fois par jour. |
| `POST /me/shares` · `GET /me/shares` · `DELETE /me/shares/{token}` | Liens de partage d'un titre, d'un album ou d'une playlist Sona (`{"kind", "source", "id", "expires_in_hours"}`, sans expiration par défaut) : jeton aléatoire de 128 bits, révocable, vues comptées. L'adresse vient de `SHARE_BASE_URL`. |
| `GET /s/{token}` (public) | Page en lecture seule : pochette, titres, extraits officiels de 30 s (redirigés vers Deezer par `/s/{token}/preview/{n}`, jamais servis par Sona), aperçu Open Graph pour les messageries, boutons « Ouvrir dans Sona » (site `SONA_WEB_URL`, app `encre://share`, bot `t.me/<bot>?start=s_<jeton>`). `noindex`, CSP stricte, 120 visites / 5 min par adresse. Expiré ou révoqué : 410. |
| `GET /shares/{token}` | Lien reçu, ouvert par un membre dans Sona (contenu et titres). |
| `POST /plays` · `GET /plays/recent` | Écoutes terminées envoyées par l'app (moitié du titre ou 4 min, comme Last.fm), par lots, doublons ignorés. |
| `GET /stats?period=day\|week\|month\|year\|all&offset=0&tz=Europe/Paris` | Stats d'écoute façon Wrapped pour n'importe quelle période : écoutes, minutes, tops artistes/titres/albums, courbe, heures, jours, découvertes, série de jours. |
| `GET/POST /stats/import/lastfm` | Import (en tâche de fond, reprise automatique) de l'historique Last.fm de `LASTFM_USER` — nécessite `LASTFM_API_KEY`. |
| `GET /auth/config` · `POST /auth/lastfm` · `GET/PUT /auth/me` · `POST /auth/logout` | Connexion de l'app avec Last.fm (`LASTFM_API_KEY` + `LASTFM_API_SECRET`) : un nouveau compte attend la validation d'un admin ; les pseudos de `ADMIN_LASTFM_USERS` (par défaut `LASTFM_USER`) sont acceptés d'office. Chaque compte a ses propres bibliothèque, historique, réglages et stats ; ses écoutes peuvent aussi partir sur son profil Last.fm. |
| `POST /auth/link-legacy` | Rattache un ancien compte Last.fm (bibliothèque, playlists, historique) au compte Sona connecté, après autorisation Last.fm. Les jetons Supabase (compte Sona) sont acceptés quand `SONA_ACCOUNTS_URL` et `INTERNAL_API_SECRET` sont réglés ; voir `docs/INTEGRATION_SERVEUR_MUSIQUE.md`. |
| `GET /admin/accounts` · `POST /admin/accounts/{id}/approve\|reject\|promote\|demote` | Panel d'admin : accorder, refuser/révoquer l'accès, droits d'admin. Chaque nouvelle demande est signalée aux admins du bot Telegram. |
| `GET /stream/{source}/{id}?quality=&format=` | Télécharge (si besoin), vérifie l'audio contre l'extrait officiel et sert le fichier — avec support des requêtes `Range`, pour qu'`AVPlayer` puisse lire en streaming. Le fichier est conservé sur disque (`data/stream_cache/`) pour les lectures suivantes. |
| `GET/POST/DELETE /library/{kind}` | Bibliothèque (`track`/`album`/`artist`). |
| `GET /home/mood?tz=&lat=&lon=` | Mix « selon le moment » : l'humeur d'après l'heure, le jour (vendredi et samedi soir : soirée) et, si la position est donnée, la météo (Open-Meteo, gratuit, position arrondie et non gardée) — pluie, neige, grand soleil, ciel gris, nuit, matin… Carte sur l'accueil (web, iPhone). |
| `POST /recognize` | « Reconnaître un titre » : l'extrait enregistré (corps brut : WAV, M4A, WebM…) est converti par ffmpeg, identifié par le service de Shazam (`shazamio`) et retrouvé dans le catalogue. Réponse `{found, track}`. |
| `GET /discover/radio/{source}/{artist_id}?artist=` | « Si tu aimes ce titre… » : radio d'artistes proches que tu n'as jamais écoutés (titres phares, mélangés artiste par artiste). Dans le menu de chaque titre. |
| `GET /home/daily` | Titre du jour : une découverte (artiste proche de tes favoris, sinon ton mix du jour), la même toute la journée. Carte sur l'accueil (web, iPhone) et notification le matin sur l'iPhone. |
| `GET/POST/DELETE /me/public-link` · `GET /p/{lien}` · `GET /p/{lien}/now` | Page publique « J'écoute » : un lien secret (à mettre sur un profil Discord, Instagram…) qui montre en direct le titre en cours, sinon la dernière écoute. Rien n'apparaît quand « Partager mon écoute » est coupé ; changer de lien ou le supprimer coupe l'ancien. Réglages → Page « J'écoute » publique. |
| `GET/DELETE /history` | Historique. |
| `GET/PUT /settings` | Qualité, format, lecture automatique. |

## Tests

```bash
.venv\Scripts\python -m pytest
```

Ils tournent aussi sur GitHub (`.github/workflows/tests.yml`) à chaque *pull
request* et sur `master`, sous Python 3.12 comme le VPS.

Les tests couvrent la détection de liens (Deezer/Spotify/Apple Music/YouTube),
le cycle de vie des invitations et des demandes d'accès (y compris la
migration d'une base créée par une version antérieure), la sélection du
meilleur résultat YouTube pour un morceau, la cascade de recherche
Deezer → iTunes → YouTube Music, la gestion des fichiers téléchargés, la
détection d'une cascade de téléchargement entièrement bloquée par le mur
anti-bot, la vérification de session YouTube (copie temporaire du fichier de
cookies, lecture de `"LOGGED_IN"`) et le tri des avertissements de `yt-dlp`.
Les providers et le pipeline de téléchargement ont été vérifiés manuellement
en conditions réelles pendant le développement (recherche Deezer, résolution
YouTube Music, téléchargement + tag ffmpeg/mutagen, lecture/écriture SQLite) —
voir la session de build pour le détail, aucun test automatisé ne fait
d'appel réseau réel pour rester rapide et déterministe en CI.

## Limitations connues

- **Playlists** : les playlists Deezer et YouTube s'ouvrent (gabarit Album,
  avec pagination et « Tout écouter »). Les autres (Spotify, Apple Music,
  SoundCloud, likes SoundCloud) ne s'affichent pas telles quelles : le bot
  propose de les importer dans les playlists Sona (`/importer <lien>`,
  `/playlists`), avec un rapport de ce qui est sûr, à vérifier ou
  introuvable.
- **Recherche de la source** : si aucun résultat YouTube ne ressemble
  suffisamment au morceau (titre *et* durée), Sona préfère annoncer « Aucune
  source audio trouvée » plutôt que d'envoyer un autre morceau. Sur un titre
  rare, essayer une autre version (album, live) aboutit souvent.
- **yt-dlp se périme vite** : YouTube change régulièrement ses mécanismes
  anti-bot, ce qui casse les vieilles versions de `yt-dlp` (erreur type *"The
  page needs to be reloaded"*). Si l'audio devient indisponible partout,
  commence par `pip install -U yt-dlp`.
- **"Sign in to confirm you're not a bot" en hébergement VPS** : voir la
  section Cookies YouTube ci-dessus — quasi systématique depuis une IP de
  datacenter tant qu'aucun `cookies.txt` n'est fourni.
- **Qualité audio** : "Meilleure disponible" vs "Standard (débit réduit)"
  changent réellement le flux demandé à YouTube ; il n'y a pas de FLAC ou de
  qualité supérieure à ce que YouTube fournit (cohérent avec la contrainte du
  brief : ne jamais inventer une qualité qui n'existe pas côté source).
- **État de navigation en mémoire** : la pile de navigation par utilisateur
  vit en RAM (pas en base). Un redémarrage du bot ramène chaque utilisateur à
  l'écran d'accueil au prochain clic — acceptable pour un usage privé à
  quelques utilisateurs.

## Musique locale (lossless)

Renseigne `LOCAL_MUSIC_DIR` (dossier existant sur le serveur) puis appelle
`POST /local/scan` : les fichiers FLAC, ALAC, WAV, AIFF, MP3… sont indexés
(tags, pochette, vraie qualité) et servis tels quels par `/stream/local/{id}`.
Avec la qualité « Lossless », un titre d'une autre source est remplacé par ton
fichier quand il existe (même ISRC, ou même artiste et titre).

## Personnalisation

Réglages > Apparence : la couleur d'accent, la teinte de la pochette sur les pages d'album, la forme des coins (arrondies ou nettes) et le menu (rail qui s'ouvre au survol, ou toujours ouvert). Les choix sont gardés sur l'appareil (`localStorage`, clé `sona.look`).

**Thème GTA VI** : sur la fiche de Grand Theft Auto VI (artiste Deezer `237278551` ou sa fiche YouTube Music, album et singles « from GTAVI: … ») et tant qu'un titre de cet album joue, tout le site prend l'allure de Vice City (classe `gtavi` sur `<html>`, voir `syncGta` dans `web/app.js` et le dernier bloc de `web/app.css`). L'interrupteur « Thème GTA VI » de Réglages > Apparence le désactive ; l'app Windows, qui affiche ce même site, le reprend telle quelle.

Le lettrage est en **Pricedown Black**, la police des titres de GTA (© Typodermic Fonts Inc., fichier `web/fonts/Pricedown.woff2` converti depuis « Pricedown Bl.otf » de l'archive des polices gratuites de [Typodermic](https://typodermicfonts.com/pricedown/)). Sa licence gratuite couvre un usage de bureau ; l'intégration dans un site (webfont) demande une licence d'intégration (MyFonts) ou l'accord écrit de Typodermic. Pour la retirer, supprime ce fichier et la règle `@font-face "Pricedown"` de `web/app.css` : le thème retombe sur Impact / Arial Black.
