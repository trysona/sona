package fr.trysona.sona.player

import fr.trysona.sona.net.Album
import java.time.LocalTime

/** Le dessin animé d'une station (voir `ui/LivingArt.kt`). */
enum class ArtMotif { Beams, Pulse, Breath, Heart, Sun, Bars, Waves, Road, Embers, Stripes }

/** Une sélection tenue à jour, ouverte et lue comme n'importe quelle playlist. */
data class Selection(val id: String, val title: String)

/** D'où viennent les titres d'une station. */
sealed interface StationSource {
    /** Radio thématique du serveur. */
    data class Radio(val id: String) : StationSource
    /** Une sélection, mélangée à chaque tirage. */
    data class Selection(val id: String) : StationSource
    data class Artist(val source: String, val id: String) : StationSource
    /** Tes artistes les plus présents, à tour de rôle. */
    data object Mine : StationSource
    /** Des artistes proches des tiens, jamais écoutés. */
    data object Discovery : StationSource
}

/** Une station : un toucher la lance, elle ne s'arrête pas. */
data class Station(
    val id: String, val title: String, val overline: String = "Station de radio", val tagline: String? = null,
    val motif: ArtMotif = ArtMotif.Pulse, val hexes: List<Int> = listOf(0x2A2A33, 0x111116, 0xFFFFFF, 0xBBBBC8),
    /** Station d'artiste : sa pochette à la place du dessin. */
    val coverUrl: String? = null, val source: StationSource,
)

data class Chart(val selection: Selection, val badge: String, val name: String, val footer: String, val hexes: List<Int>) { val id get() = selection.id }

data class Genre(
    val id: String, val title: String, val hexes: List<Int>, val motif: ArtMotif = ArtMotif.Stripes,
    /** Radio du serveur ; sinon, la première sélection sert de station. */
    val radio: String? = null, val selections: List<Selection>,
) {
    val station get() = Station("genre-$id", title, motif = motif, hexes = hexes, source = radio?.let { StationSource.Radio(it) } ?: StationSource.Selection(selections[0].id))
}

/** Stations, classements et genres : les mêmes que `DiscoverCatalog.swift` et `catalogue.js`. */
object DiscoverCatalog {
    val topFrance = Selection("1109890291", "Top France")
    val friday = Selection("1478649355", "Les nouveautés du vendredi")
    val actuRap = Selection("1071669561", "Actu Rap")
    /** La carte de l'année quand ton propre bilan n'est pas encore prêt. */
    const val YEAR = "2026"
    val bestOfYear = Selection("15856105481", "Le meilleur du rap français 2026")

    val mine = Station("mine", "Ta station", tagline = "Tes artistes, et ceux qui leur ressemblent.", hexes = listOf(0xF0503C, 0xB01E4E, 0xFFB36B, 0xFF7A8A), source = StationSource.Mine)
    val discovery = Station(
        "discovery", "Découverte", "Tes mix sur mesure", "Des artistes que tu n'as jamais écoutés.", ArtMotif.Beams,
        listOf(0x1B1464, 0x0B3B5C, 0x7B5CFF, 0x2FD6B5), source = StationSource.Discovery,
    )

    val moods: List<Station> = listOf(
        Station(id = "chill", title = "Détente", tagline = "Des sons apaisants pour souffler un peu.", motif = ArtMotif.Breath,
                hexes = listOf(0x57AEF5, 0x3E8FE0, 0xDDF6FF, 0xFFFFFF), source = StationSource.Selection("1290316405")),
        Station(id = "melancholy", title = "Mélancolie", tagline = "Pour les soirs où ça ne va pas trop.", motif = ArtMotif.Heart,
                hexes = listOf(0xE2483A, 0xB92B3C, 0xFFE1D6, 0xFFFFFF), source = StationSource.Radio("39051")),
        Station(id = "goodmood", title = "Bonne humeur", tagline = "De quoi bien démarrer la journée.", motif = ArtMotif.Sun,
                hexes = listOf(0xF4B033, 0xEE8A2B, 0xFFF6DA, 0xFFFFFF), source = StationSource.Selection("944669465")),
        Station(id = "energy", title = "Énergie", tagline = "Du gros son pour te réveiller.", motif = ArtMotif.Bars,
                hexes = listOf(0xD6246E, 0x6A1B9A, 0xFFE24D, 0xFF7A3D), source = StationSource.Radio("44784")),
        Station(id = "focus", title = "Concentration", tagline = "Pour travailler sans être dérangé.", motif = ArtMotif.Waves,
                hexes = listOf(0x1F7A6B, 0x0F4C5C, 0xC9FFE9, 0xFFFFFF), source = StationSource.Radio("38225")),
        Station(id = "roadtrip", title = "Roadtrip", tagline = "Fenêtres ouvertes, volume à fond.", motif = ArtMotif.Road,
                hexes = listOf(0xFF8A4C, 0x5B2A86, 0xFFFFFF, 0xFFE08A), source = StationSource.Radio("45104")),
        Station(id = "fire", title = "Au coin du feu", tagline = "Au chaud, tout doucement.", motif = ArtMotif.Embers,
                hexes = listOf(0x2B0F0A, 0x120505, 0xFFB45E, 0xFF5A2A), source = StationSource.Radio("39031")),
        Station(id = "acoustic", title = "Pause acoustique", tagline = "Une guitare, une voix, rien d'autre.", motif = ArtMotif.Waves,
                hexes = listOf(0xC98A5B, 0x7A4A35, 0xFFF1DE, 0xFFFFFF), source = StationSource.Radio("38435")),
        Station(id = "sport", title = "Sport", tagline = "Du rap pour ne rien lâcher.", motif = ArtMotif.Bars,
                hexes = listOf(0x101820, 0x05080C, 0x8CFF5A, 0x17C3B2), source = StationSource.Selection("1605267425")),
        Station(id = "party", title = "Faire la fête", tagline = "Tout le monde sur la piste.", motif = ArtMotif.Beams,
                hexes = listOf(0x3A0CA3, 0xB5179E, 0xFFD166, 0xFF5D8F), source = StationSource.Selection("1061059991")),
    )

