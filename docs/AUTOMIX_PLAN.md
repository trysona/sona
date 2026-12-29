# AutoMix 2 : plan et décisions

## État des lieux (commit `15c7cec`)

- `/analysis` est servi en production par **Rust** (`rust/src/routes/stream.rs`), Python étant derrière en repli
  (`deploy/rust.sh`, étape 3b-3 de `RUST_MIGRATION.md`). La version web l'appelle aussi.
- iOS : la qualité est limitée par trois choses. Les volumes sont pilotés par une boucle de 25 ms, donc par paliers ; le titre
  suivant est accéléré ou ralenti puis ramené à sa vitesse pendant 8 s de *sa* lecture ; l'analyse disparaît au redémarrage.
- Défauts relevés à la lecture du code iOS : avancer ou reculer dans le premier titre pendant un mix n'est pas prévu ; un
  album écouté dans l'ordre est mixé ; un mix commence au plus tard 16 s avant la fin, sans savoir si on chante encore.
- Android : aucun mix, un seul lecteur dont le volume baisse puis remonte par pas de 200 ms.

## Décisions

### 1. Un cœur commun en C++, pas deux planificateurs

`automix/core` contient l'analyse, le planificateur et le rendu. iOS, Android et l'outil hors ligne compilent **les mêmes fichiers**.

| Option | Pour | Contre |
|---|---|---|
| Swift + Kotlin, vecteurs partagés | rien à compiler en plus | deux copies de l'analyse, du plan et du son ; l'outil hors ligne serait une troisième |
| Cœur Rust | langage du serveur | une chaîne de compilation de plus dans Xcode et Gradle, donc dans la CI qui publie |
| **Cœur C++** | Xcode et le NDK le compilent sans rien ajouter ; Signalsmith Stretch est en C++ | langage nouveau dans le dépôt, mémoire à surveiller (tests sous sanitizers) |

Ce que l'outil mesure est donc exactement ce que jouent les apps. Les vecteurs de test partagés restent : ils passent sous Linux,
en Kotlin et en Swift à travers les ponts.

### 2. Analyse sur l'appareil

| | Serveur | **Appareil** |
|---|---|---|
| Hors ligne, titres téléchargés | non | oui |
| Mise en service | déploiement en production, relance de tout le catalogue | avec l'app |
| Coût | processeur du serveur, partagé | quelques secondes de calcul par titre, une seule fois (sur le serveur d'essai : 2,9 s pour un titre de 3 min 23, contre 4,9 s avant l'optimisation ; pas mesuré sur téléphone) |
| Risque pour le web, le bureau, la TV | oui (même route) | aucun |

Le serveur n'est **pas modifié**. Sa sonie sert toujours au volume. L'analyse de l'appareil est écrite sur disque et versionnée.

### 3. Les deux titres se partagent l'écart de tempo

Première version : seul le titre qui part glissait. Après essai sur iPhone, le suivant entre lui aussi au tempo du mix puis revient au sien, comme
chez Apple. Ce début est rendu d'avance et joué par le premier lecteur, ce qui cale les deux titres à l'échantillon ; le vrai lecteur du second
prend la suite, à vitesse normale, une fois accordé en silence. Les raisons d'origine, toujours valables après ce relais :

Le lecteur du suivant joue tel quel : paroles, position, statistiques et retour au tempo d'origine n'ont plus rien à corriger, et aucune
accélération n'arrive pendant le chant. Contrepartie : la fin du premier titre change de tempo de quelques pour cent ; l'écart est borné, sinon on renonce au calage.

### 4. La fin du premier titre est rendue à l'avance

Sa fin (étirée, filtrée, avec ses échos et sa courbe de volume) est calculée sur un fil de travail, en mémoire, avant le mix. Le fil audio
ne fait qu'additionner ces échantillons au titre suivant et appliquer trois filtres à ce dernier. L'indice de lecture vient de la
position *du titre porteur* : pas de compteur à recaler après une pause, un appel ou un changement de sortie.

### 5. iOS : on garde `AVPlayer`

| Option | Verdict |
|---|---|
| `AVAudioEngine` pour toute la lecture | Réécrire streaming, karaoké, égaliseur, visualiseur, AirPlay. Trop de risque pour le gain |
| **Deux `AVPlayer`, mélange dans le tap du second** | Le tap donne la position exacte de chaque échantillon. Le premier lecteur se tait après une seconde ; ensuite tout sort d'un seul lecteur |

### 6. Android : un seul `ExoPlayer`

| Option | Verdict |
|---|---|
| Deux `ExoPlayer` | Deux pistes audio impossibles à caler à l'échantillon, `MediaSession` à transférer |
| Oboe ou `AudioTrack` maison | Refaire focus audio, Bluetooth, débranchement, position |
| **Un `ExoPlayer`, mélange dans la chaîne audio** | Le flux du premier titre est arrêté au point de mix, le suivant s'enchaîne et porte la fin du premier. Une seule session, une seule piste, calage exact par construction |

Précisions apportées pendant la réalisation :

- Le mélange se fait dans une sortie audio à nous (`MixSink`, posée devant celle d'ExoPlayer) et non dans un `AudioProcessor` : un processeur
  ne connaît ni le titre qui passe, ni sa position, et est vidé entre deux formats différents.
- Le son étudié est celui que le lecteur vient de recevoir (`SoundStore`), pas un second téléchargement : le serveur peut servir un autre
  fichier la fois d'après. `SimpleCache` ne sait pas remarquer ce changement.
- AutoMix coupé, le son passe tout droit : rien ne change pour qui ne l'utilise pas.

### 7. Suivi des temps

Détecteur maison. Beat This! demande un moteur d'inférence dans les deux apps et un modèle d'une dizaine de Mo : il n'est justifié que si le nôtre ne suffit pas.

**Beat This! n'a pas été comparé** : ni son portage Rust ni son modèle n'étaient accessibles depuis la machine de travail. La décision repose donc sur
les seules mesures de notre détecteur :

| Mesure | Résultat |
|---|---|
| Titres fabriqués, grille connue : temps (F) | 0,912, écart médian 4,1 ms |
| Titres fabriqués : premiers temps (F) | 0,916 |
| 18 mix calés de titres fabriqués, avec la grille connue | écart de 1,6 ms au plus |
| Les mêmes, par corrélation des attaques, sans grille | 0 à 8 ms |
| 20 titres de vraie musique : position où les attaques sont les plus fortes | sur nos temps pour 19 ; le dernier, ternaire, est ambigu |

Sur la vraie musique, la corrélation entre les deux titres d'un mix ne confirme pas le calage à elle seule : leurs rythmes diffèrent trop (corrélation de
0,1 à 0,5). Le corpus réel est surtout électronique et instrumental : rap, rock joué et chanson restent à juger à l'oreille. Un score de confiance interdit
le calage en cas de doute, au profit d'un fondu simple.

## Ordre des travaux

1. Outil de rendu, corpus, mesures de l'AutoMix actuel.
2. Analyse, planificateur, rendu, avec mesures à chaque étape.
3. iOS, puis Android, puis interface et journal de mix.
4. Relecture sévère.

L'ancien AutoMix reste sélectionnable dans les réglages jusqu'à validation.
