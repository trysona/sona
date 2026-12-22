package fr.sona.tv

import android.content.Context
import android.os.Build
import java.util.UUID

/** Réglages de l'app : serveur, session, nom de la TV dans Sona Connect. */
class Settings(context: Context) {
    private val prefs = context.getSharedPreferences("sona", Context.MODE_PRIVATE)

    var server: String
        get() = (prefs.getString("server", null) ?: DEFAULT_SERVER).trimEnd('/')
        set(value) = prefs.edit().putString("server", value.trim().trimEnd('/')).apply()

    var token: String
        get() = prefs.getString("token", "") ?: ""
        set(value) = prefs.edit().putString("token", value).apply()

    /** Identifiant stable de cette TV dans Sona Connect. */
    val deviceId: String
        get() {
            val saved = prefs.getString("device_id", null)
            if (!saved.isNullOrBlank()) return saved
            val fresh = "tv-" + UUID.randomUUID().toString().replace("-", "").take(14)
            prefs.edit().putString("device_id", fresh).apply()
            return fresh
        }

    var deviceName: String
        get() = (prefs.getString("device_name", null) ?: defaultName()).take(60)
        set(value) = prefs.edit().putString("device_name", value.trim().ifEmpty { defaultName() }).apply()

    /** Garder l'écran allumé (pas d'économiseur d'écran) tant que la musique joue : les paroles restent à l'écran. */
    var keepScreenOn: Boolean
        get() = prefs.getBoolean("keep_screen_on", true)
        set(value) = prefs.edit().putBoolean("keep_screen_on", value).apply()

    /** Dernières recherches qui ont mené quelque part, la plus récente d'abord. */
    var recentSearches: List<String>
        get() = prefs.getString("recent_searches", "").orEmpty().split('\n').filter { it.isNotBlank() }
        set(value) = prefs.edit().putString("recent_searches", value.joinToString("\n")).apply()

    private fun defaultName(): String {
        val model = Build.MODEL.orEmpty().trim()
        return if (model.isBlank()) "Android TV" else "Android TV · $model"
    }

    companion object {
        const val DEFAULT_SERVER = "https://141-253-108-13.sslip.io"
    }
}
