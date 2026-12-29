# AutoMix 2 : comment un enchaînement est décidé

Ce document décrit ce que fait `automix/core`, le cœur compilé tel quel par iOS, Android et l'outil hors ligne. S'ils se
contredisent, c'est le code qui dit vrai, et les vecteurs (`automix/tests/vectors`) qui tranchent : ils passent en C++, en Swift et en Kotlin.
Même entrée, même plan : aucun hasard, aucune horloge.

## 1. Repères de temps

- **A** : le titre qui part. **B** : celui qui arrive. Les positions sont en secondes dans le titre.
- **Instant du mix `t`** : 0 quand B entre. Négatif pendant le glissement de A.
- `aLead` : position de A où notre rendu remplace sa lecture normale (`t = -lead`). `aEntry` : position de A quand B entre.
- `bStart` : position de B à son entrée. `swap` : instant où B prend le relais (ses basses arrivent, celles de A partent).
- `length` : durée du mix après l'entrée de B. `map` : pour chaque `t`, la seconde de A à jouer (`jump` : reprise d'une boucle).
- **Tête de B** (`head`) : le début de B est rendu d'avance avec la fin de A, jusqu'à l'instant `hand` ; le lecteur de B prend alors la suite à sa
  seconde `bHand`. Elle existe dès que le fichier de A laisse au moins 3 s, et continue 8 s de trop (`kHold`) pour laisser les lecteurs s'accorder.
- **Tempo** : les deux titres font chacun une partie du chemin. A glisse avant le mix, B entre ralenti ou accéléré (`headTempo`) puis revient à sa
  vitesse d'origine, toujours à hauteur constante. Après `hand`, B n'est plus touché.
- **Mesures répétées** : l'intro de B (`introBars` × `introTimes`) ou la fin de A (`loopBars`) peuvent être répétées pour laisser le temps au mix.

## 2. Analyse (`Analysis`, version 2)

Faite une fois sur l'appareil, sur le fichier entier, gardée sur disque. Changer un résultat impose d'augmenter `kAnalysisVersion`.

| Champ | Sens |
|---|---|
| `start`, `end` | premier et dernier son |
| `loudness` | sonie intégrée, LUFS |
| `beats`, `downbeat`, `meter` | temps, premier « 1 », temps par mesure (3 ou 4), chacun avec sa confiance |
| `phrase` | première mesure, modulo 8, d'une phrase |
| `loud`, `bass`, `mid`, `high`, `voice` | une valeur toutes les 0,5 s : dB, sauf `voice` (0 à 1, 0,5 : on chante ; deux classes de YAMNet, seuil réglé sur chaque titre) |
| | `voice` écoute une fenêtre sur deux ; celle du milieu n'est calculée que si ses voisines hésitent (entre 0,08 et 0,85) ou se contredisent |
| `attack` | force des attaques (batterie, basse frappée), une valeur toutes les 0,5 s |
| `sections` | changements de partie, avec leur netteté |
| `ending` | `fade` (déjà fondu dans l'enregistrement), `cut` (net), `tail` (résonance), `silence` (long blanc) |
| `opening` | `beat`, `ambient`, `voice` |
| `key`, `introKey`, `outroKey` | position sur la roue de Camelot |

**Tempo sous une voix forte.** La grille est fixe si 85 % des tranches de 12 s tombent à 12 ms près, ou, quand la voix brouille ces tranches, si toutes
celles de 36 s tombent juste (médiane sous 6 ms) et que les attaques suivent la grille 1,4 fois plus que le hasard. Un tempo joué à la main dérive et
n'y arrive pas. Si aucune grille ne tient, on essaie 3/2, 2/3, 4/3 et 3/4 du tempo : les grosses caisses en 3-3-2 (trap, drill, afro) font lire 93 pour
140. Puis on vérifie qu'on n'est pas entre deux temps (« 1 » 1,25 fois plus fort une demi-période plus loin, attaques aussi marquées) ni au double.

### Où l'on chante

1. Paroles synchronisées (au moins 4 lignes) : elles font foi. Une ligne vide arrête le chant. Une synchro devinée est ignorée.
2. Sinon YAMNet. Au-dessus de 0,4, on considère qu'on chante. Il rate une voix sur dix : là où il se tait, un doute reste (0,35 s'il n'a rien entendu du titre, 0,15 s'il a entendu une voix ailleurs).
3. Titre déclaré instrumental par le service de paroles : doute de 0,05.

