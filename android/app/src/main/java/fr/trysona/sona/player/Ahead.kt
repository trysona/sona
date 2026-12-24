package fr.trysona.sona.player

import fr.trysona.sona.net.Prefs
import fr.trysona.sona.net.SonaApi
import fr.trysona.sona.net.Track
import fr.trysona.sona.net.ahead
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch

/**
 * Annonce au serveur les titres qu'on va sans doute lancer (suite de la file, haut de la page ouverte) : il cherche leur
 * adresse d'avance, sans rien télécharger, et le son démarre aussitôt.
 */
object Ahead {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val asked = HashMap<String, Long>()
    private const val AGAIN_MS = 20 * 60_000L

    /** À appeler depuis l'interface (fil principal). */
    fun announce(tracks: List<Track>) {
        if (!Prefs.hasCredentials) return
        val quality = PlayerManager.quality
        val fresh = pick(tracks.filter { !DownloadManager.isDownloaded(it) }, quality, System.currentTimeMillis())
        if (fresh.isNotEmpty()) scope.launch { runCatching { SonaApi.ahead(fresh, quality) } }
    }

    /** Cinq titres au plus, jamais deux fois le même en vingt minutes. */
    internal fun pick(tracks: List<Track>, quality: String, now: Long): List<Track> {
        val fresh = tracks.filter { it.isReleased && it.source != "upload" && now - (asked["$quality:${it.id}"] ?: -AGAIN_MS) >= AGAIN_MS }.distinctBy { it.id }.take(5)
        if (asked.size > 400) asked.clear()
        fresh.forEach { asked["$quality:${it.id}"] = now }
        return fresh
    }
}
