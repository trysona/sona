# Sona pour Windows, en Rust (Tauri)

A remplacé `desktop/` (Electron). L'interface reste `web/`, sans modification : seul le programme autour change.
Ce que fait l'appli : voir `desktop/README.md`.

```powershell
cargo test --features inspect
```

```powershell
cargo build --release
```

L'exécutable est `target\release\Sona.exe` (interface comprise ; WebView2, présent sur Windows 10 et 11).
`web/` est inclus à la compilation : recompiler après un changement du site.

Tant que l'identifiant est `app.sona.desktop.dev` (`tauri.conf.json`), c'est un essai à côté de l'appli installée :
réglages dans `%APPDATA%\Sona-dev`, pas de mise à jour automatique, et `sona://` n'est pris qu'avec
`--register-protocol`. La version publiée prendra `app.sona.desktop`.

Avec `--features inspect` : `SONA_CDP_PORT` ouvre l'inspection de la page, `SONA_IPHONE_EXE` désigne le module iPhone.

| Fichier | Rôle |
|---|---|
| `src/main.rs` | Démarrage, pont avec la page, liens `sona://`, verrouillage |
| `src/shell.rs` | Fenêtre, zone de notification, barre des tâches, mini-lecteur, raccourcis |
| `src/bridge.js` | `window.sonaDesktop`, comme `desktop/src/preload.js` |
| `src/win.rs`, `src/wallpaper.rs` | Appels directs à Windows (plus de scripts PowerShell) |
| `src/remote.rs`, `src/discord.rs` | Plugin Stream Deck, statut Discord |
| `src/iphone.rs`, `src/updater.rs` | Onglet iPhone (pilote `desktop/iphone`), mises à jour |
| `src/legacy.rs` | Reprise du stockage de l'app Electron |
| `src/spotify.rs`, `spotify.js` | Playlist Spotify de plus de 100 titres : Exportify dans sa fenêtre, export lancé et fichier intercepté |

## Installateur et reprise

`tauri.release.conf.json` donne à la version publiée son identifiant (`app.sona.desktop`). L'installateur (NSIS, par utilisateur,
5 Mo) désinstalle d'abord l'app Electron si elle est là (`installer-hooks.nsh` ; ses réglages sont gardés) et relance Sona
quand c'est une mise à jour (`/S --force-run`, la commande que l'ancienne appli sait déjà envoyer).
`--features embed_iphone` embarque le module iPhone (compilé avant dans `desktop/iphone`) : installateur et version portable l'ont.

Au premier démarrage, la session et les préférences de l'app Electron (son localStorage) sont reprises (`src/legacy.rs`) ;
les titres téléchargés hors ligne sont à retélécharger.

Fabrication et publication : `.github/workflows/windows-rust.yml`, à chaque fusion sur `master` tant que la variable du
dépôt `WINDOWS_RUST_PUBLIE` vaut « oui ».