    /** L'ambiance proposée en haut de l'accueil, selon l'heure. */
    fun mood(hour: Int = LocalTime.now().hour): Station {
        val id = when (hour) { in 5..9 -> "goodmood"; in 10..13 -> "energy"; in 14..17 -> "focus"; in 18..22 -> "chill"; else -> "fire" }
        return moods.first { it.id == id }
    }

    val charts: List<Chart> = listOf(
        Chart(selection = topFrance, badge = "Top 100", name = "France", footer = "En ce moment", hexes = listOf(0xE5322D, 0x1B1F8A, 0xFFFFFF, 0x7FA8FF)),
        Chart(selection = Selection(id = "3155776842", title = "Top monde"), badge = "Top 100", name = "Monde", footer = "En ce moment", hexes = listOf(0xEF4136, 0xF9826C, 0xFFFFFF, 0xFFD9D0)),
        Chart(selection = Selection(id = "15856105481", title = "Le meilleur du rap français 2026"), badge = "Le meilleur", name = "Rap français", footer = "2026", hexes = listOf(0x0B2BD8, 0x0A1466, 0x6FB4FF, 0xFFFFFF)),
        Chart(selection = Selection(id = "15856108561", title = "Le meilleur du R&B français 2026"), badge = "Le meilleur", name = "R&B français", footer = "2026", hexes = listOf(0xC2185B, 0x5E1675, 0xFFB3D1, 0xFFFFFF)),
        Chart(selection = Selection(id = "15856110301", title = "Le meilleur du shatta 2026"), badge = "Le meilleur", name = "Shatta", footer = "2026", hexes = listOf(0x0E8F6E, 0x064B4F, 0xC8FF6B, 0xFFFFFF)),
        Chart(selection = Selection(id = "15856107601", title = "Le meilleur de l'afro France 2026"), badge = "Le meilleur", name = "Afro France", footer = "2026", hexes = listOf(0xF08A24, 0x9C2F14, 0xFFE9A8, 0xFFFFFF)),
    )

    val rapSelections: List<Selection> = listOf(
        actuRap,
        Selection(id = "3272614282", title = "Rapstars"),
        Selection(id = "15856105481", title = "Le meilleur de 2026"),
        Selection(id = "9087294502", title = "Chill Rap FR"),
        Selection(id = "5175061384", title = "Rapstars : années 2010"),
        Selection(id = "1605267425", title = "Rap Training"),
    )

