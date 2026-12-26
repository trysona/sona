package fr.trysona.sona.player

import android.content.Context
import android.net.ConnectivityManager
import androidx.annotation.OptIn
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.VideoSize
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.DefaultLoadControl
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.MergingMediaSource
import androidx.media3.exoplayer.source.ProgressiveMediaSource
import androidx.media3.exoplayer.upstream.DefaultLoadErrorHandlingPolicy
import fr.trysona.sona.net.Prefs
import fr.trysona.sona.net.SonaApi
import fr.trysona.sona.net.Track
import fr.trysona.sona.net.clip
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch

/**
 * Le clip d'un titre. Le serveur donne l'image et le son séparément : on les joue ensemble. Une panne de passage se
 * retente toute seule, au même endroit ; au bout du compte, on propose « Réessayer ». [startMs] : où en est le morceau.
 */
@OptIn(UnstableApi::class)
class ClipPlayer(context: Context, private val track: Track, startMs: Long = 0L) {
    enum class Phase { Loading, Showing, Failed }

    val phase = MutableStateFlow(Phase.Loading)
    val playing = MutableStateFlow(false)
    val buffering = MutableStateFlow(true)
    val positionMs = MutableStateFlow(0L)
    val durationMs = MutableStateFlow(0L)
    val aspect = MutableStateFlow(16f / 9f)
    val ended = MutableStateFlow(false)

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private var tries = 0
    /** Avance du clip sur le morceau (une intro, par exemple) : clip = morceau + [shiftMs]. */
    private var shiftMs = 0L
    /** Départ demandé, dans le temps du morceau ; oublié une fois le clip ouvert. */
    private var musicAt: Long? = startMs.takeIf { it > 1_000 }

    /** L'endroit du morceau qui correspond à l'image, pour que la musique reprenne là. */
    val musicPositionMs: Long? get() = if (phase.value == Phase.Showing) (player.currentPosition - shiftMs).coerceAtLeast(0L) else null

    // Les données mobiles sont comptées : l'image y est moins fine.
    private val height = if ((context.getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager).isActiveNetworkMetered) 720 else 1080

    val player: ExoPlayer = ExoPlayer.Builder(context)
        .setLoadControl(DefaultLoadControl.Builder().setBufferDurationsMs(15_000, 50_000, 1_000, 2_500).build())
        .setAudioAttributes(AudioAttributes.Builder().setUsage(C.USAGE_MEDIA).setContentType(C.AUDIO_CONTENT_TYPE_MOVIE).build(), true)
        .setHandleAudioBecomingNoisy(true)
        .build()

    init {
        player.addListener(object : Player.Listener {
            override fun onIsPlayingChanged(isPlaying: Boolean) { playing.value = isPlaying; if (isPlaying) tries = 0 }
            override fun onPlaybackStateChanged(state: Int) { buffering.value = state == Player.STATE_BUFFERING; ended.value = state == Player.STATE_ENDED }
            override fun onRenderedFirstFrame() { phase.value = Phase.Showing }
            override fun onVideoSizeChanged(size: VideoSize) { if (size.width > 0 && size.height > 0) aspect.value = size.width * size.pixelWidthHeightRatio / size.height }
            override fun onPlayerError(error: PlaybackException) = failed()
        })
        scope.launch {
            while (true) {
                positionMs.value = player.currentPosition
                durationMs.value = player.duration.takeIf { it > 0 } ?: 0L
                delay(250)
            }
        }
        open(0L)
    }

    private fun failed() {
        if (++tries >= 4) { phase.value = Phase.Failed; return }
        val at = player.currentPosition
        scope.launch { delay(tries * 1_200L); open(at) }
    }

    private fun open(at: Long) {
        scope.launch {
            // La fiche est relue à chaque essai : l'adresse du son change quand celui de Sona est prêt.
            val info = try { SonaApi.clip(track, mix = true) } catch (e: kotlinx.coroutines.CancellationException) { throw e } catch (_: Exception) { null }
            val video = info?.videoPath
            val audio = info?.audioPath
            if (video == null || audio == null) return@launch failed()
            val factory = ProgressiveMediaSource.Factory(PlayerManager.dataFactory!!).setLoadErrorHandlingPolicy(DefaultLoadErrorHandlingPolicy(5))
            fun source(path: String) = factory.createMediaSource(MediaItem.fromUri("${Prefs.baseUrl}$path?h=$height"))
            shiftMs = ((info.shift ?: 0.0) * 1000).toLong()
            val start = musicAt?.let { (it + shiftMs).coerceAtLeast(0L) } ?: at
            musicAt = null
            player.setMediaSource(MergingMediaSource(true, true, source(video), source(audio)), start)
            player.prepare(); player.play()
        }
    }

    fun retry() { tries = 0; phase.value = Phase.Loading; open(player.currentPosition) }

    fun toggle() {
        if (player.playbackState == Player.STATE_ENDED) { player.seekTo(0); player.play() }
        else if (player.playWhenReady) player.pause() else player.play()
    }

    fun seekTo(ms: Long) {
        val end = player.duration.takeIf { it > 0 } ?: return
        val to = ms.coerceIn(0L, end)
        player.seekTo(to); positionMs.value = to
    }

    fun release() { scope.cancel(); player.release() }
}
