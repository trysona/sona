package fr.trysona.sona.net

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

/** Modèles de l'API (équivalents de `Models.swift`) : mêmes noms JSON, tous les champs optionnels hors identité. */

/** « Titre (feat. X) » : le feat se lit à part, sous le titre, comme sur une pochette (`FeatSplit` sur iPhone). */
object FeatSplit {
    private val inside = Regex("""\s*[(\[]\s*(?:feat|ft|featuring)\.?\s+([^)\]]+)[)\]]""", RegexOption.IGNORE_CASE)
    /** « Titre feat. X » sans parenthèses (YouTube, SoundCloud, exclus) : tout ce qui suit est l'invité. */
    private val loose = Regex("""\s+(?:feat\.?|ft\.?|featuring)\s+([^()\[\]]+)$""", RegexOption.IGNORE_CASE)
    private val between = Regex("""\s*,\s*|\s+(?:&|and|et|x)\s+""", RegexOption.IGNORE_CASE)

    fun split(text: String): Pair<String, String?> {
        val m = inside.find(text) ?: loose.find(text) ?: return text to null
        return text.removeRange(m.range).trim() to m.groupValues[1].trim()
    }

    /** « Niska & Gazo », « Niska, Gazo and SDM » → les noms, un par un. */
    fun names(feat: String?): List<String> = feat?.split(between).orEmpty().map { it.trim() }.filter { it.isNotEmpty() }
}

@Serializable
data class TrackArtist(
    val name: String = "",
    @SerialName("source_id") val sourceId: String? = null,
    val source: String? = null,
    val role: String? = null,
)

@Serializable
data class Track(
    val source: String,
    @SerialName("source_id") val sourceId: String,
    val title: String = "",
    val artist: String = "",
    val album: String? = null,
    val year: String? = null,
    @SerialName("duration_seconds") val durationSeconds: Int? = null,
    @SerialName("cover_url") val coverUrl: String? = null,
    @SerialName("artist_source_id") val artistSourceId: String? = null,
    @SerialName("album_source_id") val albumSourceId: String? = null,
    val bpm: Double? = null,
    @SerialName("disc_number") val discNumber: Int? = null,
    @SerialName("track_number") val trackNumber: Int? = null,
    val artists: List<TrackArtist>? = null,
    @SerialName("artist_source") val artistSource: String? = null,
    val tag: String? = null,
    val exclusive: Boolean? = null,
    val quality: String? = null,
    val lossless: Boolean? = null,
    val versions: Int? = null,
    val persona: String? = null,
    val released: Boolean? = null,
    @SerialName("release_date") val releaseDate: String? = null,
) {
    val id: String get() = "$source:$sourceId"
    val artistRouteSource: String get() = artistSource ?: source
    val isReleased: Boolean get() = released ?: true

    /** Le titre à l'écran, sans son « (feat. X) » : les invités s'affichent avec l'artiste. [title] reste intact (son, paroles, stats). */
    val shownTitle: String get() = FeatSplit.split(title).first.ifEmpty { title }

    /** Les invités à montrer, lus sur la fiche ou dans le titre : ceux qui ne sont pas déjà dans le nom de l'artiste. */
    val featuredArtists: List<TrackArtist>
        get() {
            val (shown, feat) = FeatSplit.split(title)
            val inTitle = feat.takeIf { shown.isNotEmpty() }
            val all = artists.orEmpty()
            if (all.isEmpty() && inTitle == null) return emptyList()
            val seen = " ${words("$artist $shown")} "
            val named = inTitle?.let { " ${words(it)} " }.orEmpty()
            // Le titre dit qui est l'invité, même quand la fiche le compte parmi les artistes principaux.
            val out = all.filter { a -> words(a.name).let { it.isNotEmpty() && " $it " !in seen } }
                .map { if (" ${words(it.name)} " in named) it.copy(role = "featured") else it }.toMutableList()
            // Fiche sans ses artistes (listes, recherche) : les noms du titre suffisent.
            for (name in FeatSplit.names(inTitle)) {
                val w = words(name)
                val known = out.any { a -> words(a.name).let { " $it " in " $w " || " $w " in " $it " } }
                if (w.isNotEmpty() && !known && " $w " !in seen) out += TrackArtist(name, role = "featured")
            }
            return out
        }

    /** « Favé (feat. RnBoi) » : l'artiste et ses invités, sauf ceux déjà lisibles dans son nom ou dans le titre. */
    val artistLine: String
        get() {
            // Un titre en commun : « Gazo & Tiakola », « Werenoi, Damso & Ninho » ; les invités restent en « feat. ».
            val (mains, guests) = featuredArtists.partition { it.role == "main" }
            val line = if (mains.isEmpty()) artist else "${(listOf(artist) + mains.dropLast(1).map { it.name }).joinToString(", ")} & ${mains.last().name}"
            return if (guests.isEmpty()) line else "$line (feat. ${guests.joinToString(", ") { it.name }})"
        }
    val durationLabel: String get() = durationSeconds?.let { "%d:%02d".format(it / 60, it % 60) } ?: "--:--"
}

