package fr.trysona.sona.player

import androidx.core.net.toUri
import androidx.media3.common.MediaItem
import fr.trysona.sona.net.Api
import fr.trysona.sona.net.Prefs
import fr.trysona.sona.net.Track
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.serialization.Serializable

/** État de la séparation voix / instrumental (faite par l'IA du serveur). */
sealed interface Separation {
    data object Idle : Separation
    data class Waiting(val ahead: Int) : Separation
    data class Running(val progress: Double) : Separation
    data object Downloading : Separation
    data object Ready : Separation
    data class Failed(val message: String) : Separation
}

/**
 * Mode chant (équivalent de `setSingAlong` / `VocalRemover` d'iOS) : le serveur sépare le titre ; on joue la piste instrumentale
 * à la place du titre (position conservée) et, selon le curseur « Voix », la piste de voix par-dessus sur un second lecteur.
 */
object Karaoke {
    @Serializable private data class Status(val status: String = "", val progress: Double? = null, val ahead: Int? = null, val error: String? = null, val quality: String? = null)

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val _separation = MutableStateFlow<Separation>(Separation.Idle)
    val separation: StateFlow<Separation> = _separation
    val on = MutableStateFlow(false)
    val vocalLevel = MutableStateFlow(Prefs.getString("vocalLevel", "0").toFloatOrNull() ?: 0f)

    private var job: Job? = null
    private var vocals: androidx.media3.exoplayer.ExoPlayer? = null
    private var swapped = false

    fun start() {
        scope.launch {
            PlayerManager.state.map { it.current?.id }.distinctUntilChanged().collect { if (on.value) begin() }
        }
    }

    fun setOn(value: Boolean) {
        if (on.value == value) return
        on.value = value
        if (value) begin() else end()
    }

    fun setVocalLevel(level: Float) {
        vocalLevel.value = level; Prefs.putString("vocalLevel", level.toString())
        vocals?.volume = level
    }

    private fun begin() {
        job?.cancel(); releaseVocals()
        val track = PlayerManager.state.value.current ?: return
        swapped = false
        _separation.value = Separation.Waiting(0)
        job = scope.launch {
            var requested = false
            while (on.value && PlayerManager.state.value.current?.id == track.id) {
                val st = runCatching {
                    if (requested) Api.get<Status>("/karaoke/${track.source}/${track.sourceId}")
                    else Api.post<Status>("/karaoke/${track.source}/${track.sourceId}").also { requested = true }
                }.getOrNull()
                when (st?.status) {
                    "ready" -> { if (!swapped) apply(track, st.quality ?: "hq"); return@launch }
                    "failed" -> { _separation.value = Separation.Failed(st.error ?: "Séparation impossible pour ce titre."); return@launch }
                    "running" -> _separation.value = Separation.Running(st.progress ?: 0.0)
                    "queued" -> _separation.value = Separation.Waiting(st.ahead ?: 0)
                    "absent" -> requested = false // serveur redémarré : on redemande
                }
                delay(4000)
            }
        }
    }

    private fun stemUri(t: Track, stem: String, q: String) = Api.url("/stream/${t.source}/${t.sourceId}/karaoke/$stem", mapOf("quality" to q)).toString().toUri()

    private fun apply(track: Track, quality: String) {
        _separation.value = Separation.Downloading
        PlayerManager.swapCurrentUri(stemUri(track, "instrumental", quality))
        swapped = true
        val aux = PlayerManager.newAuxPlayer()
        aux.setMediaItem(MediaItem.fromUri(stemUri(track, "vocals", quality)))
        aux.volume = vocalLevel.value
        aux.prepare()
        vocals = aux
        _separation.value = Separation.Ready
        // Cale la voix sur le lecteur principal (position, pause) toutes les 1,5 s.
        scope.launch {
            while (vocals === aux) {
                val main = PlayerManager.player
                aux.playWhenReady = main.isPlaying && vocalLevel.value > 0.01f
                if (kotlin.math.abs(aux.currentPosition - main.currentPosition) > 300) aux.seekTo(main.currentPosition)
                delay(1500)
            }
        }
    }

    private fun end() {
        job?.cancel(); releaseVocals()
        if (swapped) PlayerManager.swapCurrentUri(null)
        swapped = false
        _separation.value = Separation.Idle
    }

    private fun releaseVocals() { vocals?.release(); vocals = null }
}
