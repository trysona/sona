# Sona pour Windows, en Rust (Tauri)

Remplacera `desktop/` (Electron). L'interface reste `web/`, sans modification : seul le programme autour change.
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

Reste à faire avant de remplacer l'ancienne : installateur et reprise depuis l'appli Electron, module iPhone embarqué,
fabrication et publication par GitHub Actions.
