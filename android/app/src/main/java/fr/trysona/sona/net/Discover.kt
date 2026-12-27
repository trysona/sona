package fr.trysona.sona.net

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

/** Appels ajoutés avec les onglets Accueil, Nouveautés et Radio. */

/** Des artistes proches de celui-ci, jamais écoutés. */
suspend fun SonaApi.discoverRadio(source: String, artistId: String, artist: String): List<Track> =
    Api.get("/discover/radio/$source/$artistId", mapOf("artist" to artist))

@Serializable
data class HomeClip(val track: Track, @SerialName("video_id") val videoId: String = "")

@Serializable
data class ClipShelf(val id: String = "", val title: String = "", val items: List<HomeClip> = emptyList())

@Serializable
data class ClipsHome(val sections: List<ClipShelf> = emptyList())

suspend fun SonaApi.clipsHome(): ClipsHome = Api.get("/clips/home")

/** La file entière d'un autre appareil. */
@Serializable
data class ConnectQueue(val index: Int = 0, val name: String? = null, val queue: List<Track> = emptyList())

suspend fun SonaApi.connectQueue(deviceId: String): ConnectQueue = Api.get("/connect/devices/$deviceId/queue")

/** La sortie, comme un album (rangées et affiches). */
val Release.asAlbum: Album get() = Album(source, sourceId, title, artist, artistSourceId, null, coverUrl, trackCount)
