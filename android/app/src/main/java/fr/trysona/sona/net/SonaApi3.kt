package fr.trysona.sona.net

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody

/** Partage, page publique, exclus, administration, reconnaissance, import de playlists. */

@Serializable
data class SonaShare(
    val token: String, val url: String = "", val kind: String = "track", val source: String = "",
    @SerialName("id") val sourceId: String = "", val title: String = "", val subtitle: String? = null,
    @SerialName("cover_url") val coverUrl: String? = null,
    @SerialName("created_at") val createdAt: String = "", @SerialName("expires_at") val expiresAt: String? = null,
    val views: Int = 0, val active: Boolean = true,
) {
    val kindLabel: String get() = when (kind) { "album" -> "Album"; "playlist" -> "Playlist"; else -> "Titre" }
}

@Serializable data class PublicLink(val token: String? = null)
@Serializable data class ExclusiveList(val tracks: List<Track> = emptyList())

@Serializable
data class RecognizeFound(val title: String = "", val artist: String = "", val album: String? = null, @SerialName("cover_url") val coverUrl: String? = null)
@Serializable data class RecognizeResult(val found: RecognizeFound? = null, val track: Track? = null)

@Serializable
data class StreamHealth(
    val state: String = "", val cause: String? = null,
    @SerialName("cause_label") val causeLabel: String? = null, val advice: String? = null,
    @SerialName("recent_ok") val recentOk: Int = 0, @SerialName("recent_failures") val recentFailures: Int = 0,
)
@Serializable data class YtdlpInfo(val version: String? = null)
@Serializable data class CookiesInfo(val present: Boolean = false, @SerialName("logged_in") val loggedIn: Boolean? = null)
@Serializable data class StreamingStatus(val health: StreamHealth = StreamHealth(), val ytdlp: YtdlpInfo = YtdlpInfo(), val cookies: CookiesInfo = CookiesInfo())
@Serializable data class AdminResult(val message: String? = null, val ok: Boolean? = null)

fun SonaApi.publicPageUrl(token: String) = "${Prefs.baseUrl}/p/$token"

suspend fun SonaApi.createShare(kind: String, source: String, id: String, expiresInHours: Int?): SonaShare =
    Api.post("/me/shares", Api.json.encodeToString(buildJsonObject {
        put("kind", kind); put("source", source); put("id", id)
        expiresInHours?.let { put("expires_in_hours", it) }
    }))
suspend fun SonaApi.shares(): List<SonaShare> = Api.get("/me/shares")
suspend fun SonaApi.revokeShare(token: String) { Api.send("/me/shares/$token", "DELETE") }

suspend fun SonaApi.publicLink(): PublicLink = Api.get("/me/public-link")
suspend fun SonaApi.createPublicLink(): PublicLink = Api.post("/me/public-link")
suspend fun SonaApi.deletePublicLink() { Api.send("/me/public-link", "DELETE") }

suspend fun SonaApi.exclusives(): List<Track> = Api.get<ExclusiveList>("/exclusives").tracks

suspend fun SonaApi.importPlaylist(url: String): UserPlaylist =
    Api.post("/me/playlists/import", Api.json.encodeToString(mapOf("url" to url)))
suspend fun SonaApi.reimportPlaylist(id: Int): UserPlaylist = Api.post("/me/playlists/$id/sync")

suspend fun SonaApi.adminAccounts(): List<AppAccount> = Api.get("/admin/accounts")
suspend fun SonaApi.adminDecide(id: Int, action: String): AppAccount = Api.post("/admin/accounts/$id/$action")
suspend fun SonaApi.streamingStatus(): StreamingStatus = Api.get("/admin/streaming")
suspend fun SonaApi.streamingSelftest(): AdminResult = Api.post("/admin/streaming/selftest")

/** WAV mono 16 kHz de 8 s enregistré par le micro (comme l'écran « Reconnaître un titre » d'iOS). */
suspend fun SonaApi.recognize(wav: ByteArray): RecognizeResult = withContext(Dispatchers.IO) {
    val req = Request.Builder().url(Api.url("/recognize"))
        .header("Authorization", "Bearer " + (fr.trysona.sona.auth.SupabaseAuth.freshAccessToken() ?: Prefs.bearer))
        .post(wav.toRequestBody("audio/wav".toMediaType())).build()
    val client = Api.http.newBuilder().readTimeout(60, java.util.concurrent.TimeUnit.SECONDS).build()
    client.newCall(req).execute().use { r ->
        val t = r.body.string()
        if (!r.isSuccessful) throw Api.failure(r.code, t)
        Api.json.decodeFromString<RecognizeResult>(t)
    }
}
