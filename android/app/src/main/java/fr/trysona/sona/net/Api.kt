package fr.trysona.sona.net

import fr.trysona.sona.auth.SupabaseAuth
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonObject
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import java.io.IOException
import java.util.concurrent.TimeUnit

sealed class ApiError(message: String) : Exception(message) {
    class Server(val status: Int, message: String) : ApiError(message)

    /** Compte banni ou suspendu (403 `{"error": "sanctioned"}`). */
    class Sanctioned(val status: String, val reason: String?, val until: String?) :
        ApiError(if (status == "suspended") "Ton compte est suspendu." else "Ton compte a été banni.")

    class Unreachable(message: String) : ApiError(message)
    class NotConfigured : ApiError("Renseigne l'adresse du serveur.")
}

/** Client de l'API Sona : mêmes routes et mêmes en-têtes que l'appli iOS (`APIClient.swift`). */
object Api {
    val json = Json { ignoreUnknownKeys = true; explicitNulls = false; coerceInputValues = true; encodeDefaults = true }
    val http: OkHttpClient = OkHttpClient.Builder()
        .connectTimeout(15, TimeUnit.SECONDS).readTimeout(60, TimeUnit.SECONDS).build()
    /** Connexion et compte : une réponse en 15 s au plus, sinon on le dit au lieu de tourner dans le vide. */
    val quick: OkHttpClient = http.newBuilder().callTimeout(15, TimeUnit.SECONDS).build()
    private val JSON_TYPE = "application/json".toMediaType()

    fun url(path: String, query: Map<String, String?> = emptyMap()): HttpUrl =
        (Prefs.baseUrl + path).toHttpUrl().newBuilder().apply {
            query.forEach { (k, v) -> if (v != null) addQueryParameter(k, v) }
        }.build()

    suspend fun send(
        path: String, method: String = "GET", query: Map<String, String?> = emptyMap(),
        body: String? = null, authenticated: Boolean = true, client: OkHttpClient = http,
    ): String = withContext(Dispatchers.IO) {
        val url = try { url(path, query) } catch (e: IllegalArgumentException) { throw ApiError.NotConfigured() }
        if (authenticated && !Prefs.hasCredentials) throw ApiError.NotConfigured()
        val requestBody = when {
            body != null -> body.toRequestBody(JSON_TYPE)
            method == "GET" -> null
            else -> ByteArray(0).toRequestBody()
        }
        val req = Request.Builder().url(url).method(method, requestBody)
        try {
            if (authenticated) {
                // Compte Sona : le jeton d'accès Supabase est court, on le renouvelle avant l'envoi.
                req.header("Authorization", "Bearer " + (SupabaseAuth.freshAccessToken() ?: Prefs.bearer))
            }
            client.newCall(req.build()).execute().use { r ->
                val t = r.body.string()
                if (!r.isSuccessful) throw failure(r.code, t)
                t
            }
        } catch (e: IOException) {
            throw ApiError.Unreachable(if (e is java.io.InterruptedIOException) "Le serveur met trop de temps à répondre." else e.message ?: "Réseau indisponible.")
        }
    }

    suspend inline fun <reified T> get(path: String, query: Map<String, String?> = emptyMap(), authenticated: Boolean = true, client: OkHttpClient = http): T =
        json.decodeFromString(send(path, "GET", query, null, authenticated, client))

    suspend inline fun <reified T> post(path: String, body: String? = null, query: Map<String, String?> = emptyMap()): T =
        json.decodeFromString(send(path, "POST", query, body))

    fun failure(status: Int, text: String): ApiError {
        val obj = runCatching { json.parseToJsonElement(text).jsonObject }.getOrNull()
        if (status == 403 && obj.str("error") == "sanctioned") {
            return ApiError.Sanctioned(obj.str("status") ?: "banned", obj.str("reason"), obj.str("until"))
        }
        return ApiError.Server(status, serverMessage(obj, text, status))
    }

    private fun JsonObject?.str(key: String): String? = (this?.get(key) as? JsonPrimitive)?.contentOrNull

    private fun serverMessage(obj: JsonObject?, text: String, status: Int): String {
        obj.str("detail")?.let { return it }
        return when {
            status in setOf(502, 503, 504) && (text.isBlank() || text.startsWith("<")) ->
                "Le serveur ne répond pas pour l'instant (il redémarre peut-être). Réessaie dans un moment."
            status == 401 -> "Session expirée : reconnecte-toi."
            status == 403 -> "Accès refusé."
            text.isBlank() || text.startsWith("<") -> "Erreur $status du serveur."
            else -> text.trim()
        }
    }
}
