package fr.trysona.sona.net

import android.content.Context
import android.content.SharedPreferences
import fr.trysona.sona.BuildConfig

/** Réglages et jetons, dans le stockage privé de l'appli (inaccessible aux autres applis). */
object Prefs {
    private lateinit var sp: SharedPreferences
    fun init(context: Context) { sp = context.getSharedPreferences("sona", Context.MODE_PRIVATE) }

    var baseUrl: String
        get() = sp.getString("baseUrl", null)?.takeIf { it.isNotBlank() } ?: BuildConfig.API_URL
        set(v) {
            val next = v.trim().trimEnd('/')
            // Un autre serveur a ses propres comptes : on oublie les réglages de connexion du précédent.
            if (next != baseUrl) { supabaseUrl = null; supabaseKey = null; googleClient = null }
            sp.edit().putString("baseUrl", next).apply()
        }

    /** Adresse et clé PUBLIQUE du projet de comptes, gardées pour démarrer même si le serveur tarde. */
    var supabaseUrl: String?
        get() = sp.getString("supabaseUrl", null)
        set(v) = sp.edit().putString("supabaseUrl", v).apply()
    var supabaseKey: String?
        get() = sp.getString("supabaseKey", null)
        set(v) = sp.edit().putString("supabaseKey", v).apply()
    var googleClient: String?
        get() = sp.getString("googleClient", null)
        set(v) = sp.edit().putString("googleClient", v).apply()

    /** Code envoyé par e-mail : l'étape survit à la fermeture de l'appli (on va lire ses mails). */
    fun rememberCode(kind: String, email: String) =
        sp.edit().putString("codeKind", kind).putString("codeEmail", email).putLong("codeSentAt", System.currentTimeMillis()).apply()
    fun forgetCode() = sp.edit().remove("codeKind").remove("codeEmail").remove("codeSentAt").apply()
    /** (« email », « signup » ou « recovery », adresse) si le code peut encore servir. */
    val pendingCode: Pair<String, String>?
        get() {
            val kind = sp.getString("codeKind", null) ?: return null
            val email = sp.getString("codeEmail", null) ?: return null
            return if (codeStillValid(sp.getLong("codeSentAt", 0), System.currentTimeMillis())) kind to email else null
        }

    /** Ancien jeton unique du serveur (administrateur). */
    var token: String
        get() = sp.getString("token", "") ?: ""
        set(v) = sp.edit().putString("token", v.trim()).apply()

    /** Jeton d'accès Supabase courant, envoyé au serveur musique. */
    var sessionToken: String
        get() = sp.getString("sessionToken", "") ?: ""
        set(v) = sp.edit().putString("sessionToken", v).apply()

    var oauthVerifier: String?
        get() = sp.getString("oauthVerifier", null)
        set(v) = sp.edit().putString("oauthVerifier", v).apply()

    var supabaseSession: String?
        get() = sp.getString("supabaseSession", null)
        set(v) = sp.edit().putString("supabaseSession", v).apply()

    var cachedAccount: String?
        get() = sp.getString("account", null)
        set(v) = sp.edit().putString("account", v).apply()

    /** Un code vaut une heure : on s'arrête un peu avant. */
    fun codeStillValid(sentAt: Long, now: Long) = now - sentAt in 0..55 * 60_000L

    val bearer: String get() = sessionToken.ifEmpty { token }
    val hasCredentials: Boolean get() = bearer.isNotEmpty()

    fun getString(key: String, default: String = "") = sp.getString(key, default) ?: default
    fun putString(key: String, value: String) = sp.edit().putString(key, value).apply()
    fun getBool(key: String, default: Boolean) = sp.getBoolean(key, default)
    fun putBool(key: String, value: Boolean) = sp.edit().putBoolean(key, value).apply()
}
