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
        set(v) = sp.edit().putString("baseUrl", v.trim().trimEnd('/')).apply()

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

    val bearer: String get() = sessionToken.ifEmpty { token }
    val hasCredentials: Boolean get() = bearer.isNotEmpty()

    fun getString(key: String, default: String = "") = sp.getString(key, default) ?: default
    fun putString(key: String, value: String) = sp.edit().putString(key, value).apply()
    fun getBool(key: String, default: Boolean) = sp.getBoolean(key, default)
    fun putBool(key: String, value: Boolean) = sp.edit().putBoolean(key, value).apply()
}
