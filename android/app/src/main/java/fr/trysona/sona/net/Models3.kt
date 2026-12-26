package fr.trysona.sona.net

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

@Serializable
data class RecentPlay(
    @SerialName("played_at") val playedAt: String = "",
    val title: String = "", val artist: String = "", val album: String? = null,
    val source: String? = null,
    @SerialName("source_id") val sourceId: String? = null,
    @SerialName("artist_source_id") val artistSourceId: String? = null,
    @SerialName("album_source_id") val albumSourceId: String? = null,
    @SerialName("cover_url") val coverUrl: String? = null,
    @SerialName("duration_seconds") val durationSeconds: Int? = null,
    val origin: String = "",
) {
    val id: String get() = "$playedAt|$title|$artist"
    val track: Track?
        get() = if (source.isNullOrEmpty() || sourceId == null) null else
            Track(source, sourceId, title, artist, album, null, durationSeconds, coverUrl, artistSourceId, albumSourceId)
}

@Serializable
data class RankedStat(
    val name: String = "", val subtitle: String? = null, val plays: Int = 0, val minutes: Int = 0,
    @SerialName("cover_url") val coverUrl: String? = null,
    val source: String? = null,
    @SerialName("source_id") val sourceId: String? = null,
    @SerialName("picture_url") val pictureUrl: String? = null,
) { val id: String get() = "$name|${subtitle ?: ""}" }

@Serializable
data class StatBucket(val label: String = "", val plays: Int = 0, val minutes: Int = 0)

@Serializable
data class StatsReport(
    val period: String = "", val offset: Int = 0, val label: String = "",
    val plays: Int = 0, val minutes: Int = 0, val artists: Int = 0, val tracks: Int = 0, val albums: Int = 0,
    @SerialName("previous_plays") val previousPlays: Int = 0,
    @SerialName("top_artists") val topArtists: List<RankedStat> = emptyList(),
    @SerialName("top_tracks") val topTracks: List<RankedStat> = emptyList(),
    @SerialName("top_albums") val topAlbums: List<RankedStat> = emptyList(),
    val timeline: List<StatBucket> = emptyList(),
    val hours: List<Int> = emptyList(),
    val weekdays: List<Int> = emptyList(),
    val discoveries: List<RankedStat> = emptyList(),
    @SerialName("top_hour") val topHour: Int? = null,
    @SerialName("top_weekday") val topWeekday: String? = null,
    @SerialName("streak_days") val streakDays: Int = 0,
    @SerialName("first_play") val firstPlay: String? = null,
)

@Serializable
data class PlaylistEntry(@SerialName("entry_id") val entryId: Int, val track: Track)

@Serializable
data class UserPlaylist(
    val id: Int,
    val name: String = "",
    val description: String? = null,
    @SerialName("cover_url") val coverUrl: String? = null,
    val covers: List<String> = emptyList(),
    val origin: String? = null,
    @SerialName("track_count") val trackCount: Int = 0,
    @SerialName("duration_seconds") val durationSeconds: Int = 0,
    @SerialName("import_status") val importStatus: String = "",
    @SerialName("import_total") val importTotal: Int? = null,
    @SerialName("import_done") val importDone: Int = 0,
    @SerialName("import_missing") val importMissing: Int = 0,
    @SerialName("import_error") val importError: String? = null,
    @SerialName("updated_at") val updatedAt: String = "",
    val entries: List<PlaylistEntry>? = null,
    val visibility: String? = null,
    @SerialName("is_owner") val isOwner: Boolean? = null,
    @SerialName("owner_name") val ownerName: String? = null,
    @SerialName("can_edit") val canEdit: Boolean? = null,
) {
    val tracks: List<Track> get() = entries.orEmpty().map { it.track }
    val importing: Boolean get() = importStatus == "importing"
    val importFailed: Boolean get() = importStatus == "failed"
    val editable: Boolean get() = canEdit ?: true
    val mine: Boolean get() = isOwner ?: true
    val visibilityLabel: String get() = when (visibility) { "friends" -> "Visible par tes amis"; "collaborative" -> "À plusieurs"; else -> "Privée" }
}

