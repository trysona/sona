package fr.trysona.sona.ui

import android.graphics.Matrix
import android.view.TextureView
import androidx.annotation.OptIn
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.currentStateAsState
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.Player
import androidx.media3.common.VideoSize
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.DefaultLoadControl
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.ProgressiveMediaSource
import fr.trysona.sona.net.Api
import fr.trysona.sona.net.ApiError
import fr.trysona.sona.net.Prefs
import fr.trysona.sona.player.PlayerManager
import kotlinx.coroutines.delay
import kotlinx.serialization.Serializable

/** Les pochettes animées des albums, demandées une fois par album (`MotionStore` sur iPhone). */
private object MotionStore {
    @Serializable
    private data class AlbumMotion(val tall: String? = null, val square: String? = null)
    /** « tall », « square », ou vide : l'album n'en a pas. */
    private val known = mutableMapOf<String, String>()

    suspend fun kind(source: String, id: String): String? {
        if (source == "exclusive") return null
        val kind = known["$source:$id"] ?: try {
            Api.get<AlbumMotion>("/albums/$source/$id/motion").let { if (it.tall != null) "tall" else if (it.square != null) "square" else "" }
        } catch (e: kotlinx.coroutines.CancellationException) { throw e } catch (e: Exception) {
            if ((e as? ApiError.Server)?.status != 404) return null  // réseau ou serveur : on réessaiera
            ""
        }
        known["$source:$id"] = kind
        return kind.ifEmpty { null }
    }
}

/**
 * La pochette animée de l'album, muette et en boucle, par-dessus la fixe ; rien ne s'affiche tant qu'elle n'est pas prête ou si
 * l'album n'en a pas. Elle ne tourne que bien visible : une seule à la fois dans une rangée de grandes cartes.
 */
@OptIn(UnstableApi::class)
@Composable
fun MotionCover(source: String, id: String, modifier: Modifier = Modifier) {
    if (LocalArtPaused.current || reduceMotion()) return
    var watched by remember { mutableStateOf(false) }
    val resumed = LocalLifecycleOwner.current.lifecycle.currentStateAsState().value.isAtLeast(Lifecycle.State.STARTED)
    val kind by produceState<String?>(null, source, id, watched) {
        if (value != null || !watched) return@produceState
        delay(500)  // une carte seulement traversée ne demande rien
        value = MotionStore.kind(source, id)
    }
    Box(modifier.onGloballyPositioned {
        val seen = it.boundsInWindow(); val all = it.size.width.toFloat() * it.size.height
        watched = all > 0 && seen.width * seen.height / all > 0.8f
    }) { if (watched && resumed) kind?.let { Loop("${Prefs.baseUrl}/albums/$source/$id/motion/$it.mp4") } }
}

@OptIn(UnstableApi::class)
@Composable
private fun Loop(url: String) {
    val context = LocalContext.current
    var ready by remember(url) { mutableStateOf(false) }
    val shown by animateFloatAsState(if (ready) 1f else 0f, tween(500), label = "motion")
    val player = remember(url) {
        ExoPlayer.Builder(context).setLoadControl(DefaultLoadControl.Builder().setBufferDurationsMs(4_000, 12_000, 500, 1_000).build()).build().apply {
            volume = 0f; repeatMode = Player.REPEAT_MODE_ONE
            trackSelectionParameters = trackSelectionParameters.buildUpon().setTrackTypeDisabled(C.TRACK_TYPE_AUDIO, true).build()
        }
    }
    DisposableEffect(player) { onDispose { player.release() } }
    LaunchedEffect(player) {
        val factory = PlayerManager.dataFactory ?: return@LaunchedEffect
        player.setMediaSource(ProgressiveMediaSource.Factory(factory).createMediaSource(MediaItem.fromUri(url)))
        player.prepare(); player.play()
    }
    AndroidView(
        factory = { ctx ->
            TextureView(ctx).also { view ->
                view.isOpaque = false
                var video = VideoSize.UNKNOWN
                // La vidéo remplit le cadre : ce qui dépasse est coupé, comme une image.
                fun fit() {
                    val w = view.width.toFloat(); val h = view.height.toFloat()
                    if (w <= 0 || h <= 0 || video.width <= 0 || video.height <= 0) return
                    val k = maxOf(w / video.width, h / video.height)
                    view.setTransform(Matrix().apply { setScale(video.width * k / w, video.height * k / h, w / 2, h / 2) })
                }
                view.addOnLayoutChangeListener { _, _, _, _, _, _, _, _, _ -> fit() }
                player.addListener(object : Player.Listener {
                    override fun onVideoSizeChanged(size: VideoSize) { video = size; fit() }
                    override fun onRenderedFirstFrame() { ready = true }
                })
                player.setVideoTextureView(view)
            }
        },
        modifier = Modifier.fillMaxSize().graphicsLayer { alpha = shown },
    )
}