    val genres: List<Genre> = listOf(
        Genre(id = "rapfr", title = "Rap français", hexes = listOf(0x2F6BFF, 0x101B6B, 0x9CC8FF, 0xFFFFFF), radio = "39021", selections = rapSelections),
        Genre(id = "rapus", title = "Rap US", hexes = listOf(0xD7263D, 0x4A0D1C, 0xFF9AA2, 0xFFFFFF), radio = "31021", selections = listOf(
            Selection(id = "1996494362", title = "Rap Bangers"), Selection(id = "6682665064", title = "Fresh Rap"),
            Selection(id = "1719648481", title = "Rap Workout"), Selection(id = "4676818664", title = "Rap des années 2000"),
            Selection(id = "1724212365", title = "Rap des années 90"),
        )),
        Genre(id = "afro", title = "Afro et shatta", hexes = listOf(0xF28C28, 0x9A2A10, 0xFFE08A, 0xFFFFFF), motif = ArtMotif.Sun, selections = listOf(
            Selection(id = "1440933255", title = "Hits Afro France"), Selection(id = "1072714781", title = "Soirée Shatta"),
            Selection(id = "9032932862", title = "Soirée Afro"), Selection(id = "15856110301", title = "Shatta 2026"),
            Selection(id = "1257036831", title = "New Afro"), Selection(id = "7437750224", title = "Afro Chill"),
        )),
        Genre(id = "rnb", title = "R&B", hexes = listOf(0x8E44AD, 0x3B1053, 0xE8B7FF, 0xFFFFFF), motif = ArtMotif.Waves, radio = "30881", selections = listOf(
            Selection(id = "1384018035", title = "Hits R&B France"), Selection(id = "1999466402", title = "R&B Hits"),
            Selection(id = "15856108561", title = "R&B français 2026"), Selection(id = "2021225582", title = "Fresh R&B"),
            Selection(id = "3196481502", title = "Chill R&B"),
        )),
        Genre(id = "pop", title = "Pop", hexes = listOf(0xFF5DA2, 0xB3207A, 0xFFD6EA, 0xFFFFFF), motif = ArtMotif.Pulse, radio = "31061", selections = listOf(
            Selection(id = "3155776842", title = "Top monde"), Selection(id = "1036183001", title = "Pop Essentials"),
            Selection(id = "2532117644", title = "Pop Workout"), Selection(id = "2097558104", title = "Party Hits"),
        )),
        Genre(id = "electro", title = "Électro", hexes = listOf(0x00A7C7, 0x0B2A5B, 0x9BF6FF, 0xFFFFFF), motif = ArtMotif.Bars, radio = "30621", selections = listOf(
            Selection(id = "1902101402", title = "Electronic Hits"), Selection(id = "2249258602", title = "New Dance"),
            Selection(id = "12673058961", title = "Afro House"), Selection(id = "9590427822", title = "Deep House"),
            Selection(id = "1371651955", title = "Chill House"),
        )),
        Genre(id = "chanson", title = "Chanson et variété", hexes = listOf(0x3D5A80, 0x1B263B, 0xE0FBFC, 0xFFFFFF), motif = ArtMotif.Waves, radio = "42522", selections = listOf(
            Selection(id = "957995855", title = "Actu Chanson"), Selection(id = "1189520191", title = "Bleu Blanc Hits"),
            Selection(id = "1420459465", title = "Essentiels variété française"), Selection(id = "700895155", title = "Essentiels chanson française"),
        )),
        Genre(id = "rock", title = "Rock", hexes = listOf(0x8D5524, 0x2C1608, 0xFFD8A8, 0xFFFFFF), radio = "42182", selections = listOf(
            Selection(id = "15980949923", title = "Le meilleur du rock 2026"), Selection(id = "2558770224", title = "Rock the Party"),
            Selection(id = "1402845615", title = "New Alternative"),
        )),
        Genre(id = "latino", title = "Latino", hexes = listOf(0xE63946, 0x9D0208, 0xFFD166, 0xFFFFFF), motif = ArtMotif.Beams, radio = "36791", selections = listOf(
            Selection(id = "178699142", title = "Fuego Latino"), Selection(id = "1273315391", title = "Reggaeton Hits"),
        )),
        Genre(id = "jazz", title = "Jazz", hexes = listOf(0xB08D3C, 0x3A2A0C, 0xFFEFC2, 0xFFFFFF), motif = ArtMotif.Waves, radio = "31031", selections = listOf(
            Selection(id = "1914526462", title = "Chill Jazz"), Selection(id = "1311336155", title = "Jazz Lounge"),
        )),
        Genre(id = "sport", title = "Sport", hexes = listOf(0x2B3A42, 0x0B1215, 0x8CFF5A, 0x17C3B2), motif = ArtMotif.Bars, selections = listOf(
            Selection(id = "1605267425", title = "Rap Training"), Selection(id = "12593959543", title = "Power Sport Hits"),
            Selection(id = "1459249921", title = "La playlist pour courir"), Selection(id = "1719648481", title = "Rap Workout"),
        )),
        Genre(id = "fete", title = "Fête", hexes = listOf(0x7209B7, 0x3A0CA3, 0xFFD166, 0xFF5D8F), motif = ArtMotif.Beams, selections = listOf(
            Selection(id = "1061059991", title = "Soirée au top"), Selection(id = "1072714781", title = "Soirée Shatta"),
            Selection(id = "2097558104", title = "Party Hits"), Selection(id = "1291471565", title = "Dance Party"),
        )),
    )

    private val titles: Map<String, String> by lazy {
        val all = listOf(topFrance, friday, bestOfYear) + charts.map { it.selection } + genres.flatMap { it.selections }
        buildMap { all.forEach { putIfAbsent(it.id, it.title) } }
    }

    fun isSelection(id: String) = id in titles
    fun title(selection: String): String? = titles[selection]
    fun chart(id: String): Chart? = charts.firstOrNull { it.id == id }
    fun genre(id: String): Genre? = genres.firstOrNull { it.id == id }

    /** Une pochette de la sélection pour l'illustrer. Le rang dépend du numéro : deux sélections qui commencent par le même titre n'ont pas la même image. */
    fun cover(album: Album): String? {
        val covers = album.tracks.take(8).mapNotNull { it.coverUrl }
        return if (covers.isEmpty()) album.coverUrl else covers[((album.sourceId.toLongOrNull() ?: 0) / 10 % covers.size).toInt()]
    }
}
