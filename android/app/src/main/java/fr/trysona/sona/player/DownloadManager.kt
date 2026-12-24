package fr.trysona.sona.player

import android.content.Context
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import fr.trysona.sona.auth.SupabaseAuth
import fr.trysona.sona.net.Api
import fr.trysona.sona.net.Prefs
import fr.trysona.sona.net.SonaApi
import fr.trysona.sona.net.mixes
import fr.trysona.sona.net.Track
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.builtins.ListSerializer
import okhttp3.Request
import java.io.File
import java.util.concurrent.TimeUnit

/**
 * Écoute hors ligne (comme `DownloadManager.swift`) : fichiers audio gardés dans le stockage privé de l'appli,
 * lus en priorité par le lecteur. Un téléchargement à la fois (le serveur prépare un fichier à la fois) ;
 * la file reprend au prochain lancement.
 */
object DownloadManager {
    @Serializable data class Item(val track: Track, val fileName: String, val bytes: Long, val addedAt: Long)
    data class State(val items: List<Item> = emptyList(), val queue: List<Track> = emptyList(), val activeId: String? = null, val failures: Map<String, String> = emptyMap())

    private lateinit var dir: File
    private lateinit var appContext: Context
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val _state = MutableStateFlow(State())
    val state: StateFlow<State> = _state
    private var worker: Job? = null
    private val itemsSer = ListSerializer(Item.serializer())
    private val queueSer = ListSerializer(Track.serializer())

    var wifiOnly: Boolean
        get() = Prefs.getBool("downloads.wifiOnly", false)
        set(v) = Prefs.putBool("downloads.wifiOnly", v)

    fun init(context: Context) {
        appContext = context.applicationContext
        dir = File(context.filesDir, "downloads").apply { mkdirs() }
        val items = runCatching { Api.json.decodeFromString(itemsSer, Prefs.getString("downloads.items", "[]")) }.getOrDefault(emptyList()).filter { File(dir, it.fileName).exists() }
        val queue = runCatching { Api.json.decodeFromString(queueSer, Prefs.getString("downloads.queue", "[]")) }.getOrDefault(emptyList())
        _state.value = State(items, queue)
        if (queue.isNotEmpty()) kick()
    }

    fun file(track: Track): File? = _state.value.items.firstOrNull { it.track.id == track.id }?.let { File(dir, it.fileName) }?.takeIf { it.exists() }
    fun isDownloaded(track: Track) = file(track) != null
    fun totalBytes() = _state.value.items.sumOf { it.bytes }


    /** Téléchargements intelligents : à l\x27ouverture en Wi-Fi, le Mix du jour est téléchargé d\x27avance. */
    var smart: Boolean
        get() = Prefs.getBool("downloads.smart", false)
        set(v) = Prefs.putBool("downloads.smart", v)

    suspend fun smartRun() {
        if (!smart) return
        val cm = appContext.getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager
        val unmetered = cm.getNetworkCapabilities(cm.activeNetwork)?.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED) == true
        if (!unmetered) return
        val mix = runCatching { with(SonaApi) { mixes() } }.getOrNull()?.firstOrNull() ?: return
        enqueue(mix.tracks.take(25))
    }
    private fun persist() {
        val s = _state.value
        Prefs.putString("downloads.items", Api.json.encodeToString(itemsSer, s.items))
        Prefs.putString("downloads.queue", Api.json.encodeToString(queueSer, s.queue))
    }

    fun enqueue(tracks: List<Track>) {
        _state.update { s -> s.copy(queue = s.queue + tracks.filter { t -> s.items.none { it.track.id == t.id } && s.queue.none { it.id == t.id } && t.isReleased }) }
        persist(); kick()
    }

    fun remove(track: Track) {
        _state.value.items.firstOrNull { it.track.id == track.id }?.let { File(dir, it.fileName).delete() }
        _state.update { s -> s.copy(items = s.items.filterNot { it.track.id == track.id }, queue = s.queue.filterNot { it.id == track.id }) }
        persist()
    }

    fun removeAll() { _state.value.items.forEach { File(dir, it.fileName).delete() }; _state.update { it.copy(items = emptyList(), queue = emptyList()) }; persist() }

    private fun onWifiOrAllowed(): Boolean {
        if (!wifiOnly) return true
        val cm = appContext.getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager
        val caps = cm.getNetworkCapabilities(cm.activeNetwork) ?: return false
        return caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)
    }

    private fun kick() {
        if (worker?.isActive == true) return
        worker = scope.launch {
            while (true) {
                val track = _state.value.queue.firstOrNull() ?: break
                if (!onWifiOrAllowed()) { _state.update { it.copy(failures = it.failures + (track.id to "En attente du Wi-Fi")) }; break }
                _state.update { it.copy(activeId = track.id, failures = it.failures - track.id) }
                try { download(track) } catch (e: Exception) {
                    _state.update { it.copy(failures = it.failures + (track.id to (e.message ?: "Échec"))) }
                }
                _state.update { it.copy(queue = it.queue.filterNot { q -> q.id == track.id }, activeId = null) }
                persist()
            }
        }
    }

    /** `live=false` : le fichier complet vérifié, jamais le relais direct (téléchargement hors ligne). */
    private suspend fun download(track: Track) = withContext(Dispatchers.IO) {
        val quality = PlayerManager.quality
        SonaApi.prepareStream(track.source, track.sourceId, quality)
        val url = Api.url("/stream/${track.source}/${track.sourceId}", mapOf("quality" to quality, "format" to "auto", "live" to "false"))
        val token = SupabaseAuth.freshAccessToken() ?: Prefs.bearer
        val client = Api.http.newBuilder().readTimeout(10, TimeUnit.MINUTES).build()
        val name = track.id.replace(Regex("[^A-Za-z0-9_-]"), "_") + ".audio"
        val tmp = File(dir, "$name.part")
        client.newCall(Request.Builder().url(url).header("Authorization", "Bearer $token").build()).execute().use { r ->
            if (!r.isSuccessful) throw java.io.IOException("Erreur ${r.code}")
            tmp.outputStream().use { out -> r.body.byteStream().copyTo(out) }
        }
        val target = File(dir, name)
        tmp.renameTo(target)
        if (_state.value.queue.none { it.id == track.id }) { target.delete(); return@withContext }
        _state.update { it.copy(items = listOf(Item(track, name, target.length(), System.currentTimeMillis())) + it.items.filterNot { i -> i.track.id == track.id }) }
    }
}
