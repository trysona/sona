# Sonami

La créature de l'accueil de Sona : un blob de chrome liquide pixelisé, sans visage, en niveaux de gris. Elle vit en
haut à droite de l'accueil, pulse sur les kicks, perd des gouttelettes qui reviennent se fondre, et va se ranger dans
l'icône de la barre latérale sur laquelle on clique.

Bibliothèque Rust pure (`#![forbid(unsafe_code)]`, aucune dépendance d'interface).

```powershell
cargo run --example sonami_demo
```

```powershell
cargo test
```

```powershell
cargo bench
```

## Utiliser

```rust
let (home, roam) = sonami::zones(place_libre);            // en pixels de texture
let mut sim = sonami::Sim::new(graine, largeur, hauteur, home);
sim.step(dt, &sonami::Input { home, roam, dock: None, audio: sonami::Audio::Metronome, reduced_motion: false });
sonami::render(&sim, &mut rgba);                          // largeur × hauteur × 4
```

La texture fait la taille de la fenêtre divisée par `PIXEL` (8) ; on l'agrandit **au plus proche voisin**.
`KickDetector::new(fréquence).push(&échantillons_mono)` donne le nombre de kicks à passer dans `Audio::Onsets`.

## Réglages

Des constantes nommées, en haut de chaque module :

| Fichier | Ce qu'on y règle |
|---|---|
| `src/sim.rs` | rayons, ressorts, points de passage, chances de détachement, gouttes libres, recollage, pulsation, tempo, rangement |
| `src/render.rs` | relief, niveaux de la trame, teintes |
| `src/kick.rs` | bande de fréquences, seuil, mémoire, écart minimal entre deux kicks |
| `src/lib.rs` | `PIXEL`, la taille d'un pixel de Sonami |

La photo de référence du rendu (`tests/photo-t3-<architecture>.txt`) est créée au premier `cargo test` : l'effacer
quand le rendu change volontairement.