## 3. Refus

Pas de mix (`none`), le lecteur enchaîne alors sans blanc : album écouté dans l'ordre (sauf réglage ; en aléatoire, ou dans une playlist, deux titres du même album se mixent), titre de moins de 40 s de
musique, analyse absente, moins de 2,5 s avant la fin de A.

Les applications ne demandent pas de plan pendant : karaoké, répétition du titre, arrêt en fin de titre, écoute à plusieurs, station
en direct, lecture sur un autre appareil, AirPlay (iOS), réveil (Android).

### Le style est choisi tout seul

Les applis demandent toujours `auto` ; il n'y a plus de réglage. `suited` mesure l'élan de chaque titre (`drive`), moitié sur tout le titre, moitié sur la minute
qui borde le mix : `(attaques - 0,7) / 1,3`, plus 0,25 si le titre est masterisé fort (de -14 à -8 LUFS), le tout réduit à un quart sans graves (une guitare
grattée attaque aussi fort qu'une batterie).

- **Énergique** : les deux titres à 0,6 au moins et 1,4 à eux deux (rap, trap, reggaeton, house).
- **Doux** : l'un des deux sous 0,3, tempo compris (jusqu'à 0,25 entre 75 et 120 BPM, pour ne pas prendre un rock dense pour une ballade).
- **Normal** : le reste, et les titres sans mesure des attaques.

Le style retenu est écrit dans le plan (`style`) et dans le journal de mix.

## 4. Garde-fous communs

- Rien avant la moitié de A, ni avant un passage qui reprend après 6 s de silence (morceau caché).
- **Aucune phrase coupée** : une proposition où il resterait plus de 0,6 s de chant après la sortie de A est écartée, sauf départ voulu avant la fin (ci-dessous).
- La musique de A qu'on n'entendra pas coûte des points, selon le style et son niveau.
- Le début de B n'est jamais sauté : seul un silence de tête l'est.

### Partir avant la fin

A peut quitter la scène avant sa dernière note, sur la charnière d'une partie. Toutes ces conditions sont nécessaires :

- paroles synchronisées, et **aucune ligne en cours** à cet instant (sans paroles, on ne sait pas où finit une phrase : A va au bout) ;
- charnière à 0,7 au moins, temps à 0,8, « 1 » à 0,6 ; les 6 s précédentes à moins de 4 dB sous le niveau courant de A (jamais sur un pont calme) ;
- plus rien à chanter, ou une suite déjà entendue à 60 % au moins : un couplet nouveau ne se quitte jamais ;
- au moins 75 s de A jouées, et 78 % (75 % en énergique) ; au plus 40 s laissées (50 en énergique). Jamais en doux.

Coût : `0,0015 par seconde laissée + 0,10 × part du chant restant jamais entendue`, moins 0,10 pour deux paires sur trois. « Déjà entendu » : des suites
d'au moins trois lignes de même longueur et de même rythme que plus tôt, donc un refrain qui revient.

Tempos trop éloignés : le même départ existe en boucle et écho (§ 6), seulement si la suite a déjà été entendue à 60 %.

## 5. Mix calés sur les temps

Conditions : temps sûrs des deux côtés, même mesure, « 1 » assez sûr (0,25), écart de tempo dans la limite, y compris au double ou à la moitié.

| Style | Écart de tempo (en partageant) | Mesures | Confiance | Techniques ajoutées |
|---|---|---|---|---|
| Doux | 3,5 % (5 %) | 8 à 24 | 0,60 | aucune |
| Normal | 5 % (12 %) | 4 à 32 | 0,55 | filtre, écho, réverbération |
| Énergique | 6 % (16 %) | 2 à 32 | 0,50 | les mêmes, boucle, coupe, échange de drop |

