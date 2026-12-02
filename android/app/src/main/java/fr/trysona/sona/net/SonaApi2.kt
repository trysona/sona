package fr.trysona.sona.net

import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import java.util.TimeZone

/** Appels de l'API pour l'accueil, les amis, les stats, les playlists perso et les réglages. */

suspend fun SonaApi.recentPlays(limit: Int = 50): List<RecentPlay> = Api.get("/plays/recent", mapOf("limit" to limit.toString()))
suspend fun SonaApi.mixes(refresh: Boolean = false): List<Mix> = Api.get("/home/mixes", if (refresh) mapOf("refresh" to "true") else emptyMap())
suspend fun SonaApi.dailyTrack(): DailyTrack = Api.get("/home/daily")

suspend fun SonaApi.stats(period: String, offset: Int): StatsReport =
    Api.get("/stats", mapOf("period" to period, "offset" to offset.toString(), "tz" to TimeZone.getDefault().id))

suspend fun SonaApi.friends(): List<Friend> = Api.get("/friends")
suspend fun SonaApi.friend(id: Int): Friend = Api.get("/friends/$id")

suspend fun SonaApi.playlists(): List<UserPlaylist> = Api.get("/me/playlists")
suspend fun SonaApi.userPlaylist(id: Int): UserPlaylist = Api.get("/me/playlists/$id")

suspend fun SonaApi.createPlaylist(name: String, tracks: List<Track> = emptyList()): UserPlaylist =
    Api.post("/me/playlists", Api.json.encodeToString(buildJsonObject {
        put("name", name)
        put("tracks", Api.json.encodeToJsonElement(kotlinx.serialization.builtins.ListSerializer(Track.serializer()), tracks))
    }))

suspend fun SonaApi.renamePlaylist(id: Int, name: String): UserPlaylist =
    Api.json.decodeFromString(Api.send("/me/playlists/$id", "PATCH", body = Api.json.encodeToString(mapOf("name" to name))))

suspend fun SonaApi.deletePlaylist(id: Int) { Api.send("/me/playlists/$id", "DELETE") }

suspend fun SonaApi.addToPlaylist(id: Int, tracks: List<Track>): UserPlaylist =
    Api.post("/me/playlists/$id/tracks", Api.json.encodeToString(buildJsonObject {
        put("tracks", Api.json.encodeToJsonElement(kotlinx.serialization.builtins.ListSerializer(Track.serializer()), tracks))
    }))

suspend fun SonaApi.removeFromPlaylist(id: Int, entryId: Int): UserPlaylist =
    Api.json.decodeFromString(Api.send("/me/playlists/$id/tracks/$entryId", "DELETE"))

suspend fun SonaApi.updateMe(scrobble: Boolean? = null, shareListening: Boolean? = null): AppAccount =
    Api.json.decodeFromString(Api.send("/auth/me", "PUT", body = Api.json.encodeToString(buildJsonObject {
        scrobble?.let { put("scrobble_to_lastfm", it) }
        shareListening?.let { put("share_listening", it) }
    })))

suspend fun SonaApi.updateSettings(quality: String? = null, autoplay: Boolean? = null): UserSettings =
    Api.json.decodeFromString(Api.send("/settings", "PUT", body = Api.json.encodeToString(buildJsonObject {
        quality?.let { put("quality", it) }
        autoplay?.let { put("autoplay", it) }
    })))

suspend fun SonaApi.health(): ServerHealth = Api.get("/health", authenticated = false)

suspend fun SonaApi.recap(period: String, offset: Int): Recap =
    Api.get("/stats/recap", mapOf("period" to period, "offset" to offset.toString(), "tz" to TimeZone.getDefault().id))
