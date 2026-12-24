package fr.trysona.sona.net

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

@Serializable
data class SharedContent(
    val kind: String = "", val source: String = "", @SerialName("id") val sourceId: String = "",
    val title: String = "", val subtitle: String? = null, @SerialName("cover_url") val coverUrl: String? = null,
    val tracks: List<Track> = emptyList(),
)

@Serializable
data class TrackMoment(
    val id: Int, val position: Double = 0.0, val emoji: String = "", val text: String? = null, val name: String = "",
    @SerialName("avatar_url") val avatarUrl: String? = null, @SerialName("is_me") val isMe: Boolean = false,
)

@Serializable
data class PlaceTrack(val title: String = "", val artist: String? = null, val plays: Int = 0)

@Serializable
data class ListeningPlace(
    val lat: Double, val lon: Double, val plays: Int = 0, @SerialName("top_artist") val topArtist: String? = null,
    @SerialName("top_tracks") val topTracks: List<PlaceTrack> = emptyList(), @SerialName("cover_url") val coverUrl: String? = null, val track: Track? = null,
)

@Serializable
data class LoginResponse(@SerialName("session_token") val sessionToken: String, val account: AppAccount)

suspend fun SonaApi.openShare(token: String): SharedContent = Api.get("/shares/$token", authenticated = false)
suspend fun SonaApi.moments(t: Track): List<TrackMoment> = Api.get("/moments/${t.source}/${t.sourceId}")
suspend fun SonaApi.addMoment(t: Track, position: Double, emoji: String, text: String? = null) {
    Api.send("/moments/${t.source}/${t.sourceId}", "POST", body = Api.json.encodeToString(buildJsonObject {
        put("position", position); put("emoji", emoji); text?.let { put("text", it) }
    }))
}
suspend fun SonaApi.deleteMoment(id: Int) { Api.send("/moments/$id", "DELETE") }
suspend fun SonaApi.listeningPlaces(): List<ListeningPlace> = Api.get("/map")
suspend fun SonaApi.loginWithLastfm(token: String): LoginResponse =
    Api.json.decodeFromString(Api.send("/auth/lastfm", "POST", body = Api.json.encodeToString(mapOf("token" to token)), authenticated = false))
suspend fun SonaApi.partiesActive(): List<fr.trysona.sona.party.PartySummary> = Api.get("/party/active")
