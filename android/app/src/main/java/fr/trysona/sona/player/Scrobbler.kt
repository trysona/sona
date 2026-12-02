package fr.trysona.sona.player

import fr.trysona.sona.net.Api
import fr.trysona.sona.net.PlayPayload
import fr.trysona.sona.net.Prefs
import fr.trysona.sona.net.SonaApi
import fr.trysona.sona.net.Track
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.serialization.builtins.ListSerializer
import java.time.Instant

/**
 * Enregistre les écoutes terminées côté serveur (base de l'onglet Stats), comme `Scrobbler.swift`.
 * Règle de Last.fm : un titre de plus de 30 s compte s'il a été écouté au moins la moitié de sa durée
 * ou 4 minutes. Hors connexion, les écoutes attendent sur l'appareil ; le serveur ignore les doublons.
 */
object Scrobbler {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val key = "pendingPlays"
    private val serializer = ListSerializer(PlayPayload.serializer())
    private var sending = false

    private fun load(): MutableList<PlayPayload> =
        runCatching { Api.json.decodeFromString(serializer, Prefs.getString(key, "[]")).toMutableList() }.getOrDefault(mutableListOf())

    private fun save(list: List<PlayPayload>) = Prefs.putString(key, Api.json.encodeToString(serializer, list))


    var mapPlays: Boolean
        get() = Prefs.getBool("mapPlays", true)
        set(v) = Prefs.putBool("mapPlays", v)

    /** Lieu de l\x27écoute pour la carte : seulement si la localisation est autorisée et l\x27option active, arrondi à ~1 km. */
    @android.annotation.SuppressLint("MissingPermission")
    private fun place(): Pair<Double, Double>? {
        if (!mapPlays) return null
        val ctx = PlayerManager.appContext
        if (androidx.core.content.ContextCompat.checkSelfPermission(ctx, android.Manifest.permission.ACCESS_COARSE_LOCATION) != android.content.pm.PackageManager.PERMISSION_GRANTED) return null
        val lm = ctx.getSystemService(android.content.Context.LOCATION_SERVICE) as android.location.LocationManager
        val loc = listOf(android.location.LocationManager.NETWORK_PROVIDER, android.location.LocationManager.PASSIVE_PROVIDER).firstNotNullOfOrNull { runCatching { lm.getLastKnownLocation(it) }.getOrNull() } ?: return null
        if (System.currentTimeMillis() - loc.time > 3 * 3600_000L) return null
        return Math.round(loc.latitude * 100) / 100.0 to Math.round(loc.longitude * 100) / 100.0
    }
    fun qualifies(listened: Double, duration: Double) = duration > 30 && listened >= minOf(duration / 2, 240.0)

    @Synchronized
    fun record(track: Track, startedAt: Instant, listened: Double, duration: Double) {
        if (!qualifies(listened, duration)) return
        val list = load()
        list += PlayPayload(
            track.title, track.artist, track.album, track.source, track.sourceId, track.artistSourceId, track.albumSourceId,
            track.coverUrl, track.durationSeconds, listened.toInt(), startedAt.toString(), place()?.first, place()?.second,
        )
        save(list)
        flush()
    }

    fun flush() {
        if (sending) return
        sending = true
        scope.launch {
            try {
                val batch = synchronized(this@Scrobbler) { load() }
                if (batch.isEmpty()) return@launch
                SonaApi.submitPlays(batch)
                synchronized(this@Scrobbler) { save(load().filterNot { it in batch }) }
            } catch (_: Exception) { /* hors connexion : elles partiront au prochain envoi */ } finally { sending = false }
        }
    }
}
