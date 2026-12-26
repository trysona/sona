package fr.trysona.sona.net

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import java.text.Normalizer

/** Texte sans accents ni ponctuation, mots séparés par une espace : comparer des noms, chercher. */
fun words(text: String): String =
    Normalizer.normalize(text, Normalizer.Form.NFKD).replace(Regex("\\p{M}+"), "").lowercase().replace(Regex("[^\\p{L}\\p{N}]+"), " ").trim()

/** Nom affiché de l'artiste à identités, le même que sur l'iPhone et le site. */
const val ARCHIVE_NAME = "FEMTO"

/** Une sortie d'un artiste des exclus : ses titres sont déjà là, pas d'appel au serveur. */
data class ExclusiveRelease(val title: String, val artist: String, val year: String?, val coverUrl: String?, val tracks: List<Track>)

/** Les exclus d'un même artiste : une carte de la page Exclus. */
data class ExclusiveGroup(val key: String, val source: String?, val artistId: String?, val name: String, val archive: Boolean, val tracks: List<Track>) {
    val cover: String? get() = ExclusiveGroups.photos[key] ?: tracks.firstNotNullOfOrNull { it.coverUrl }
    val label: String get() = if (archive) ARCHIVE_NAME else name

    /** Un artiste d'une plateforme (archives comprises) a sa vraie page ; les autres n'existent que dans les exclus. */
    val hasCatalogPage: Boolean get() = key != "pnl" && source != null && source != "exclusive" && artistId != null

    /** Ses singles et albums, dans l'ordre des titres. */
    val releases: List<ExclusiveRelease>
        get() = tracks.filter { !it.album.isNullOrBlank() }.groupBy { it.album!! }
            .map { (album, list) -> ExclusiveRelease(album, label, list.firstNotNullOfOrNull { it.year }, list.firstNotNullOfOrNull { it.coverUrl }, list) }
}

object ExclusiveGroups {
    /** Mêmes photos que le site (`ARTIST_IMAGE` dans web/app.js). */
    val photos = mapOf(
        "exclusive:zecki" to "zecki", "exclusive:strano" to "strano", "deezer:252768072" to "saif", "deezer:270946182" to "pato",
        "deezer:348116081" to "chems", "deezer:9197980" to "damso", "deezer:162070292" to "kerchak", "deezer:5542343" to "ninho",
        "deezer:121672292" to "werenoi", "exclusive:enk2" to "enk2", "deezer:7668530" to "ziak", "deezer:2957" to "zed", "deezer:135429392" to "blk140",
    ).mapValues { "https://trysona.fr/img/${it.value}.jpg" }

    private val pnl = setOf("pnl", "ademo", "n o s", "nos")
    private fun isPnl(artist: String) = words(artist.split(Regex(",|&|\\bfeat\\b\\.?|\\bft\\b\\.?", RegexOption.IGNORE_CASE)).first()) in pnl

    fun of(tracks: List<Track>): List<ExclusiveGroup> = tracks
        .groupBy { t -> if (isPnl(t.artist)) "pnl" else t.artistSourceId?.let { "${t.artistRouteSource}:$it" } ?: "n:${words(t.artist)}" }
        .map { (key, list) ->
            // Le nom le plus fréquent : chez un artiste à identités, chaque titre porte le nom de son identité.
            val name = if (key == "pnl") "PNL" else list.groupingBy { it.artist }.eachCount().maxBy { it.value }.key
            val first = list.first()
            ExclusiveGroup(
                key, first.artistSourceId?.let { first.artistRouteSource }, first.artistSourceId, name, key != "pnl" && list.any { it.persona != null },
                list.sortedWith(compareBy({ it.persona.orEmpty() }, { it.album.orEmpty() }, { it.trackNumber ?: 0 }, { it.title })),
            )
        }
        .sortedBy { words(it.label) }

    /** Le groupe de cette clé, ou celui qui porte cet artiste (rangé ailleurs, PNL par exemple). */
    fun find(tracks: List<Track>, key: String): ExclusiveGroup? {
        val all = of(tracks)
        return all.firstOrNull { it.key == key } ?: all.firstOrNull { g -> g.tracks.any { "${it.artistRouteSource}:${it.artistSourceId}" == key } }
    }

    /** Les exclus qui correspondent à une recherche : chaque mot tapé commence un mot de la fiche. */
    fun search(tracks: List<Track>, text: String): List<Track> {
        val wanted = words(text).split(' ').filter { it.isNotBlank() }
        if (wanted.isEmpty()) return emptyList()
        return tracks.filter { t -> " ${words("${t.title} ${t.artist} ${t.album.orEmpty()} ${t.persona.orEmpty()}")}".let { line -> wanted.all { " $it" in line } } }
    }
}

/** La liste des exclus, gardée cinq minutes : accueil, page Exclus et recherche s'en servent. */
object ExclusiveStore {
    private var list: List<Track> = emptyList()
    private var at = 0L

    suspend fun all(): List<Track> {
        val now = System.currentTimeMillis()
        if (list.isEmpty() || now - at > 5 * 60_000L) { list = SonaApi.exclusives(); at = now }
        return list
    }

    /** Déconnexion : rien du compte précédent ne reste. */
    fun clear() { list = emptyList(); at = 0L }
}

@Serializable data class PersonaList(val personas: List<String> = emptyList())

/** Une sortie (album, EP, single) d'un artiste à identités, bâtie sur ses fichiers. */
@Serializable
data class ArchiveRelease(
    val persona: String = "", val album: String = "", val kind: String = "album", val year: String? = null,
    @SerialName("cover_url") val coverUrl: String? = null, val tracks: List<Track> = emptyList(),
)

@Serializable data class Archive(val personas: List<String> = emptyList(), val releases: List<ArchiveRelease> = emptyList())

/** Le clip d'un titre : l'image et le son arrivent séparément, on les joue ensemble. */
@Serializable
data class ClipInfo(val available: Boolean = false, @SerialName("video_path") val videoPath: String? = null, @SerialName("audio_path") val audioPath: String? = null, val shift: Double? = null)

@Serializable data class TrackCredits(val artists: List<TrackArtist> = emptyList())
@Serializable private data class AheadBody(val tracks: List<SourceBody>)

suspend fun SonaApi.personas(source: String, id: String): List<String> = Api.get<PersonaList>("/artists/$source/$id/personas").personas
suspend fun SonaApi.archive(source: String, id: String): Archive = Api.get("/artists/$source/$id/discography")

/** `mix` : on va le regarder, le serveur prépare le son de Sona calé sur le clip. */
suspend fun SonaApi.clip(t: Track, mix: Boolean = false): ClipInfo =
    Api.get("/tracks/${t.source}/${t.sourceId}/clip", if (mix) mapOf("mix" to "1") else emptyMap())

/** Artistes et invités d'un titre (les résultats de recherche ne donnent que l'artiste principal). */
suspend fun SonaApi.credits(t: Track): List<TrackArtist> = Api.get<TrackCredits>("/tracks/${t.source}/${t.sourceId}/credits", mapOf("details" to "false")).artists

/** « Ces titres vont sans doute être lancés » : le serveur cherche leur adresse d'avance, sans rien télécharger. */
suspend fun SonaApi.ahead(tracks: List<Track>, quality: String) {
    Api.send("/stream/ahead", "POST", mapOf("quality" to quality, "format" to "auto"), Api.json.encodeToString(AheadBody.serializer(), AheadBody(tracks.map { SourceBody(it.source, it.sourceId) })))
}
