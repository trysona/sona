package fr.trysona.sona.auth

import android.content.Context
import android.net.Uri
import android.util.Base64
import androidx.browser.customtabs.CustomTabsIntent
import fr.trysona.sona.net.Api
import fr.trysona.sona.net.Prefs
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonArray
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

class AuthFailure(message: String?, val cancelled: Boolean = false, val network: Boolean = false) : Exception(message)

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
    private var googleClient: String? = null
    private var session: Session? = null
    private val refreshLock = Mutex()
    private var pendingCallback: CompletableDeferred<Uri>? = null

    val providers = listOf("google" to "Google", "discord" to "Discord", "github" to "GitHub")
    val hasSession get() = session != null
    val configured get() = url != null && anonKey != null

    fun restore() {
        session = Prefs.supabaseSession?.let { runCatching { Api.json.decodeFromString<Session>(it) }.getOrNull() }
        // Réglages du dernier lancement : la session se renouvelle même si le serveur tarde à les redonner.
        url = Prefs.supabaseUrl; anonKey = Prefs.supabaseKey; googleClient = Prefs.googleClient
    }

    fun configure(url: String?, anonKey: String?, googleClient: String?) {
        val ok = !url.isNullOrBlank() && !anonKey.isNullOrBlank()
        this.url = if (ok) url!!.trimEnd('/') else null
        this.anonKey = if (ok) anonKey else null
        this.googleClient = googleClient?.takeIf { ok && it.isNotBlank() }
        Prefs.supabaseUrl = this.url; Prefs.supabaseKey = this.anonKey; Prefs.googleClient = this.googleClient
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
        if (alreadyExists(o)) throw AuthFailure("Cette adresse a déjà un compte Sona. Touche « Recevoir un code » pour y entrer, ou continue avec Google, Discord ou GitHub.")
        if (o["access_token"] == null) return false
        apply(session(o)); return true
    }

    /** Adresse déjà inscrite : Supabase fait semblant de réussir, sans envoyer de code ; seul indice, aucune identité dans la réponse. */
    internal fun alreadyExists(o: JsonObject) = o["access_token"] == null && (o["identities"] as? JsonArray)?.isEmpty() == true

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
            val (code, text) = try { Api.quick.newCall(req.build()).execute().use { it.code to it.body.string() } }
            catch (e: IOException) { throw offline() }
            if (code !in 200..299) throw AuthFailure(message(text, code))
            runCatching { Api.json.parseToJsonElement(text).jsonObject }.getOrDefault(JsonObject(emptyMap()))
        }
    }

    private fun session(o: JsonObject): Session {
        fun str(k: String) = (o[k] as? JsonPrimitive)?.contentOrNull
        fun num(k: String) = str(k)?.toDoubleOrNull()?.toLong()
        val access = str("access_token") ?: throw AuthFailure("La connexion n'a pas abouti. Réessaie.")
        // La durée d'abord : elle reste juste même si l'horloge du téléphone ne l'est pas.
        return Session(access, str("refresh_token") ?: "", num("expires_in")?.let { nowSeconds() + it } ?: num("expires_at") ?: (nowSeconds() + 3600))
    }


    /** Appelé par l'activité quand `sona://auth/callback` s'ouvre. Faux si personne n'attendait ce retour. */
    fun onCallback(uri: Uri): Boolean = pendingCallback?.complete(uri) == true

    /** Si l'utilisateur revient sans avoir terminé, on débloque l'attente (le retour du fournisseur a un instant pour arriver). */
    suspend fun cancelIfAbandoned() {
        val waiting = pendingCallback ?: return
        delay(1500)
        waiting.completeExceptionally(AuthFailure(null, cancelled = true)) // sans effet si le retour est arrivé
    }

    suspend fun signIn(provider: String, context: Context) {
        val base = url ?: throw AuthFailure("La connexion par compte Sona n'est pas configurée sur ce serveur.")
        val verifier = randomVerifier()
        val google = googleClient
        // Google sans passer par l'adresse Supabase (que Google afficherait) : jeton d'identité lié au même secret, retour par le site.
        val authorize = if (provider == "google" && google != null) Uri.parse("https://accounts.google.com/o/oauth2/v2/auth").buildUpon()
            .appendQueryParameter("client_id", google)
            .appendQueryParameter("redirect_uri", GOOGLE_RETURN)
            .appendQueryParameter("response_type", "id_token")
            .appendQueryParameter("scope", "openid email profile")
            .appendQueryParameter("nonce", googleNonce(verifier))
            .appendQueryParameter("prompt", "select_account").build()
        else Uri.parse("$base/auth/v1/authorize").buildUpon()
            .appendQueryParameter("provider", provider)
            .appendQueryParameter("redirect_to", "sona://auth/callback")
            .appendQueryParameter("code_challenge", challenge(verifier))
            .appendQueryParameter("code_challenge_method", "s256").build()
        Prefs.oauthVerifier = verifier
        val wait = CompletableDeferred<Uri>().also { pendingCallback = it }
        CustomTabsIntent.Builder().build().launchUrl(context, authorize)
        finishOAuth(try { wait.await() } finally { if (pendingCallback === wait) pendingCallback = null })
    }

    /** Échange le retour du fournisseur contre une session ; le secret ne sert qu'une fois. */
    suspend fun finishOAuth(callback: Uri) {
        callback.getQueryParameter("error_description")?.let { throw AuthFailure(it) }
        if (callback.getQueryParameter("error") == "access_denied") throw AuthFailure(null, cancelled = true)
        val idToken = callback.getQueryParameter("id_token")
        val code = callback.getQueryParameter("code")
        if (idToken == null && code == null) throw AuthFailure("La connexion n'a pas abouti. Réessaie.")
        val verifier = Prefs.oauthVerifier ?: throw AuthFailure("La connexion a expiré. Réessaie.")
        apply(
            if (idToken != null) token("id_token", buildJsonObject { put("provider", "google"); put("id_token", idToken); put("nonce", verifier) })
            else token("pkce", buildJsonObject { put("auth_code", code); put("code_verifier", verifier) })
        )
        Prefs.oauthVerifier = null
    }

    suspend fun signOut() {
        val u = url; val k = anonKey; val s = session
        apply(null) // tout de suite sur l'appareil : le réseau peut manquer
        if (u != null && k != null && s != null) withContext(Dispatchers.IO) {
            runCatching {
                Api.quick.newCall(
                    Request.Builder().url("$u/auth/v1/logout").post(ByteArray(0).toRequestBody())
                        .header("apikey", k).header("Authorization", "Bearer ${s.accessToken}").build()
                ).execute().close()
            }
        }
    }

    /** Le serveur refuse un jeton qu'on croyait bon : le prochain appel le renouvelle. */
    fun expire() { session = session?.copy(expiresAt = 0) }

    /**
     * Jeton d'accès valable, renouvelé s'il expire dans moins d'une minute (un seul renouvellement à la fois).
     * Sans réseau et jeton expiré : [IOException], surtout pas l'ancien jeton (le serveur le refuserait et on perdrait la session).
     */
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
                if (e.message?.contains("refresh token", ignoreCase = true) == true) { apply(null); null }
                else if (now.expiresAt > nowSeconds()) now.accessToken
                else throw IOException(e.message ?: "Réseau indisponible.")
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
                Api.quick.newCall(req).execute().use { it.code to it.body.string() }
            } catch (e: IOException) { throw offline() }
            if (code !in 200..299) throw AuthFailure(message(text, code))
            // Un Wi-Fi public peut répondre sa propre page à la place du service.
            session(runCatching { Api.json.parseToJsonElement(text).jsonObject }.getOrNull() ?: throw offline())
        }
    }

    private fun offline() = AuthFailure("Pas de réponse : vérifie ta connexion internet, puis réessaie.", network = true)

    internal fun message(text: String, status: Int): String {
        val o = runCatching { Api.json.parseToJsonElement(text).jsonObject }.getOrNull()
        val raw = listOf("error_description", "msg", "message").firstNotNullOfOrNull { (o?.get(it) as? JsonPrimitive)?.contentOrNull } ?: ""
        val m = raw.lowercase()
        return when {
            "invalid login credentials" in m -> "E-mail ou mot de passe incorrect."
            "email not confirmed" in m -> "Confirme d'abord ton adresse e-mail (lien reçu par courriel)."
            WAIT.containsMatchIn(m) -> "Un code vient déjà de partir : attends ${WAIT.find(m)!!.groupValues[1]} s avant d'en redemander un."
            "email rate limit" in m -> "Trop d'e-mails envoyés en ce moment. Réessaie plus tard, ou continue avec Google, Discord ou GitHub."
            "rate limit" in m || status == 429 -> "Trop de tentatives. Réessaie dans quelques minutes."
            "captcha" in m -> "La vérification anti-robot a échoué : réessaie."
            "already registered" in m -> "Un compte existe déjà avec cette adresse. Connecte-toi."
            "expired or is invalid" in m -> "Code incorrect ou expiré. Si tu en as demandé plusieurs, seul le dernier marche."
            else -> raw.ifEmpty { "Connexion refusée ($status)." }
        }
    }

    private val WAIT = Regex("after (\\d+) second")

    private fun randomVerifier(): String = b64(ByteArray(32).also { SecureRandom().nextBytes(it) })
    private fun challenge(v: String) = b64(MessageDigest.getInstance("SHA-256").digest(v.toByteArray()))
    /** Ce que Supabase compare au jeton de Google : l'empreinte du secret, en hexadécimal. */
    internal fun googleNonce(secret: String) = MessageDigest.getInstance("SHA-256").digest(secret.toByteArray()).joinToString("") { "%02x".format(it) }
    /** Page du site qui rend la main à l'appli après Google : son domaine est celui que Google affiche. */
    private const val GOOGLE_RETURN = "https://www.trysona.fr/retour-google"
    private fun b64(b: ByteArray) = Base64.encodeToString(b, Base64.URL_SAFE or Base64.NO_PADDING or Base64.NO_WRAP)
}
