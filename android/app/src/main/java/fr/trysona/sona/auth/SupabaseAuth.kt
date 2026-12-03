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
import kotlinx.serialization.json.JsonObjectBuilder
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

    // `captcha` : jeton anti-robot Turnstile, à usage unique, exigé par le projet pour les connexions par e-mail.
    private fun JsonObjectBuilder.captcha(token: String) = put("gotrue_meta_security", buildJsonObject { put("captcha_token", token) })

    suspend fun signIn(email: String, password: String, captcha: String) {
        apply(token("password", buildJsonObject { put("email", email.trim()); put("password", password); captcha(captcha) }))
    }

    /** Inscription. Renvoie faux si le projet demande d'abord de confirmer l'adresse (un code a été envoyé). */
    suspend fun signUp(email: String, password: String, captcha: String): Boolean {
        val o = post("signup", buildJsonObject { put("email", email.trim()); put("password", password); captcha(captcha) })
        if (o["access_token"] == null) return false
        apply(session(o)); return true
    }

    /** Code par e-mail : il connecte le compte, ou le crée s'il n'existe pas. */
    suspend fun sendCode(email: String, captcha: String) { post("otp", buildJsonObject { put("email", email.trim()); put("create_user", true); captcha(captcha) }) }

    /** Mot de passe oublié : même réponse que l'adresse existe ou non. */
    suspend fun recover(email: String, captcha: String) { post("recover", buildJsonObject { put("email", email.trim()); captcha(captcha) }) }

    /** [type] : « email » (code de connexion), « signup » (confirmation) ou « recovery ». La session n'est pas encore appliquée. */
    suspend fun verify(type: String, email: String, code: String): Session =
        session(post("verify", buildJsonObject { put("type", type); put("email", email.trim()); put("token", code.filterNot { it.isWhitespace() }) }))

    fun adopt(s: Session) = apply(s)

    /** Enregistre le nouveau mot de passe avec la session de récupération, puis connecte. */
    suspend fun updatePassword(s: Session, password: String) {
        post("user", buildJsonObject { put("password", password) }, method = "PUT", bearer = s.accessToken)
        apply(s)
    }

    private suspend fun post(path: String, body: JsonObject, method: String = "POST", bearer: String? = null): JsonObject {
        val base = url; val key = anonKey
        if (base == null || key == null) throw AuthFailure("La connexion par compte Sona n'est pas configurée sur ce serveur.")
        return withContext(Dispatchers.IO) {
            val req = Request.Builder().url("$base/auth/v1/$path").header("apikey", key)
                .method(method, body.toString().toRequestBody("application/json".toMediaType()))
            if (bearer != null) req.header("Authorization", "Bearer $bearer")
            val (code, text) = try { Api.http.newCall(req.build()).execute().use { it.code to it.body.string() } }
            catch (e: IOException) { throw AuthFailure("Réseau indisponible.") }
            if (code !in 200..299) throw AuthFailure(message(text, code))
            runCatching { Api.json.parseToJsonElement(text).jsonObject }.getOrDefault(JsonObject(emptyMap()))
        }
    }

    private fun session(o: JsonObject): Session {
        fun str(k: String) = (o[k] as? JsonPrimitive)?.contentOrNull
        fun num(k: String) = str(k)?.toDoubleOrNull()?.toLong()
        val access = str("access_token") ?: throw AuthFailure("La connexion n'a pas abouti. Réessaie.")
        return Session(access, str("refresh_token") ?: "", num("expires_at") ?: (nowSeconds() + (num("expires_in") ?: 3600)))
    }


    /** Appelé par l'activité quand `sona://auth/callback` s'ouvre. Faux si personne n'attendait ce retour. */
    fun onCallback(uri: Uri): Boolean = pendingCallback?.complete(uri) == true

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
        Prefs.oauthVerifier = verifier
        val wait = CompletableDeferred<Uri>().also { pendingCallback = it }
        CustomTabsIntent.Builder().build().launchUrl(context, authorize)
        finishOAuth(try { wait.await() } finally { pendingCallback = null })
    }

    /** Échange le retour du fournisseur contre une session ; le secret ne sert qu'une fois. */
    suspend fun finishOAuth(callback: Uri) {
        callback.getQueryParameter("error_description")?.let { throw AuthFailure(it) }
        val code = callback.getQueryParameter("code") ?: throw AuthFailure("La connexion n'a pas abouti. Réessaie.")
        val verifier = Prefs.oauthVerifier ?: throw AuthFailure("La connexion a expiré. Réessaie.")
        apply(token("pkce", buildJsonObject { put("auth_code", code); put("code_verifier", verifier) }))
        Prefs.oauthVerifier = null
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
            session(Api.json.parseToJsonElement(text).jsonObject)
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
            "captcha" in m -> "La vérification anti-robot a échoué : réessaie."
            "already registered" in m -> "Un compte existe déjà avec cette adresse. Connecte-toi."
            "expired or is invalid" in m -> "Code incorrect ou expiré."
            else -> raw.ifEmpty { "Connexion refusée ($status)." }
        }
    }

    private fun randomVerifier(): String = b64(ByteArray(32).also { SecureRandom().nextBytes(it) })
    private fun challenge(v: String) = b64(MessageDigest.getInstance("SHA-256").digest(v.toByteArray()))
    private fun b64(b: ByteArray) = Base64.encodeToString(b, Base64.URL_SAFE or Base64.NO_PADDING or Base64.NO_WRAP)
}