Un mix ne dépasse jamais 40 s. Tous les couples (début de mesure de A, début de mesure de B) placés sur des limites de phrase sont essayés, avec 0 à 16
mesures après le relais. « En partageant » : quand les deux titres font chacun une partie du chemin (`headTempo`). Au-delà de 8 % d'écart, une voix
ralentie ou accélérée s'entend : il faut au plus 1,5 s de chant, des deux côtés, pendant le glissement. Le tempo est vérifié aussi sur le trajet réel, pas seulement en moyenne.

Note de base, chaque critère allant de 0 à 1 :

```
0,03 + 0,26 rythme + 0,14 tonalité + 0,12 énergie + 0,20 phrases + 0,14 durée + 0,16 voix
     - musique perdue - 0,006 × densité commune - 0,012 × secondes où B serait couvert par A
     - 0,025 × secondes de creux (les deux titres à plus de 5 dB sous leur niveau), au-delà d'une
```

- **rythme** : confiance des temps, moins l'effort demandé au tempo. **tonalité** : distance sur la roue, ramenée vers 0,6 si elle est peu sûre.
- **phrases** : un multiple de 8 mesures vaut 1, de 4 vaut 0,7, une mesure paire 0,3 ; un changement de partie ou l'entrée du titre ajoute.
- **durée** : idéale à 16 mesures (entre 16 et 30 s), pénalisée en dessous et au-delà.
- **Entrée du chant** : le relais qui tombe pile sur la mesure où B commence à chanter gagne 0,08 (paroles synchronisées) ou 0,04 (voix détectée).
- **voix** : 1 - 0,16 × secondes de deux voix ensemble - 0,25 × voix de B avant le relais - 0,25 × voix de A après. Sous 0,3 : écarté.

| Technique | Bonus | Quand |
|---|---|---|
| Échange de basses | +0,02 | durée minimale du style atteinte |
| EQ progressif | +0,10 × (0,75 - tonalité) + densité | tonalités moins proches, mix chargé |
| Filtre | -0,05 + 0,18 × (0,75 - tonalité) | au moins 2 mesures après le relais, confiance 0,75 |
| Boucle de sortie | -0,02, gain de durée, +0,10 deux fois sur trois | « sûr », fin de A trop courte et sans voix |
| Boucle avant le relais | +0,14 deux fois sur trois | temps à 0,85, « 1 » à 0,7, B a au moins 4 mesures d'intro. Les 4 (ou 2) dernières mesures de A tournent sous l'intro de B, un léger passe-haut monte sur les deux dernières mesures, puis B prend la main net. Sans voix, ou **une phrase entière chantée, répétée une seule fois** |
| Coupe sur le temps | +0,10 | « sûr », B commence sur son « 1 », énergie et tonalité proches |
| Échange de drop | +0,12 | « sûr », montée de B d'au moins 7,5 mesures puis basses à +7 dB |

« Sûr » : temps à 0,85, « 1 » à 0,7, phrases à 0,7 des deux côtés.

## 5 bis. Boucle qui rejoint le tempo (`ride`)

