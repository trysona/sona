# Sona pour Android TV

L'app Sona de la télé : un vrai lecteur Android (Media3) qui se connecte à ton serveur Sona, apparaît
comme appareil « Android TV » dans **Sona Connect**, et se pilote à la télécommande. Elle part de
l'app Meta Quest (`quest/`), avec une interface refaite pour l'écran de télé et le pavé directionnel.

## Ce qu'elle fait

- **Connexion sans clavier** : la télé affiche un code et un QR code ; on autorise depuis le téléphone
  ou le site (`/auth/device`).
- **Accueil, recherche** (avec la dictée si la télé a la reconnaissance vocale), **bibliothèque**, albums,
  artistes et playlists.
- **Lecteur** : pochette, paroles synchronisées, file d'attente, aléatoire, répéter, minuteur de sommeil.
- **Sona Connect** : la télé se signale (`kind: tv`), reçoit les commandes, et peut piloter les autres
  appareils.
- **Mises à jour automatiques** (`Updater.kt`) : la télé lit `version.json` dans la version « tv », télécharge
  l'APK, vérifie son empreinte et l'installe (sans rien demander à partir d'Android 12, quand on a quitté Sona
  et que rien ne joue ; sinon par la carte « Installer »).
- **Barre du bas** : celle de l'app Android (branche `feat/android-native`), à la place d'une barre latérale.
- **Thèmes exclusifs** : GTA VI et Archive s'allument seuls selon le titre en cours.

## Installer

Le pas-à-pas (Downloader, clé USB, ADB, dépannage) : <https://trysona.fr/tv> (`web/tv.html`).

L'APK est fabriqué par GitHub Actions (`.github/workflows/tv.yml`) : `Sona-TV.apk` de la version
« Sona pour Android TV » (étiquette `tv`), publiée à chaque changement de `tv/` sur `master`.
`https://trysona.fr/tv.apk` y redirige (`web/vercel.json`).

```
adb install -r Sona-TV.apk
```

Android 7.1 minimum. L'APK est signé avec la clé de débogage d'Android (`app/sona-debug.keystore`,
publique par nature) : un APK plus récent se met à jour par-dessus. Il n'est pas destiné au Play Store.

## Limites actuelles

- Pas d'onglets « Amis » ni « Stats », contrairement à l'app Android.
- Interface en français seulement.
- Pas de thème PNL.
- « J'aime » n'est pas branché sur la télé.

## Compiler à la main

JDK 17 + Android SDK (plateforme 35), puis `gradle assembleRelease` dans `tv/`.
