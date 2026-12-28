# AutoMix : ce que font les autres

Recherche faite le 26 décembre 2026, avant d'écrire le moteur. Chaque point est classé :

- **Documenté** : écrit par l'éditeur ou les auteurs.
- **Observé** : rapporté par la presse ou des utilisateurs, donc à prendre avec recul.
- **Supposé** : notre déduction, sans preuve.

L'environnement de travail ne laisse pas ouvrir la plupart de ces sites. Les pages marquées ° ont été consultées par
leurs extraits dans un moteur de recherche, pas lues en entier.

## Apple Music

| Point | Statut | Source |
|---|---|---|
| Analyse du son par IA, étirement du temps et calage des temps | Documenté | [Apple, juin 2025](https://www.apple.com/newsroom/2025/06/apple-services-deliver-powerful-features-and-intelligent-updates-to-users-this-fall/)° |
| iOS 27 : palette plus riche (boucles, réverbération, delay…) | Documenté | [Apple Music for Artists](https://artists.apple.com/support/5616-iOS-27-whats-new)° |
| AutoMix toujours coupé par défaut quand on écoute un album | Documenté | même page |
| Peut ne pas enchaîner les titres achetés sur l'iTunes Store | Documenté | [Assistance Apple](https://support.apple.com/en-ug/105067)° |
| Coupé pendant AirPlay | Observé (Apple citée par un tiers) | [apfelpatient](https://www.apfelpatient.com/tips-tricks/apple-music-transitions-setup-automix-or-crossfade)° |
| iOS 26 abusait d'un filtre « sous l'eau » ; iOS 27 l'a presque abandonné | Observé | [9to5Mac](https://9to5mac.com/2026/07/16/ios-27-makes-one-of-my-favorite-apple-music-features-even-better/)° |
| iOS 27 remanie intros et outros et prolonge des sections | Observé | [RouteNote](https://routenote.com/blog/apple-music-automix-upgrade/)° |
| Le défaut le plus reproché : partir trop tôt, jusqu'à 30 s avant la fin, et sauter un couplet | Observé | [TechRadar via Yahoo](https://tech.yahoo.com/audio/articles/apple-music-users-loving-automix-140000012.html)° |
| Choix de la technique par score, repli sur un fondu | Supposé | Apple ne publie pas son algorithme |

**Ce qu'on en tire.** Le balayage de filtre ne doit jamais être l'effet par défaut : c'est le défaut qu'Apple a corrigé.
Le reproche principal est un problème de *placement*, pas d'effet : ne jamais couper une fin chantée vaut plus que n'importe quelle technique.

**Deuxième passage (décembre 2026).** Mesuré sur notre corpus : au-delà de 10 % d'écart de tempo, nous faisions presque toujours un simple fondu,
là où iOS 27 est décrit comme ajustant le tempo et répétant une section
([9to5Mac](https://9to5mac.com/2026/07/16/ios-27-makes-one-of-my-favorite-apple-music-features-even-better/)°, [RouteNote](https://routenote.com/blog/apple-music-automix-upgrade/)°).
Deux changements : le glissement partagé va jusqu'à 16 % (sans voix étirée), et au-delà la dernière mesure tourne, part en écho, et le second titre tombe
sur son premier temps. C'est la sortie en boucle et écho des DJ
([DJ TechTools](https://djtechtools.com/2015/04/05/bpm-transition-trick-using-loop-out-move/)°, [Digital DJ Tips](https://www.digitaldjtips.com/echo-out-any-bpm/)°).
Le choix exact d'Apple entre ces effets n'est pas publié : les seuils sont les nôtres.

**Troisième passage (décembre 2026).** Un journal de mix réel (17 enchaînements) n'en avait **aucun** de calé : tempos trop éloignés, ou temps jugés trop peu sûrs.
Or iOS 27 est décrit comme capable de « remixer des morceaux d'intro ou d'outro, répéter des sections et ajuster le tempo » pour des titres de tempos différents
([9to5Mac](https://9to5mac.com/2026/07/16/ios-27-makes-one-of-my-favorite-apple-music-features-even-better/)°). D'où la boucle qui rejoint le tempo (SPEC, 5 bis).
Sur 300 paires fabriquées, avec des fins et des intros de longueur réaliste (71 titres mesurés d'après leurs paroles synchronisées) :

| | Avant | Boucle qui rejoint le tempo | Avec l'entrée muette | Avec la batterie seule |
|---|---|---|---|---|
| Mix calés sur les temps | 27 % | 47 % | 52 % | 59 % |
| Simples fondus | 51 % | 36 % | 32 % | 28 % |

Sur 20 titres libres mêlés entre eux (électro et orchestral, plus de la moitié classés calmes, donc en fondu par choix) : 41 mix calés avant, 51 après, sur 380.
Écart entre les temps des deux titres pendant la boucle, d'après la vérité du corpus : 2 ms en médiane, moins de 15 ms partout où les deux s'entendent.
Sur le son rendu : aucun clic aux raccords, aucune saturation ajoutée. La batterie seule sert aussi dans une cinquantaine de boucles déjà choisies : sur dix rendus, le creux moyen est de 6,7 dB.
Essayé puis retiré : commencer à changer le tempo sous les dernières paroles. Le changement d'un battement au suivant passait de 1,84 à 1,73 % seulement, pour trois fois plus de rendu et une voix étirée.
Ces chiffres viennent de titres fabriqués, pas d'un téléphone ni de titres du commerce.

## Spotify Mix

- **Documenté** : modes « Auto », « Fade », « Rise », réglage du volume, de l'EQ et des effets, tempo et tonalité affichés
  ([Spotify, août 2025](https://newsroom.spotify.com/2025-08-19/mix-your-favorite-playlists-seamlessly-by-adding-your-own-transitions/)°).
- **Documenté** : Smart Reorder trie une playlist par tempo et tonalité ([février 2026](https://newsroom.spotify.com/2026-02-25/smart-reorder-playlist-mixing/)°).
- **Repris** : le repli « fondu » toujours disponible. **Écarté ici** : l'éditeur manuel et le tri (hors de la mission).

## Logiciels DJ

- **Mixxx** (libre). Chaque titre a une section d'intro et une section d'outro, avec un début et une fin. Le mode par défaut
  aligne la *fin* de l'intro sur la *fin* de l'outro quand l'outro est la plus longue, et les débuts sinon : les deux sections
  passent en entier. Ses auteurs le disent le plus sûr pour des musiques variées
  ([annonce de la 2.3](https://mixxx.org/news/2020-07-09-intro-outro-sections)°). **Repris** : c'est notre règle de placement.
- **djay** : styles Automatic, Fade, Filter, EQ, Echo, Dissolve, Riser ; durée en mesures ou automatique ; meilleur point d'intro
  et d'outro cherché seul ([manuel](https://help.algoriddim.com/user-manual/djay-pro-mac/mixing-basics/using-automix)°).
  Les règles de choix ne sont pas publiées. **Repris** : EQ et écho comme familles. **Écarté** : séparation des pistes en direct
  (modèle lourd, batterie).
- **Rekordbox, Traktor** : grille de temps, tempo synchronisé, tonalité, EQ 3 bandes. Rien de publié sur leur mode automatique
  qui change nos choix.

## Travaux de recherche

- **Vande Veire et De Bie, 2018**, [système DJ complet](https://link.springer.com/article/10.1186/s13636-018-0134-8)° (drum and bass) :
  on trouve les temps, puis les premiers temps, puis les frontières de structure, dans cet ordre. **Repris** tel quel.
- **Zehren, Alunno, Bientinesi, 2020**, [points de mix](https://arxiv.org/abs/2007.08411)° : règles tirées d'entretiens avec des DJ,
  puis nouveauté du signal ; environ 96 % des points jugés bons. **Repris** : règles et nouveauté, sans apprentissage.
- **Argüello, Lanzendörfer, Wattenhofer, 2024**, [CUE-DETR](https://arxiv.org/abs/2407.06823)° : détection sur spectrogramme, apprise sur
  4 710 titres électro. **Écarté** : un seul genre, modèle lourd sur téléphone.
- **Kim et al., 2020**, [1 557 mix réels](https://arxiv.org/abs/2008.10267)° : mesure des tempos, tonalités et durées de transition chez de vrais
  DJ. Nous n'avons pas pu lire les chiffres ; nous ne les citons donc pas.
- **Beat This!**, 2024, [suivi des temps](https://github.com/CPJKU/beat_this)° : code et poids sous licence MIT, 78 Mo ; petit modèle d'environ
  10 Mo dans un [portage Rust](https://docs.rs/crate/beat-this)°. Voir la décision dans `AUTOMIX_PLAN.md`.

## Étirement du temps

| Solution | Licence | Retenu ? |
|---|---|---|
| Signalsmith Stretch | MIT ([attribution chez Qt](https://doc.qt.io/QT-6/qtmultimedia-attribution-signalsmith-stretch.html)°) | **Oui** : même rendu sur les deux systèmes, sans dépendance |
| `AVPlayer` `.spectral` | système | Non : iOS seulement, impossible à mesurer hors d'un iPhone |
| Sonic (Media3) | Apache 2.0 | Non : domaine temporel, pensé pour la voix |
| Rubber Band | GPL ou payante | **Interdit** sans accord |

## Réglage sur de vrais titres

Mesuré sur 14 titres du commerce (rap, zouglou, électro ; jamais ajoutés au dépôt) et 185 morceaux instrumentaux libres d'Ubuntu.

- **Voix.** Au seuil d'origine de YAMNet (0,5), 0 à 5 % des passages rappés étaient reconnus : sous une production forte, une voix y vaut 0,01 à 0,08.
  Deux classes lues en logarithme séparent pourtant bien (aire sous la courbe 0,97). Avec un seuil qui suit le titre : 91 % des passages chantés reconnus,
  96 % des passages sans voix bien classés, moins de 1 % de fausses voix sur les instrumentaux. Vérité : les paroles synchronisées. Le poids des deux
  classes vient des mêmes titres ; en écartant à chaque fois le titre testé, on trouve 85 % et 90 %. Seuls trois nombres sont réglés, le modèle est intact.
- **Grille.** Sur les 12 titres au tempo net, les attaques de la fin tombent à moins de 5 ms de nos temps. Deux titres au jeu libre restent « incertains » : simple fondu.
  Sur les morceaux libres, 124 grilles se disaient sûres ; trois étaient fausses (180 lu pour 120), toutes venues d'un second essai de tempo moins net
  que le premier. Il doit maintenant tenir à peu près aussi bien : ces trois morceaux passent en simple fondu, les autres ne changent pas.
- **Batterie étirée.** À vitesse 0,6 à 0,76, une attaque de 17 dB n'en faisait plus que 10 dans l'aigu ; en remettant l'original autour de chaque coup, 12.
  Dans le milieu, 7 devient 11.

- **Résultat** sur les 182 enchaînements possibles entre ces 14 titres : 40 % calés avec les paroles, 30 % sans (37 % et 34 % avant, mais sans paroles les
  deux voix se couvraient 0,6 s en moyenne, jusqu'à 5 s ; 0,2 s maintenant). Avec les paroles, aucune ligne du titre qui part n'est perdue
  et les voix ne se croisent jamais plus d'une seconde. Le reste : des titres chantés jusqu'à la dernière mesure suivis d'un titre chanté dès la première.

## Techniques retenues

Priorité aux deux premières ; les autres demandent plus de confiance dans l'analyse (seuils dans `AUTOMIX_SPEC.md`).

1. Enchaînement sans rien : quand le premier titre finit nettement ou que les deux se suivent déjà.
2. Fondu simple, placé sur la vraie fin du titre.
3. Fondu calé avec échange de basses, aligné sur les phrases (8, 16 ou 32 mesures).
4. EQ 3 bandes progressif, quand les tonalités ou les médiums se gênent.
5. Filtre, écho, réverbération : discrets, quand le tempo ou la tonalité empêche de superposer.
6. Boucle de sortie, coupe sur le premier temps, échange de drop : confiance élevée seulement.

Écarté : double drop (deux basses et deux refrains ensemble, contraire aux règles de la mission), scratch, changement de hauteur
(déforme les voix), séparation des pistes en direct.