Pour les tempos éloignés (tous : après repli au double ou à la moitié, l'écart ne dépasse jamais 41 %), quand aucun des deux ne peut être joué à la vitesse de l'autre.

- **Conditions** : style normal ou énergique, tempos réguliers des deux côtés, confiance d'au moins 0,8, « 1 » d'au moins 0,6. Un tempo régulier vérifié d'un bout à
  l'autre (`trust`) compte pour 0,9 dès 0,7 : sur 114 titres fabriqués au tempo connu, toutes ces grilles étaient justes.
- **Ce qui tourne** : 4, 2 ou 1 mesures de A **sans voix**. La suite du titre si elle convient, sinon les mesures d'avant, sinon le passage instrumental le plus proche
  (moins de 200 s) placé pareil dans la phrase : la fin du titre est refaite avec sa propre musique. À défaut, une fin plus légère (jusqu'à 12 dB sous le titre).
- **Tempo** : il glisse en 2, 4, 6 ou 8 mesures, à hauteur constante, sans dépasser 7,5 % par mesure. Il est atteint quand B entre, à la milliseconde du plan.
- **Entrée de B** : sur son premier temps, ou son intro (jusqu'à 8 mesures) posée sur la boucle. Le relais est net : la boucle perd ses basses et s'éteint en écho léger (-11 dB).
- **Intro très douce** (9 dB sous le titre) : la boucle baisse de 5 dB et la porte jusqu'à la batterie, même si B y chante, à condition que les tonalités s'accordent. Si elles jurent et que la boucle a assez de batterie (attaque moyenne ≥ 1,1), **sa batterie seule** la porte : graves à −14 dB, médiums à −9 dB, volume presque inchangé.
- **Fichier** : avant B, c'est le lecteur de A qui porte la boucle ; il lui faut encore `lead + 2,4 s` de fichier. Un titre chanté jusqu'à la fin n'en a plus :
  **B part alors plus tôt, muet**, et porte la boucle ; il apparaît sur le premier temps d'une mesure. Le temps muet est pris sur le blanc du début de son
  fichier, puis sur son intro : 12 s de musique sautées au plus, jamais une parole, et seulement ce qui manque de fichier à A.
- **Note** : 0,62 (0,48 si les tempos sont proches : un vrai mélange vaut mieux) + 0,06 énergie + 0,08 phrase + tonalité + 0,05 superposition - 0,32 écart de tempo
  - 0,03 par seconde de trou après le relais (1,4 fois plus dans les deux premières mesures) - 0,03 par seconde de silence avant la reprise
  - 0,05 et 0,006 par seconde si une partie de l'intro est sautée (dernier recours) - musique perdue.

## 5 ter. Règles d'oreille

Tirées des écoutes : elles passent avant les notes.

- **Une boucle ne répète pas un trou** : sur deux tours d'affilée, jamais plus de 1,1 s de basses absentes (7 dB sous leur niveau) ni 0,9 s de musique absente, et des
  basses à moins de 7 dB de celles qu'on vient d'entendre. Sinon, on croit que le son se coupe.
- **Une boucle dure 3 s au moins et garde sa longueur** : les répétitions courtes et celles qui raccourcissent ont été rejetées à l'écoute.
- **La vitesse d'un titre ne change jamais de plus de 16 %**, au lieu de 35 : au-delà, on n'entend plus que le ralenti. On enchaîne alors sur un temps, en écho.
- **A s'en va quand B chante** : 3 s de battement après la première syllabe de B ou le relais (4,5 s si B chante dès ses quatre premières secondes) ; ensuite la note
  baisse, et le mix est refusé 2 s plus loin.
- **Les basses de A tiennent jusqu'à la dernière mesure** ; sous une intro de B déjà lancée, la boucle recule de 4 dB sur ses deux dernières mesures, puis part en écho.
- **Écho** : trois quarts d'un temps, doublés tant que le retard est sous 0,42 s.
- **Sortie filtrée** : un long mix calé (au moins deux mesures après le relais) finit par 9 s (ou 4 mesures, au plus 80 % de ce qui reste) où A recule de 12 dB et perd ses
  graves (passe-haut jusqu'à 450 Hz), puis sa dernière frappe part en écho, au lieu de s'arrêter d'un coup.
- **Passage emprunté** : si B n'a pas assez d'instrumental au début, un de ses passages sans voix (4, 2 ou 1 mesures, 7 à 24 s en tout) tourne sous la fin de A, puis B
  démarre, entier. Le passage peut être loin dans le titre : l'application le décode à part.
- **Échange au milieu** : dans un mix calé de plus de 3 mesures (7 s au moins), B arrive sans basses et en retrait dans les médiums ; vers le milieu, sur un « 1 », après un temps sans basses, basses et
  batterie changent de main d'un coup. A ne garde que sa voix et ses mélodies (aigus -8 dB), puis part filtré (passe-haut jusqu'à 1 100 Hz) ou en écho. Il faut que B
  ait de vraies basses à cet endroit. Si A n'en a déjà plus, celles de B entrent sans attendre.
- **Montée** : quand les basses de B tombent pile au relais, A est filtré de plus en plus haut (130 puis 520 Hz) sur ses deux dernières mesures. Quand B n'a pas de basses à
  échanger, ce sont les aigus puis les médiums de A qui cèdent sur les quatre dernières.
- **Longueurs alternées** : un mix calé vise 9 s (13 au plus) après un mix de plus de 12,5 s, et 17 s (22 au plus) après un court. Pour le premier mix, c'est la paire de
  titres qui décide, toujours pareil. Le style doux vise 18 s. L'application donne la longueur du mix précédent (`lastLength`).
- **Reflux du passage** : avant que B reparte de son vrai début, le passage emprunté descend bande par bande vers le niveau de ce début, sur ses deux dernières mesures (3,8 s
  au plus) ; le raccord ne s'entend plus comme une marche.
- **Entrées et sorties douces** : B se découvre en quelques secondes au lieu d'arriver d'un coup ; après un long mix, A s'efface sur une mesure et demie (3,5 s au plus), et
  finit en réverbération si B reprend presque à vide.
- **Passage de relais** : quand le vrai chant de A s'arrête sur une charnière, B part de son vrai début 2 ou 4 mesures plus tôt, sans ses basses, sous les dernières phrases, et les prend à cet endroit.
  B doit déjà avoir une intro pleine, et ne pas encore chanter vraiment (voix tenue 4 s). Rien n'est coupé ni bouclé. La fin du vrai chant ignore les mots isolés qui suivent (lignes d'au plus 26 signes, moitié
  moins denses que le reste, voix moyenne sous 0,45) ; sans paroles, elle se lit sur la voix entendue. Note : +0,08.
- **Batterie gardée** : si B a un passage calme puis repart (aigus +3,5 dB ou niveau +2,5 dB, à moins de 4 dB de son plein), A garde sa batterie (sans basses, médiums -9 dB, +1,5 dB) jusqu'à la reprise, où elle
  s'arrête net, filtrée et en écho. Refusé si le passage de B est presque muet (9 dB sous son niveau) : on entendrait un trou. Note : +0,05.
- **Une intro discrète est relevée** de 5 dB au plus sous A, puis revient à son niveau au relais : sinon, le mix sonne comme un vieux fondu enchaîné.

## 6. Sans calage

- **Fondu** : 2 à 12 s (8 s souhaitées ; 10 en doux, 6 en énergique), posé sur une mesure si possible, enveloppant la fin de la musique :
  `0,17 + 0,10 énergie + 0,12 place + 0,10 durée + 0,16 voix - musique perdue - 0,02 × secondes de batteries superposées`. A garde sa place tant qu'il chante.
  Quand les deux grilles sont sûres, l'entrée glisse de moins d'une demi-seconde pour qu'**au croisement (45 % du fondu) un temps de A tombe sur un temps
  de B**. Les tempos restent les leurs : l'écart ne revient qu'ensuite, quand A s'efface. Mesuré sur 300 enchaînements d'essai : écart médian au
  croisement de 130 ms à 3 ms.
- **Enchaînement direct** : 0,42 à 0,50 selon la netteté de la fin (0,08 de moins en énergique).
- **Écho** (0,53 à 0,59, temps sûrs) ou **réverbération** (0,53 à 0,57, temps incertains ; 0,06 de moins sinon) : seulement si A se termine net. B part au temps suivant.
- **Boucle et écho** (0,50 + 0,06 énergie + 0,08 phrase, +0,06 en boucle, moins la musique perdue ; +0,07 en énergique et +0,02 en normal si B frappe
  d'entrée, 0,03 de moins si les tempos permettaient un calage) : rien à superposer (tempos trop éloignés, ou deux voix), temps de A à 0,8 et « 1 » à 0,6. Les 4, 2 ou 1 dernières mesures de A (3 à 12 s) reviennent une fois ; sur la dernière mesure, un passe-haut
  monte à 320 Hz, puis tout s'arrête et part en écho **sur le premier temps de B**. L'écho revient sur les temps de B, pas sur ceux de A. Boucle sans voix seulement, et s'il reste assez de fichier ; sinon l'écho seul.

## 7. Choix

La meilleure note gagne, avec une préférence de DJ hors du style doux : une sortie en écho passe devant un fondu à moins de 0,07, et un mix calé devant
l'un ou l'autre à moins de 0,06. Sur 300 enchaînements d'essai, les fondus passent de 28 à 10 %. Si la technique est celle du mix précédent et qu'une autre est à moins de 0,05, l'autre passe devant : c'est
la seule règle de variété. Le journal garde la note, les six critères, les raisons et les quatre meilleures autres techniques.

## 8. Son

- Courbes (`lanes`) : volume, trois bandes (220 Hz, 1,1 kHz, 4,2 kHz), passe-haut, écho, réverbération, correction de sonie (`makeUp`, de -3 à +2 dB).
  **Relais des basses** : d'ordinaire au relais. Si l'intro de B n'en a pas encore, il attend la première mesure où elles arrivent ou dépassent celles
  de A, au plus tard aux 70 % de la fin du mix ; A garde sa place jusque-là, sauf si les deux chantent. Il se fait en un temps (deux en doux) et
  se termine pile sur le « 1 » : jamais deux lignes de basse pleines, et le premier coup de B est entier.
- Sonie visée : `gain = min(0, -10 - loudness)` dB, la même pour les deux applications. Jamais plus fort que l'original.
- Chaque coup de batterie étiré est remplacé par l'original, dans la bande où il frappe (grave, plus de 200 Hz ou plus de 2 kHz), sur 30 à 100 ms.
- La fin de A (`Stem`) est rendue d'avance : étirement sans changer la hauteur, filtres, effets. Sous 0,55 % d'écart, simple lecture. Raccord d'une boucle : 14 ms, juste avant le premier coup, qui revient entier.
- **Volume prévu d'avance** (`Guard`) : tout le mix est calculé une fois ; là où il dépasserait, le volume baisse lentement avant. Le limiteur ne sert qu'en
  dernier recours, il ne bat donc pas au rythme des basses (craquements).
- Le fil audio filtre B, ajoute ces échantillons et applique cette courbe. Ni allocation, ni verrou, ni libération.

## 9. Du plan au lecteur

**Jamais de blanc** (iOS). Un album écouté dans l'ordre s'enchaîne sans analyse. Si l'analyse n'est pas prête 14 s avant la fin, ou si la préparation
échoue pour de bon, B part quand même à la dernière note de A. Le journal dit pourquoi il n'y a pas eu de mix.

**iOS** (`MixEngine.swift`, `deck.*`) : deux `AVPlayer`. Celui de A joue la fin rendue et la tête de B, calées à l'échantillon.
Celui de B démarre en silence 5 s avant `hand`. L'écart réel entre les deux est mesuré ; au-delà de 6 ms, B est relancé (trois fois au plus) sans que rien
ne s'entende. Puis B porte lui-même la fin de A après une couture de 30 ms, et l'écart restant se résorbe à 0,2 %. Sans tête, B démarre à `t = 0` et
n'est relancé qu'au-delà de 45 ms.

**Android** (`MixSink.kt`, `line.*`) : un seul `ExoPlayer`, une seule sortie. A porte la tête de B et s'arrête à `hand`, B suit à
`bHand` et porte ce qui reste de A. Il n'y a rien à mesurer entre deux lecteurs. La position affichée vient de la correspondance tenue par `Line`.

Avant de rendre, un extrait de ce que joue le lecteur est comparé au fichier (corrélation d'au moins 0,9) : s'ils diffèrent, pas de mix.

Saut, « suivant », file modifiée, réglage changé : le mix prêt est abandonné, A reprend sa lecture normale en 80 ms, un nouveau plan est fait
depuis la position actuelle (quatre fois au plus). Une pause suspend tout sans rien perdre.

## 10. Modifier ces règles

1. Changer le cœur, puis relancer `automix_tests` et le banc de mesure (`automix/README.md`).
2. Si les décisions changent volontairement, régénérer les vecteurs et relire leur différence.
3. Les tests Swift et Kotlin doivent repasser sans modification.
