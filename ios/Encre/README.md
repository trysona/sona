# Sona (app iOS)

App SwiftUI native branchée sur l'[API privée de Sona](../../docs/GUIDE.md#api-backend-pour-une-app-iphone).
Usage strictement personnel, comme le reste du projet.

L'app s'appelle **Sona** sur l'iPhone (nom affiché et icône) ; le projet
Xcode garde son nom interne `Encre` (dossier `ios/Encre`, cible `Encre`), sans
effet visible. Icône (`AppIcon.png`) : le pack de logos « Fin » ; le « S » dessiné en SwiftUI (`SonaMark`) en vient aussi. L'animation d'ouverture est l'intro du site (police Familjen Grotesk).

## Direction artistique

Le style « v3 » de Sona sur Windows : noir `#0A0A0A`, blanc, gris par
transparence, police **Bricolage Grotesque** (titres de page très gras en
dégradé blanc, `v3Title`), angles à peine arrondis (10 pt, boutons `V3Button`
et `PillButton`). La barre d'onglets, le mini-lecteur et les menus restent le
Liquid Glass natif d'iOS 26. Aucune couleur d'interface — la couleur vient des
pochettes (fond vivant du lecteur, halo des fiches album) ; le lecteur et les
pages artistes immersifs ne changent pas. Les jetons sont dans
`DesignSystem/Theme.swift` (`Tone`, `Typo`, `Bricolage`, `Motion`), les
composants dans `DesignSystem/Components.swift`. L'intro est le « S » seul
(`LaunchSplashView`).

**Thème GTA VI** (Réglages › Apparence › Thème GTA VI, activé par défaut) : sur la
fiche de Grand Theft Auto VI (artiste Deezer `237278551` ou YouTube Music
`UCJ97ksybdciBBv7xsFSK6HA`, albums et singles « GTAVI: … ») et dès qu'un titre
de l'album joue, toute l'app passe à Vice City — ciel violet, soleil rayé,
grille et palmiers (`GtaBackdrop`), titres en Pricedown avec halo néon, accent
rose — puis redevient noire. Les morceaux « GTA VI » d'autres artistes ne
l'activent pas. Détection : `GtaVI`, état : `GtaTheme` (`DesignSystem/GtaTheme.swift`) ;
la police est `Resources/Fonts/Pricedown.otf` (licence : voir `docs/GUIDE.md`).

**Thème archive** (Réglages › Apparence › Thème archive, activé par défaut) : quand
un titre d'un artiste à identités (FEMTOGO…) joue, l'app prend l'esprit trois.id
comme le site — monospace, noir bleuté, pochettes en noir et blanc aux angles
droits, titres dorés (`ArchiveTheme`, `DesignSystem/ArchiveTheme.swift`). Le
thème GTA VI a priorité s'il est actif.

**Thème PNL** (Réglages › Apparence › Thème PNL, activé par défaut) : sur les pages
de PNL, Ademo et N.O.S (leur carte dans les Exclus ouvre `PnlView`) et dès qu'un
de leurs titres joue — « Deux frères » flouté, étoiles, noir et blanc. Détection :
`Pnl`, état : `PnlTheme` (`DesignSystem/PnlTheme.swift`). Il passe avant les deux
autres, sauf sur une page GTA VI.

Animations : transitions zoom système (la pochette tapée devient la fiche,
le lecteur grandit depuis le mini-lecteur), apparition en cascade des
sections, vignettes qui respirent au défilement, boutons qui s'enfoncent,
symboles qui rebondissent, retours haptiques.

## Fonctionnalités

