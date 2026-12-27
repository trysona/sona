package fr.sona.tv

import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.serialization.encodeToString
import okhttp3.Call
import okhttp3.Callback
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import java.io.IOException
import java.util.concurrent.TimeUnit
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException

class ApiError(val code: Int, message: String) : IOException(message)

/** Client de l'API Sona. Toutes les routes sont des suspend : annulables (long polling). */
class Api(private val settings: Settings) {
    private val client = OkHttpClient.Builder()
        .connectTimeout(15, TimeUnit.SECONDS)
        .readTimeout(60, TimeUnit.SECONDS)
        // Connexion morte (veille de la box, Wi-Fi perdu) : repérée en 20 s, pas au bout de la minute d'attente.
        .pingInterval(20, TimeUnit.SECONDS)
        .build()

    /** Sona Connect : le serveur répond en 25 s au plus ; au-delà, la requête est perdue et repart. */
    private val live = client.newBuilder().callTimeout(40, TimeUnit.SECONDS).build()

    private fun request(path: String, query: Map<String, String> = emptyMap()): Request.Builder {
        val url = (settings.server + path).toHttpUrl().newBuilder().apply {
            query.forEach { (k, v) -> addQueryParameter(k, v) }
        }.build()
        return Request.Builder().url(url).apply {
            val token = settings.token
            if (token.isNotBlank()) header("Authorization", "Bearer $token")
        }
    }

    private suspend fun call(request: Request, client: OkHttpClient = this.client): String = suspendCancellableCoroutine { cont ->
        val call: Call = client.newCall(request)
        cont.invokeOnCancellation { call.cancel() }
        call.enqueue(object : Callback {
            override fun onFailure(call: Call, e: IOException) {
                if (cont.isActive) cont.resumeWithException(e)
            }

            override fun onResponse(call: Call, response: Response) {
                response.use {
                    val body = it.body?.string().orEmpty()
                    if (!cont.isActive) return
                    if (it.isSuccessful) cont.resume(body)
                    else cont.resumeWithException(ApiError(it.code, errorText(it.code, body)))
                }
            }
        })
    }

    private fun errorText(code: Int, body: String): String {
        // Compte banni ou suspendu : pas de « detail » dans ce refus, seulement `error: sanctioned`.
        if (code == 403 && body.contains("\"sanctioned\"")) return "Ton compte est suspendu ou banni."
        // « detail » est une phrase, ou (erreur de validation 422) une liste d'objets avec « msg ».
        val detail = Regex("\"detail\"\\s*:\\s*\"([^\"]*)\"").find(body)?.groupValues?.get(1)
            ?: Regex("\"msg\"\\s*:\\s*\"([^\"]*)\"").find(body)?.groupValues?.get(1)
        return if (detail != null) "$detail ($code)" else "Erreur $code"
    }

    private inline fun <reified T> body(value: T) =
        SonaJson.encodeToString(value).toRequestBody("application/json".toMediaType())

    // ── Connexion par QR code ────────────────────────────────────────────────

    suspend fun deviceStart(name: String): DeviceStartOut = SonaJson.decodeFromString(
        call(request("/auth/device/start").post(body(DeviceStartIn(name))).build()),
    )

    suspend fun devicePoll(deviceCode: String): PollOut = SonaJson.decodeFromString(
        call(request("/auth/device/poll").post(body(DevicePollIn(deviceCode))).build()),
    )

    // ── Catalogue ────────────────────────────────────────────────────────────

    suspend fun search(q: String): List<Track> = SonaJson.decodeFromString<SearchResponse>(
        call(request("/search", mapOf("q" to q, "limit" to "30")).build()),
    ).tracks

    suspend fun lyrics(track: Track): LyricsOut {
        val query = buildMap {
            put("title", track.title)
            put("artist", track.artist)
            track.album?.let { put("album", it) }
            track.durationSeconds?.let { put("duration", it.toString()) }
        }
        return SonaJson.decodeFromString(call(request("/lyrics", query).build()))
    }

