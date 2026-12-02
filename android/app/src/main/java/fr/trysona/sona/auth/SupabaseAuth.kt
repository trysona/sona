package fr.trysona.sona.auth

import android.content.Context
import android.net.Uri
import android.util.Base64
import androidx.browser.customtabs.CustomTabsIntent
import fr.trysona.sona.net.Api
import fr.trysona.sona.net.Prefs
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import java.io.IOException
import java.security.MessageDigest
import java.security.SecureRandom

class AuthFailure(message: String?, val cancelled: Boolean = false) : Exception(message)

/**
 * Connexion à un compte Sona (Supabase Auth) sans bibliothèque tierce, comme `SupabaseAuth.swift` :
 * e-mail + mot de passe, ou Google / Discord / GitHub avec PKCE dans un onglet Chrome
 * (retour sur `sona://auth/callback`). Aucune clé secrète ici : l'adresse du projet et la clé
 * publique viennent de `GET /auth/config`.
 */
object SupabaseAuth {
    @Serializable
    data class Session(val accessToken: String, val refreshToken: String, val expiresAt: Long)

    private var url: String? = null
    private var anonKey: String? = null
    private var session: Session? = null
    private val refreshLock = Mutex()
    private var pendingCallback: CompletableDeferred<Uri>? = null

    val providers = listOf("google" to "Google", "discord" to "Discord", "github" to "GitHub")
    val hasSession get() = session != null
    val configured get() = url != null && anonKey != null

    fun restore() {
        session = Prefs.supabaseSession?.let { runCatching { Api.json.decodeFromString<Session>(it) }.getOrNull() }
    }

    fun configure(url: String?, anonKey: String?) {
        if (url.isNullOrBlank() || anonKey.isNullOrBlank()) { this.url = null; this.anonKey = null; return }
        this.url = url.trimEnd('/'); this.anonKey = anonKey
    }

    private fun apply(s: Session?) {
        session = s
        Prefs.supabaseSession = s?.let { Api.json.encodeToString(Session.serializer(), it) }
        Prefs.sessionToken = s?.accessToken ?: ""
    }

    suspend fun signIn(email: String, password: String) {
        apply(token("password", buildJsonObject { put("email", email.trim()); put("password", password) }))
    }

    /** Appelé par l'activité quand `sona://auth/callback` s'ouvre. */
    fun onCallback(uri: Uri) { pendingCallback?.complete(uri) }

    /** Si l'utilisateur revient sans avoir terminé, on débloque l'attente. */
    fun cancelPending() { pendingCallback?.completeExceptionally(AuthFailure(null, cancelled = true)); pendingCallback = null }

    suspend fun signIn(provider: String, context: Context) {
        val base = url ?: throw AuthFailure("La connexion par compte Sona n'est pas configurée sur ce serveur.")
        val verifier = randomVerifier()
        val authorize = Uri.parse("$base/auth/v1/authorize").buildUpon()
            .appendQueryParameter("provider", provider)
            .appendQueryParameter("redirect_to", "sona://auth/callback")
            .appendQueryParameter("code_challenge", challenge(verifier))
            .appendQueryParameter("code_challenge_method", "s256").build()
        val wait = CompletableDeferred<Uri>().also { pendingCallback = it }
        CustomTabsIntent.Builder().build().launchUrl(context, authorize)
        val callback = try { wait.await() } finally { pendingCallback = null }
        callback.getQueryParameter("error_description")?.let { throw AuthFailure(it) }
        val code = callback.getQueryParameter("code") ?: throw AuthFailure("La connexion n'a pas abouti. Réessaie.")
        apply(token("pkce", buildJsonObject { put("auth_code", code); put("code_verifier", verifier) }))
    }

    suspend fun signOut() {
        val u = url; val k = anonKey; val s = session
        if (u != null && k != null && s != null) withContext(Dispatchers.IO) {
            runCatching {
                Api.http.newCall(
                    Request.Builder().url("$u/auth/v1/logout").post(ByteArray(0).toRequestBody())
                        .header("apikey", k).header("Authorization", "Bearer ${s.accessToken}").build()
                ).execute().close()
            }
        }
        apply(null)
    }

    /** Jeton d'accès valable, renouvelé s'il expire dans moins d'une minute (un seul renouvellement à la fois). */
    suspend fun freshAccessToken(): String? {
        val current = session ?: return null
        if (current.expiresAt - nowSeconds() > 60) return current.accessToken
        return refreshLock.withLock {
            val now = session ?: return null
            if (now.expiresAt - nowSeconds() > 60) return now.accessToken
            try {
                val renewed = token("refresh_token", buildJsonObject { put("refresh_token", now.refreshToken) })
                apply(renewed); renewed.accessToken
            } catch (e: AuthFailure) {
                // Jeton de renouvellement refusé (session révoquée) : retour à la connexion.
                if (e.message?.contains("refresh token", ignoreCase = true) == true) { apply(null); null } else now.accessToken
            }
        }
    }

    private fun nowSeconds() = System.currentTimeMillis() / 1000

    private suspend fun token(grant: String, body: JsonObject): Session {
        val base = url; val key = anonKey
        if (base == null || key == null) throw AuthFailure("La connexion par compte Sona n'est pas configurée sur ce serveur.")
        return withContext(Dispatchers.IO) {
            val req = Request.Builder().url("$base/auth/v1/token?grant_type=$grant")
                .header("apikey", key)
                .post(body.toString().toRequestBody("application/json".toMediaType())).build()
            val (code, text) = try {
                Api.http.newCall(req).execute().use { it.code to it.body.string() }
            } catch (e: IOException) { throw AuthFailure("Réseau indisponible.") }
            if (code !in 200..299) throw AuthFailure(message(text, code))
            val o = Api.json.parseToJsonElement(text).jsonObject
            fun num(k: String) = (o[k] as? JsonPrimitive)?.contentOrNull?.toDoubleOrNull()?.toLong()
            Session(
                o["access_token"]!!.jsonPrimitive.content, o["refresh_token"]!!.jsonPrimitive.content,
                num("expires_at") ?: (nowSeconds() + (num("expires_in") ?: 3600)),
            )
        }
    }

    private fun message(text: String, status: Int): String {
        val o = runCatching { Api.json.parseToJsonElement(text).jsonObject }.getOrNull()
        val raw = listOf("error_description", "msg", "message").firstNotNullOfOrNull { (o?.get(it) as? JsonPrimitive)?.contentOrNull } ?: ""
        val m = raw.lowercase()
        return when {
            "invalid login credentials" in m -> "E-mail ou mot de passe incorrect."
            "email not confirmed" in m -> "Confirme d'abord ton adresse e-mail (lien reçu par courriel)."
            "rate limit" in m || status == 429 -> "Trop de tentatives. Réessaie dans quelques minutes."
            else -> raw.ifEmpty { "Connexion refusée ($status)." }
        }
    }

    private fun randomVerifier(): String = b64(ByteArray(32).also { SecureRandom().nextBytes(it) })
    private fun challenge(v: String) = b64(MessageDigest.getInstance("SHA-256").digest(v.toByteArray()))
    private fun b64(b: ByteArray) = Base64.encodeToString(b, Base64.URL_SAFE or Base64.NO_PADDING or Base64.NO_WRAP)
}
