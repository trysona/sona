package fr.sona.quest

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.text.Normalizer

/** La plateforme de la page de l'artiste : celle de son vrai compte pour un exclu, sinon celle du titre. */
val Track.artistRouteSource: String get() = artistSource ?: source

val Track.key: String get() = "$source:$sourceId"

/** « EXCLU · 2019 » : la pastille d'un titre introuvable ailleurs (null : pas de pastille). */
val Track.tagLabel: String?
    get() = tag?.takeIf { source == "exclusive" }?.let { listOfNotNull(it.uppercase(), year).joinToString(" · ") }

/** Nom affiché de l'artiste à identités, le même que sur l'iPhone et le site. */
const val ARCHIVE_NAME = "FEMTO"

fun plain(text: String): String = Normalizer.normalize(text, Normalizer.Form.NFKD).replace(Regex("\\p{M}+"), "").lowercase()

private val PNL = setOf("pnl", "ademo", "n o s", "nos")

private fun isPnl(artist: String): Boolean {
    val first = artist.split(Regex(",|&|\\bfeat\\b\\.?|\\bft\\b\\.?", RegexOption.IGNORE_CASE)).first()
    return plain(first).replace(Regex("[^\\p{L}\\p{N}]+"), " ").trim() in PNL
}

/** Les exclus d'un même artiste : une carte de la page Exclus. */
data class ExclusiveGroup(val key: String, val source: String?, val artistId: String?, val name: String, val archive: Boolean, val tracks: List<Track>) {
    val cover: String? get() = ExclusiveGroups.photos[key] ?: tracks.firstNotNullOfOrNull { it.coverUrl }
    val label: String get() = if (archive) ARCHIVE_NAME else name

    /** Un artiste d'une plateforme (archives comprises) a sa vraie page ; les autres n'existent que dans les exclus. */
    val route: Route
        get() = if (key != "pnl" && source != null && source != "exclusive" && artistId != null) Route.ArtistPage(source, artistId, label, cover)
        else Route.ExclusiveArtist(key, label)

    /** Ses singles et albums, dans l'ordre des titres. */
    val releases: List<Route.ExclusiveRelease>
        get() = tracks.filter { !it.album.isNullOrBlank() }.groupBy { it.album!! }
            .map { (album, list) -> Route.ExclusiveRelease(album, label, list.firstNotNullOfOrNull { it.year }, list.first().coverUrl, list) }
}

object ExclusiveGroups {
    /** Mêmes photos que le site (`ARTIST_IMAGE` dans web/app.js). */
    val photos = mapOf(
        "exclusive:zecki" to "zecki", "exclusive:strano" to "strano", "deezer:252768072" to "saif", "deezer:270946182" to "pato",
        "deezer:348116081" to "chems", "deezer:9197980" to "damso", "deezer:162070292" to "kerchak", "deezer:5542343" to "ninho",
        "deezer:121672292" to "werenoi", "exclusive:enk2" to "enk2", "deezer:7668530" to "ziak", "deezer:2957" to "zed", "deezer:135429392" to "blk140",
    ).mapValues { "https://trysona.fr/img/${it.value}.jpg" }

    fun of(tracks: List<Track>): List<ExclusiveGroup> = tracks
        .groupBy { t -> if (isPnl(t.artist)) "pnl" else t.artistSourceId?.let { "${t.artistRouteSource}:$it" } ?: "n:${plain(t.artist)}" }
        .map { (key, list) ->
            // Le nom le plus fréquent : chez un artiste à identités, chaque titre porte le nom de son identité.
            val name = if (key == "pnl") "PNL" else list.groupingBy { it.artist }.eachCount().maxBy { it.value }.key
            val first = list.first()
            ExclusiveGroup(
                key, first.artistSourceId?.let { first.artistRouteSource }, first.artistSourceId, name, key != "pnl" && list.any { it.persona != null },
                list.sortedWith(compareBy({ it.persona.orEmpty() }, { it.album.orEmpty() }, { it.trackNumber ?: 0 }, { it.title })),
            )
        }
        .sortedBy { plain(it.label) }

    /** Le groupe de cette clé, ou celui qui porte cet artiste (rangé ailleurs, PNL par exemple). */
    fun find(tracks: List<Track>, key: String): ExclusiveGroup? {
        val all = of(tracks)
        return all.firstOrNull { it.key == key } ?: all.firstOrNull { g -> g.tracks.any { "${it.artistRouteSource}:${it.artistSourceId}" == key } }
    }

    /** Les exclus qui correspondent à une recherche : chaque mot tapé commence un mot de la fiche. */
    fun search(tracks: List<Track>, text: String): List<Track> {
        fun words(x: String) = " " + plain(x).replace(Regex("[^\\p{L}\\p{N}]+"), " ").trim()
        val wanted = words(text).trim().split(' ').filter { it.isNotBlank() }
        if (wanted.isEmpty()) return emptyList()
        return tracks.filter { t -> words("${t.title} ${t.artist} ${t.album.orEmpty()} ${t.persona.orEmpty()}").let { line -> wanted.all { " $it" in line } } }
    }
}

/** La page de l'artiste d'un titre, si on la connaît. */
fun Track.artistRoute(): Route? = artistSourceId?.let {
    if (artistRouteSource == "exclusive") Route.ExclusiveArtist("exclusive:$it", artist) else Route.ArtistPage(artistRouteSource, it, artist, null)
}

/**
 * Annonce au serveur les titres qu'on va sans doute lancer (suite de la file, titre visé, haut de la page) : il cherche
 * leur adresse d'avance, sans rien télécharger, et le son démarre aussitôt.
 */
object Ahead {
    private val asked = HashMap<String, Long>()
    private const val AGAIN_MS = 20 * 60_000L

    fun announce(tracks: List<Track>) {
        val now = System.currentTimeMillis()
        val fresh = tracks.filter { t -> t.released && t.source != "upload" && now - (asked[t.key] ?: 0L) > AGAIN_MS }.distinctBy { it.key }.take(5)
        if (fresh.isEmpty() || !Hub.loggedIn.value) return
        if (asked.size > 400) asked.clear()
        fresh.forEach { asked[it.key] = now }
        Hub.scope.launch { withContext(Dispatchers.IO) { runCatching { Hub.api.ahead(fresh) } } }
    }
}