- **Connexion avec Last.fm**, sur invitation : un nouveau compte attend
  qu'un admin l'accepte (écran d'attente qui se met à jour tout seul). Les
  admins gèrent les accès depuis Réglages → Administration (accepter,
  refuser, révoquer, nommer admin) et sont prévenus sur Telegram à chaque
  demande. Chaque compte a ses propres bibliothèque, historique et stats, et
  peut envoyer ses écoutes sur son profil Last.fm.
- **Écouter** : reprendre l'écoute, écouté récemment, radios, vos artistes,
  vos titres.
- **Bibliothèque** : titres (joués comme une liste, suivant/précédent
  compris), albums, artistes ; appui long pour retirer.
- **Rechercher** (champ natif de la barre d'onglets) : meilleur résultat,
  artistes (tolérant aux fautes : « eiak » → Ziak), albums, titres avec
  chargement de la suite au défilement, liens Deezer/Spotify/Apple
  Music/YouTube collés ; champ vide → radios thématiques par genre.
- **Recherche** enrichie : suggestions pendant la frappe, filtres
  (Tout / Titres / Artistes / Albums / Ta bibliothèque), titres et playlists
  de ta bibliothèque, recherches récentes (effaçables). Un titre lancé depuis
  une recherche joue seul, suivi de **Ta file perso** (titres aimés + morceaux
  proches), pas des autres résultats.
- **Exclus** rangés par artiste (liste, tri A–Z / plus d'exclus, recherche),
  page par artiste filtrable. Les artistes à identités (FEMTO, archives, sceau
  SPK) ont une vraie page de discographie : choix de l'identité, Albums / EP /
  Singles, page de sortie, renvois « Aussi chez les autres identités ».
  L'éditeur admin sait ranger un titre dans une sortie.
- **Rechercher dans** un album ou une playlist, et « Ajouter des morceaux »
  à une playlist modifiable.
- **Fiches** album/playlist (halo de couleur, Lecture/Aléatoire, ajout à la
  bibliothèque) et artiste (photo étirable en parallaxe, populaires, radio,
  albums, singles, artistes similaires, suivre).
- **Lecteur plein écran** (mode immersif par défaut, réglable dans Apparence : pochette pleine largeur fondue dans le fond) : fond maillé animé aux couleurs de la pochette,
  pochette qui se rétracte en pause, barre de progression qui s'épaissit
  sous le doigt, paroles synchronisées (LRCLIB) floutées autour de la ligne
  chantée, file d'attente, menu (artiste, album, radio de l'artiste).
- **Radios** sans fin : le lecteur redemande un tirage au serveur quand
  « À suivre » s'épuise.
- Lecture en fond, écran verrouillé, Centre de contrôle, AirPlay.

**Certaines adaptations honnêtes par rapport au design** : l'API Sona n'a pas
de "Mix de la semaine" éditorial ni de classement par popularité — l'accueil
reprend donc le dernier morceau écouté ("Reprendre l'écoute") et la
bibliothèque plutôt que d'inventer des données qui n'existent pas côté
serveur.

## Installer avec AltStore (mises à jour en un geste)

Chaque version publiée sur `master` ajoute une release avec `Sona.ipa` et une
« source » AltStore/SideStore. À ajouter une seule fois, depuis l'iPhone :

- ouvre `altstore://source?url=https://github.com/trysona/sona/releases/latest/download/source.json` dans Safari ;
- ou, dans AltStore, **Sources** → **+** et colle `https://github.com/trysona/sona/releases/latest/download/source.json`.

Ouvre ensuite **Sona** dans la source et appuie sur **Gratuit**. Les nouvelles
versions apparaissent dans l'onglet **Mises à jour**. Avec un identifiant Apple
gratuit, AltStore renouvelle l'app tout seul avant les 7 jours tant que
AltServer tourne sur ton PC.

## Installer à la main (Sideloadly)

`.github/workflows/ios.yml` compile l'app sur un runner macOS et publie un
`.ipa` non signé en artefact à chaque exécution — inutile d'avoir Xcode ou
un Mac pour l'obtenir :

1. Onglet **Actions** du dépôt GitHub → workflow **iOS** → l'exécution la
   plus récente sur `master` (ou lance-la à la main avec **Run workflow**).
2. Télécharge l'artefact **Sona-ipa** (zip contenant `Sona.ipa`).
3. Installe-le sur ton iPhone avec [Sideloadly](https://sideloadly.io/)
   (Windows/Mac) : branche l'iPhone en USB, glisse `Sona.ipa` dans
   Sideloadly, renseigne un identifiant Apple (gratuit ou payant) — c'est
   Sideloadly qui signe l'app à l'installation, pas la CI.
4. Avec un identifiant Apple **gratuit**, l'app expire au bout de 7 jours
   (limite d'Apple, pas de Sideloadly) : il suffit de relancer Sideloadly
   avec le même `.ipa` pour la réinstaller. Un compte développeur payant
   (99 $/an) lève cette limite (1 an) — pas nécessaire pour un usage perso
   occasionnel.
5. Sur l'iPhone, la première ouverture demande de faire confiance au
   développeur : **Réglages > Général > VPN et gestion de l'appareil**.

## Construire le projet (avec un Mac)

Avec Xcode 26+ et [XcodeGen](https://github.com/yonaskolb/XcodeGen), pour
développer plutôt que juste installer :

```bash
brew install xcodegen
cd ios/Encre
xcodegen generate
open Encre.xcodeproj
```

Lance ensuite le build (⌘R) sur un simulateur ou un iPhone. Au premier
lancement, l'app ouvre l'écran de bienvenue puis demande :

- l'adresse du serveur (`run_api.py` — voir le README principal, section
  « API ») : `http://127.0.0.1:8000` dans le simulateur si l'API tourne sur
  le même Mac, ou l'adresse locale du serveur (`http://192.168.1.x:8000`)
  sur un iPhone physique connecté au même réseau ;
- le jeton `API_TOKEN` défini dans le `.env` du serveur.

Les deux restent modifiables ensuite depuis l'icône ⚙️ de chaque onglet.

## Structure

```
Sources/
  App/            Point d'entrée, coquille à onglets (TabView système), routes
  DesignSystem/   Jetons (Tone/Typo/Motion), pochettes + couleurs extraites, composants
  Networking/     Client de l'API Sona (APIClient, modèles, réglages serveur)
  Features/
    Onboarding/   Bienvenue + configuration du serveur (premier lancement)
    Home/         Onglet Écouter
    Library/      Onglet Bibliothèque
    Search/       Onglet Rechercher
    Detail/       Fiches Album / Artiste
    Player/       Lecture audio (+ contexte de lecture, stations radio), mini-lecteur, plein écran
    Settings/     Adresse serveur + jeton API (accessible après l'onboarding)
```

## Limites connues

- Paroles : seulement ce que LRCLIB connaît (base collaborative) — bonne
  couverture des sorties connues, plus inégale pour les artistes
  underground, qui tombent alors sur « Paroles indisponibles ».
- Cible **iOS 26** minimum (Liquid Glass système) : un iPhone resté sous
  une version antérieure ne peut pas installer l'app.
- Écrit sans accès à un compilateur Swift dans cette session : relu à la main
  mais jamais compilé avant que GitHub Actions (`.github/workflows/ios.yml`)
  ne le fasse sur un runner macOS. Si ce workflow est rouge sur une PR qui
  touche `ios/`, corrige avant de fusionner — c'est exactement le filet que
  cette session n'avait pas.