@Serializable
data class Mix(val id: String, val title: String = "", val subtitle: String = "", val covers: List<String> = emptyList(), val tracks: List<Track> = emptyList())

@Serializable
data class FriendNowPlaying(val track: Track, @SerialName("started_at") val startedAt: String = "")

@Serializable
data class FriendPlay(
    @SerialName("played_at") val playedAt: String = "",
    val title: String = "", val artist: String = "", val album: String? = null,
    @SerialName("cover_url") val coverUrl: String? = null,
    val source: String? = null,
    @SerialName("source_id") val sourceId: String? = null,
    @SerialName("artist_source_id") val artistSourceId: String? = null,
    @SerialName("album_source_id") val albumSourceId: String? = null,
    @SerialName("duration_seconds") val durationSeconds: Int? = null,
) {
    val id: String get() = "$playedAt|$title"
    val track: Track?
        get() = if (source.isNullOrEmpty() || sourceId == null) null else
            Track(source, sourceId, title, artist, album, null, durationSeconds, coverUrl, artistSourceId, albumSourceId)
}

@Serializable
data class FriendRanked(
    val name: String = "", val subtitle: String? = null, val plays: Int = 0,
    @SerialName("cover_url") val coverUrl: String? = null,
    val source: String? = null,
    @SerialName("source_id") val sourceId: String? = null,
)

@Serializable
data class Friend(
    @SerialName("account_id") val accountId: Int,
    val username: String = "",
    @SerialName("display_name") val displayName: String? = null,
    @SerialName("avatar_url") val avatarUrl: String? = null,
    @SerialName("now_playing") val nowPlaying: FriendNowPlaying? = null,
    @SerialName("last_play") val lastPlay: FriendPlay? = null,
    val compatibility: Int? = null,
    @SerialName("shared_artists") val sharedArtists: List<String>? = null,
    @SerialName("top_artists") val topArtists: List<FriendRanked>? = null,
    @SerialName("top_tracks") val topTracks: List<FriendRanked>? = null,
    val recent: List<FriendPlay>? = null,
    val playlists: List<UserPlaylist>? = null,
) { val name: String get() = displayName ?: username }

@Serializable
data class ServerHealth(val status: String = "", val version: String? = null)

@Serializable
data class RecapPersonality(val title: String = "", val emoji: String = "", val description: String = "")

@Serializable
data class RecapDay(val label: String = "", val minutes: Int = 0)

@Serializable
data class RecapRank(val rank: Int = 0, val total: Int = 0)

@Serializable
data class Recap(
    val period: String = "", val offset: Int = 0, val label: String = "",
    val plays: Int = 0, val minutes: Int = 0, @SerialName("previous_minutes") val previousMinutes: Int = 0,
    val artists: Int = 0, val tracks: Int = 0,
    @SerialName("top_artists") val topArtists: List<RankedStat> = emptyList(),
    @SerialName("top_tracks") val topTracks: List<RankedStat> = emptyList(),
    @SerialName("top_albums") val topAlbums: List<RankedStat> = emptyList(),
    val discoveries: List<RankedStat> = emptyList(),
    @SerialName("discovered_count") val discoveredCount: Int = 0,
    @SerialName("top_hour") val topHour: Int? = null, @SerialName("top_weekday") val topWeekday: String? = null,
    @SerialName("streak_days") val streakDays: Int = 0,
    @SerialName("biggest_day") val biggestDay: RecapDay? = null,
    val personality: RecapPersonality? = null,
    @SerialName("friends_rank") val friendsRank: RecapRank? = null,
    @SerialName("favourite_track") val favouriteTrack: Track? = null,
    /** Seulement pour le récap de l'année d'une édition Sonadump. */
    val sonadump: Sonadump? = null,
)
