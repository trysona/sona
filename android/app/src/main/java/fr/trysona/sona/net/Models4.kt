package fr.trysona.sona.net

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import java.util.TimeZone

@Serializable
data class Release(
    val source: String, @SerialName("source_id") val sourceId: String, val title: String = "", val artist: String = "",
    @SerialName("artist_source_id") val artistSourceId: String? = null, @SerialName("cover_url") val coverUrl: String? = null,
    @SerialName("release_date") val releaseDate: String = "", val kind: String = "", @SerialName("track_count") val trackCount: Int? = null,
) {
    val ageLabel: String
        get() = runCatching {
            val days = java.time.temporal.ChronoUnit.DAYS.between(java.time.LocalDate.parse(releaseDate), java.time.LocalDate.now()).toInt()
            when { days < 1 -> "Aujourd'hui"; days == 1 -> "Hier"; else -> "Il y a $days jours" }
        }.getOrDefault(releaseDate)
}

@Serializable
data class Memory(@SerialName("years_ago") val yearsAgo: Int = 0, val label: String = "", @SerialName("date_label") val dateLabel: String = "", val plays: Int = 0, val tracks: List<Track> = emptyList())

@Serializable
data class SmartPlaylist(val id: String, val title: String = "", val subtitle: String = "", val icon: String = "", val count: Int = 0, val covers: List<String> = emptyList())

@Serializable
data class MoodMix(val mood: String = "", val title: String = "", val emoji: String = "", val subtitle: String = "", val tracks: List<Track> = emptyList())

@Serializable
data class Challenge(val id: String, val title: String = "", val icon: String = "", val value: Int = 0, val goal: Int = 1, val unit: String = "", val done: Boolean = false)

@Serializable
data class Badge(val id: String, val title: String = "", val description: String = "", val icon: String = "", val earned: Boolean = false)

@Serializable
data class BoardEntry(val name: String = "", val value: Int = 0, val me: Boolean = false)

@Serializable
data class Board(val id: String, val title: String = "", val icon: String = "", val unit: String = "", val ranking: List<BoardEntry> = emptyList())

@Serializable
data class ChallengeFriends(val boards: List<Board> = emptyList())

@Serializable
data class Challenges(
    @SerialName("week_label") val weekLabel: String = "", @SerialName("ends_in_days") val endsInDays: Int = 0,
    val challenges: List<Challenge> = emptyList(), val badges: List<Badge> = emptyList(), val friends: ChallengeFriends? = null,
)

@Serializable
data class ImportItem(
    val id: Int, val position: Int = 0, val status: String = "", val reason: String? = null,
    val original: Track, val matched: Track? = null, @SerialName("entry_id") val entryId: Int? = null, val fixed: Boolean = false,
)

@Serializable
data class ImportReport(val playlist: UserPlaylist, val counts: Map<String, Int> = emptyMap(), val items: List<ImportItem> = emptyList())

@Serializable
data class LovedImportStatus(val running: Boolean = false, val total: Int = 0, val done: Int = 0, val added: Int = 0, val missing: Int = 0, val error: String? = null)

suspend fun SonaApi.releases(): List<Release> = Api.get("/releases")
suspend fun SonaApi.upcomingReleases(): List<Album> = Api.get("/releases/upcoming")
suspend fun SonaApi.memories(): List<Memory> = Api.get("/memories", mapOf("tz" to TimeZone.getDefault().id))
suspend fun SonaApi.smartPlaylists(): List<SmartPlaylist> = Api.get("/smart", mapOf("tz" to TimeZone.getDefault().id))
suspend fun SonaApi.smartPlaylist(id: String): List<Track> = Api.get("/smart/$id", mapOf("tz" to TimeZone.getDefault().id))
suspend fun SonaApi.mood(): MoodMix = Api.get("/home/mood", mapOf("tz" to TimeZone.getDefault().id))
suspend fun SonaApi.challenges(): Challenges = Api.get("/challenges", mapOf("tz" to TimeZone.getDefault().id))
suspend fun SonaApi.importReport(playlistId: Int, status: String? = null): ImportReport = Api.get("/me/playlists/$playlistId/import", mapOf("status" to status))
suspend fun SonaApi.fixImportItem(playlistId: Int, itemId: Int, action: String): ImportItem =
    Api.post("/me/playlists/$playlistId/import/$itemId", Api.json.encodeToString(buildJsonObject { put("action", action) }))
suspend fun SonaApi.lovedImportStatus(): LovedImportStatus = Api.get("/library/lastfm-loved/import")
suspend fun SonaApi.startLovedImport(): LovedImportStatus = Api.post("/library/lastfm-loved/import")