    private suspend inline fun <reified T> get(path: String, query: Map<String, String> = emptyMap()): T =
        SonaJson.decodeFromString(call(request(path, query).build()))

    /** Artistes et invités d'un titre (les résultats de recherche ne donnent que l'artiste principal). */
    suspend fun credits(track: Track): TrackCredits =
        get("/tracks/${track.source}/${track.sourceId}/credits", mapOf("details" to "false"))

    suspend fun searchArtists(q: String): List<Artist> = get("/search/artists", mapOf("q" to q, "limit" to "12"))
    suspend fun searchAlbums(q: String): List<Album> = get("/search/albums", mapOf("q" to q, "limit" to "12"))

    // ── Accueil et bibliothèque ──────────────────────────────────────────────

    suspend fun mixes(): List<Mix> = get("/home/mixes")
    suspend fun history(limit: Int = 20): HistoryResponse = get("/history", mapOf("limit" to limit.toString()))
    suspend fun library(kind: String, limit: Int = 200): LibraryResponse =
        get("/library/$kind", mapOf("limit" to limit.toString()))
    suspend fun playlists(): List<Playlist> = get("/me/playlists")
    suspend fun playlist(id: Int): PlaylistDetail = get("/me/playlists/$id")
    suspend fun album(source: String, id: String): Album = get("/albums/$source/$id")
    suspend fun artist(source: String, id: String): Artist = get("/artists/$source/$id")
    suspend fun artistTopTracks(source: String, id: String): List<Track> = get("/artists/$source/$id/top-tracks")
    suspend fun artistAlbums(source: String, id: String): Discography = get("/artists/$source/$id/albums")
    suspend fun related(source: String, id: String): List<Artist> = get("/artists/$source/$id/related")

    suspend fun libraryAdd(kind: String, source: String, id: String) {
        call(request("/library/$kind").post(body(LibraryAddIn(source, id))).build())
    }

    suspend fun libraryRemove(kind: String, source: String, id: String) {
        val url = "${settings.server}/library/$kind".toHttpUrl().newBuilder().addPathSegment(source).addPathSegment(id).build()
        call(request("/library/$kind").url(url).delete().build())
    }

    suspend fun radios(): List<RadioGroup> = get("/browse/radios")
    suspend fun radioTracks(id: String): List<Track> = get("/radios/$id/tracks")

    // ── Exclus, clips, playlists ─────────────────────────────────────────────

    suspend fun exclusives(): List<Track> = get<ExclusiveList>("/exclusives").tracks
    suspend fun personas(source: String, id: String): List<String> = get<PersonaList>("/artists/$source/$id/personas").personas
    suspend fun archive(source: String, id: String): Archive = get("/artists/$source/$id/discography")

    /** `mix` : on va le regarder, le serveur prépare le son de Sona calé sur le clip. */
    suspend fun clip(t: Track, mix: Boolean = false): ClipInfo =
        get("/tracks/${t.source}/${t.sourceId}/clip", if (mix) mapOf("mix" to "1") else emptyMap())

    suspend fun addToPlaylist(id: Int, tracks: List<Track>) {
        call(request("/me/playlists/$id/tracks").post(body(AddTracksIn(tracks))).build())
    }

    suspend fun createPlaylist(name: String, tracks: List<Track>) {
        call(request("/me/playlists").post(body(NewPlaylistIn(name, tracks))).build())
    }

    /** « Ces titres vont sans doute être lancés » : le serveur cherche leur adresse d'avance, sans rien télécharger. */
    suspend fun ahead(tracks: List<Track>) {
        call(request("/stream/ahead").post(body(AheadIn(tracks.map { AheadTrack(it.source, it.sourceId) }))).build())
    }

    // ── Sona Connect ─────────────────────────────────────────────────────────

    suspend fun sync(input: SyncIn): SyncOut = SonaJson.decodeFromString(
        call(request("/connect/sync").post(body(input)).build(), live),
    )

    suspend fun command(input: CommandIn) {
        call(request("/connect/command").post(body(input)).build())
    }
}