@Serializable
data class Album(
    val source: String,
    @SerialName("source_id") val sourceId: String,
    val title: String = "",
    val artist: String = "",
    @SerialName("artist_source_id") val artistSourceId: String? = null,
    val year: String? = null,
    @SerialName("cover_url") val coverUrl: String? = null,
    @SerialName("track_count") val trackCount: Int? = null,
    @SerialName("duration_seconds") val durationSeconds: Int? = null,
    val tracks: List<Track> = emptyList(),
    @SerialName("release_date") val releaseDate: String? = null,
    val upcoming: Boolean? = null,
    /** Album en commun : ses artistes ([artist] les nomme déjà tous). */
    val artists: List<TrackArtist> = emptyList(),
) {
    val id: String get() = "$source:$sourceId"
    /** « FLEURS (feat. Tiakola) » : l'invité passe du nom de l'album à la ligne de l'artiste, comme pour un titre. */
    val shownTitle: String get() = FeatSplit.split(title).first.ifEmpty { title }
    val artistLine: String get() = FeatSplit.split(title).let { (shown, feat) -> if (shown.isEmpty() || feat == null) artist else "$artist (feat. $feat)" }
}

@Serializable
data class Artist(
    val source: String,
    @SerialName("source_id") val sourceId: String,
    val name: String = "",
    @SerialName("picture_url") val pictureUrl: String? = null,
    val fans: Int? = null,
) { val id: String get() = "$source:$sourceId" }

@Serializable
data class ArtistBio(val text: String = "", val url: String? = null, val source: String? = null)

/** Logo et couleur de marque Apple Music d'un artiste (la boucle vidéo n'est pas reprise). */
@Serializable
data class MotionVideo(val logo: String? = null, val accent: String? = null, @SerialName("dark_logo") val darkLogo: Boolean? = null)

@Serializable
data class ArtistAlbums(
    val upcoming: List<Album>? = null,
    val albums: List<Album> = emptyList(),
    val singles: List<Album> = emptyList(),
    @SerialName("other_versions") val otherVersions: List<Album>? = null,
)

@Serializable
data class RadioStation(val id: String, val title: String = "", @SerialName("picture_url") val pictureUrl: String? = null)

@Serializable
data class RadioGroup(val title: String = "", val radios: List<RadioStation> = emptyList())

@Serializable
data class SearchResponse(
    @SerialName("query_id") val queryId: String = "",
    val provider: String? = null,
    val total: Int = 0,
    val tracks: List<Track> = emptyList(),
)

@Serializable
data class SearchSuggestion(
    val kind: String = "",
    val text: String = "",
    val subtitle: String? = null,
    @SerialName("picture_url") val pictureUrl: String? = null,
    val source: String = "",
    @SerialName("source_id") val sourceId: String = "",
    @SerialName("artist_source_id") val artistSourceId: String? = null,
)

@Serializable
data class ResolvedLink(val kind: String, val track: Track? = null, val album: Album? = null, val artist: Artist? = null)

@Serializable
data class LibraryItem(
    val kind: String,
    val source: String,
    @SerialName("source_id") val sourceId: String,
    val title: String = "",
    val subtitle: String? = null,
    @SerialName("cover_url") val coverUrl: String? = null,
    @SerialName("added_at") val addedAt: String = "",
    val track: Track? = null,
) { val id: String get() = "$kind:$source:$sourceId" }

@Serializable
data class LibraryPage(val total: Int = 0, val items: List<LibraryItem> = emptyList())

@Serializable
data class LyricsWord(val time: Double, val text: String = "", val end: Double? = null)

@Serializable
data class LyricsLine(val time: Double? = null, val text: String = "", val words: List<LyricsWord>? = null, val end: Double? = null)

@Serializable
data class Lyrics(
    val synced: Boolean = false,
    val instrumental: Boolean = false,
    val lines: List<LyricsLine> = emptyList(),
    val source: String? = null,
    val approximate: Boolean? = null,
) {
    val sourceName: String? get() = when (source) { "lrclib" -> "LRCLIB"; "netease" -> "NetEase"; "musixmatch" -> "Musixmatch"; else -> source }
}

@Serializable
data class PlayPayload(
    val title: String, val artist: String, val album: String? = null,
    val source: String,
    @SerialName("source_id") val sourceId: String,
    @SerialName("artist_source_id") val artistSourceId: String? = null,
    @SerialName("album_source_id") val albumSourceId: String? = null,
    @SerialName("cover_url") val coverUrl: String? = null,
    @SerialName("duration_seconds") val durationSeconds: Int? = null,
    @SerialName("listened_seconds") val listenedSeconds: Int,
    @SerialName("played_at") val playedAt: String,
    val lat: Double? = null, val lon: Double? = null,
)

@Serializable
data class PlaysBody(val plays: List<PlayPayload>)

@Serializable
data class NowPlayingBody(
    val title: String, val artist: String, val album: String? = null,
    @SerialName("duration_seconds") val durationSeconds: Int? = null,
    val source: String,
    @SerialName("source_id") val sourceId: String,
    @SerialName("cover_url") val coverUrl: String? = null,
    @SerialName("artist_source_id") val artistSourceId: String? = null,
    @SerialName("album_source_id") val albumSourceId: String? = null,
    @SerialName("position_seconds") val positionSeconds: Double = 0.0,
)

@Serializable
data class SourceBody(val source: String, @SerialName("source_id") val sourceId: String)

@Serializable
data class UserSettings(
    val quality: String = "best", val format: String = "auto", val autoplay: Boolean = true,
    /** Absents si le serveur n'a pas le sosie musical. */
    @SerialName("sosie_enabled") val sosieEnabled: Boolean? = null,
    @SerialName("sosie_show_location") val sosieShowLocation: Boolean? = null,
)
