package fr.sona.quest

import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.VideoSize
import androidx.media3.exoplayer.DefaultLoadControl
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.MergingMediaSource
import androidx.media3.exoplayer.source.ProgressiveMediaSource
import androidx.media3.exoplayer.upstream.DefaultLoadErrorHandlingPolicy
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * Le clip d'un titre, en plein écran. Le serveur donne l'image et le son séparément : on les joue ensemble. Une panne de
 * passage se retente toute seule, au même endroit ; au bout du compte, on propose « Réessayer ».
 */
class ClipPlayer(private val track: Track) {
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

    val player: ExoPlayer = ExoPlayer.Builder(Hub.app)
        .setLoadControl(DefaultLoadControl.Builder().setBufferDurationsMs(15_000, 50_000, 1_000, 2_500).build())
        .setAudioAttributes(AudioAttributes.Builder().setUsage(C.USAGE_MEDIA).setContentType(C.AUDIO_CONTENT_TYPE_MOVIE).build(), true)
        .setHandleAudioBecomingNoisy(true)
        .build()

    init {
        player.addListener(object : Player.Listener {
            override fun onIsPlayingChanged(isPlaying: Boolean) {
                playing.value = isPlaying
                if (isPlaying) tries = 0
            }

            override fun onPlaybackStateChanged(state: Int) {
                buffering.value = state == Player.STATE_BUFFERING
                ended.value = state == Player.STATE_ENDED
            }

            override fun onRenderedFirstFrame() { phase.value = Phase.Showing }

            override fun onVideoSizeChanged(size: VideoSize) {
                if (size.width > 0 && size.height > 0) aspect.value = size.width * size.pixelWidthHeightRatio / size.height
            }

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
        if (++tries >= 4) {
            phase.value = Phase.Failed
            return
        }
        val at = player.currentPosition
        scope.launch {
            delay(tries * 1_200L)
            open(at)
        }
    }

    private fun open(at: Long) {
        scope.launch {
            // La fiche est relue à chaque essai : l'adresse du son change quand celui de Sona est prêt.
            val info = withContext(Dispatchers.IO) { runCatching { Hub.api.clip(track, mix = true) }.getOrNull() }
            val video = info?.videoPath
            val audio = info?.audioPath
            if (video == null || audio == null) return@launch failed()
            val factory = ProgressiveMediaSource.Factory(Hub.dataSource()).setLoadErrorHandlingPolicy(DefaultLoadErrorHandlingPolicy(5))
            fun source(path: String) = factory.createMediaSource(MediaItem.fromUri("${Hub.settings.server}$path?h=1080"))
            player.setMediaSource(MergingMediaSource(true, true, source(video), source(audio)), at)
            player.prepare()
            player.play()
        }
    }

    fun retry() {
        tries = 0
        phase.value = Phase.Loading
        open(player.currentPosition)
    }

    fun toggle() {
        if (player.playbackState == Player.STATE_ENDED) player.seekTo(0)
        if (player.playWhenReady && player.playbackState != Player.STATE_ENDED) player.pause() else player.play()
    }

    fun seekBy(deltaMs: Long) {
        val end = player.duration.takeIf { it > 0 } ?: return
        seekTo(player.currentPosition + deltaMs, end)
    }

    fun seekTo(ms: Long, end: Long = player.duration) {
        val to = ms.coerceIn(0L, end.coerceAtLeast(0L))
        player.seekTo(to)
        positionMs.value = to
    }

    fun release() {
        scope.cancel()
        player.release()
    }
}
