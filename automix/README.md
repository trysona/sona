# AutoMix : le cœur commun

Analyse, décision et rendu des transitions, en C++17 sans dépendance à installer. iOS, Android et l'outil ci-dessous compilent les mêmes fichiers.

- Comment un mix est décidé : [docs/AUTOMIX_SPEC.md](../docs/AUTOMIX_SPEC.md)
- Pourquoi c'est construit ainsi : [docs/AUTOMIX_PLAN.md](../docs/AUTOMIX_PLAN.md)
- Licences : [NOTICE](../NOTICE)

## Essayer avec ses propres titres

Il faut Python 3, ffmpeg, cmake et un compilateur C++. Sur un Mac : `xcode-select --install`, puis `brew install ffmpeg cmake`.
Sous Windows, le plus simple est WSL (Ubuntu) : `sudo apt install ffmpeg cmake g++ python3`.

```sh
python3 automix/mixer.py premier.mp3 second.mp3 -o mix.wav
python3 automix/mixer.py premier.mp3 second.mp3 --style energetic --paroles premier.lrc second.lrc
```

L'outil affiche la technique choisie et ses raisons, puis écrit la transition avec 12 s avant et 12 s après. Donner les paroles synchronisées
(`.lrc`) rapproche de l'app, qui les connaît pour la plupart des titres. Rien n'est envoyé ; ne pas ajouter de titres du commerce au dépôt.

## Outil

```sh
cmake -S automix -B build/automix && cmake --build build/automix -j4
./build/automix/automix analyze titre.wav -o a.json
./build/automix/automix plan a.json b.json -r demande.json -o plan.json
./build/automix/automix render a.wav b.wav a.json b.json -r demande.json -o mix.wav
```

`demande.json` : `{"style": "normal", "gainA": -1.5, "gainB": 0, "lyricsA": [{"time": 12.3, "length": 24}], …}`

## Tests

```sh
./build/automix/automix_tests automix/tests/vectors             # cœur ; ONLY=line pour un seul groupe
./build/automix/automix_tests automix/tests/vectors --update    # régénère les vecteurs : relire la différence
sh automix/tests/swift/run.sh                                   # pont iOS, sous Linux
cd android && ./gradlew :app:testDebugUnitTest                  # pont Android et vrai ExoPlayer
```

## Banc de mesure

36 paires de titres fabriqués par `corpus/generate.py` (aucun titre du commerce), dont on connaît exactement les temps et les passages
chantés. `bench.py` rend chaque paire avec l'ancien et le nouvel AutoMix, puis mesure l'écart des temps, les creux et bosses de
sonie, la saturation, les clics, et les secondes où deux voix ou deux basses se superposent.

```sh
pip install numpy scipy soundfile
python automix/corpus/generate.py corpus/
for f in corpus/*.wav; do ./build/automix/automix analyze "$f" -o "analyses/$(basename "$f" .wav).json"; done
python automix/corpus/bench.py corpus analyses analyses_serveur sortie --tool build/automix/automix --legacy …
```

`corpus/rap.py` fabrique 36 raps à batterie clairsemée sous une voix forte, et vérifie la lecture du tempo.

`analyses_serveur` et `--legacy` servent à la comparaison avec l'ancien AutoMix (voir l'en-tête de `bench.py` et `corpus/legacy`).
