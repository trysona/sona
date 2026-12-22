# Sona pour Android TV

L'app Sona de la télé : un vrai lecteur Android (Media3) qui se connecte à ton serveur Sona, apparaît
comme appareil « Android TV » dans **Sona Connect**, et se pilote à la télécommande. Elle part de
l'app Meta Quest (`quest/`), avec une interface refaite pour l'écran de télé et le pavé directionnel.

## Ce qu'elle fait

- **Connexion sans clavier** : la télé affiche un code et un QR code ; on autorise depuis le téléphone
  ou le site (`/auth/device`).
- **Accueil** (accès rapide, écoutés récemment, mix, albums, radios), **recherche** avec un clavier à l'écran
  (ou la dictée, ou un clavier branché), **bibliothèque**, albums, artistes et playlists.
- **Lecteur immersif** (`Player.kt`, `Backdrop.kt`) : la pochette floutée en fond, pochette en grand ou paroles,
  file d'attente, cœur, aléatoire, répéter, minuteur de sommeil. Sans appui pendant 8 s, les commandes
  s'effacent.
- **Paroles mot à mot** (`Lyrics.kt`, `LyricsTiming.kt`) : le minutage de la source quand il existe, sinon une
  estimation à partir de la ligne, comme sur le site.
- **Sona Connect** : la télé se signale (`kind: tv`), reçoit les commandes, et peut piloter les autres
  appareils.
- **Mises à jour automatiques** (`Updater.kt`) : la télé lit `version.json` dans la version « tv », télécharge
  l'APK, vérifie son empreinte et l'installe (sans rien demander à partir d'Android 12, quand on a quitté Sona
  et que rien ne joue ; sinon par la carte « Installer »).
- **Barre latérale** (`Shell.kt`) : repliée sur ses icônes, elle s'ouvre avec la flèche gauche.
- **Mémoire du focus** (`Focus.kt`) : chaque écran revient sur l'élément qu'on avait choisi. Un nouvel élément
  activable reçoit `Modifier.focusKey("…")` avant `pressable`.
- **Thèmes exclusifs** : GTA VI et Archive s'allument seuls selon le titre en cours.

## Installer

Le pas-à-pas (Downloader, clé USB, ADB, dépannage) : <https://trysona.fr/tv> (`web/tv.html`).

L'APK est fabriqué par GitHub Actions (`.github/workflows/tv.yml`) : `Sona-TV.apk` de la version
« Sona pour Android TV » (étiquette `tv`), publiée à chaque changement de `tv/` sur `master`.
`https://trysona.fr/tv.apk` y redirige (`web/vercel.json`).

```
adb install -r Sona-TV.apk
```

Android 7.1 minimum. L'application n'est pas destinée au Play Store.

## Signature

Les APK publiés sont signés avec une **clé privée** : Android n'installe par-dessus Sona qu'un APK signé
avec elle. Elle se crée une fois, sur un ordinateur, avec `bash tv/creer-cle.sh` (Git Bash sous Windows),
qui enregistre les secrets `TV_KEYSTORE_BASE64` et `TV_KEYSTORE_PASSWORD`. **Garde une sauvegarde** : sans
cette clé, il faudrait désinstaller Sona de chaque télé. Tant que les secrets manquent, le workflow ne publie
rien sur `master`.

Un build à la main ou d'une pull request est signé avec la clé de débogage publique
(`app/sona-debug.keystore`) : il ne remplace pas une version publiée sans la désinstaller d'abord.

## Limites actuelles

- Pas d'onglets « Amis » ni « Stats », contrairement à l'app Android.
- Interface en français seulement.
- Pas de thème PNL.

## Compiler à la main

JDK 17 + Android SDK (plateforme 35), puis `gradle assembleRelease` dans `tv/`.
