package fr.trysona.sona.ui

import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.content.pm.ActivityInfo
import android.view.TextureView
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Fullscreen
import androidx.compose.material.icons.rounded.FullscreenExit
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import fr.trysona.sona.net.Track
import fr.trysona.sona.party.PartyManager
import fr.trysona.sona.player.ClipPlayer
import fr.trysona.sona.player.PlayerManager
import kotlinx.coroutines.delay

private tailrec fun Context.activity(): Activity? = when (this) { is Activity -> this; is ContextWrapper -> baseContext.activity(); else -> null }

private fun fmt(ms: Long): String { val s = ms / 1000; return "%d:%02d".format(s / 60, s % 60) }

/** Le clip d'un titre. Un appui montre ou cache les commandes. Il s'ouvre où en est la musique, qui reprend où on le quitte. */
@Composable
fun ClipScreen(track: Track, onClose: () -> Unit) {
    val context = LocalContext.current
    val clip = remember(track.id) {
        ClipPlayer(context.applicationContext, track, if (PlayerManager.state.value.current?.id == track.id) PlayerManager.positionMs() else 0L)
    }
    val phase by clip.phase.collectAsStateCompat()
    val playing by clip.playing.collectAsStateCompat()
    val buffering by clip.buffering.collectAsStateCompat()
    val aspect by clip.aspect.collectAsStateCompat()
    val ended by clip.ended.collectAsStateCompat()
    var touches by remember { mutableIntStateOf(0) }
    var controls by remember { mutableStateOf(true) }
    var slow by remember { mutableStateOf(false) }
    var wide by remember { mutableStateOf(false) }
    val lifecycle = LocalLifecycleOwner.current.lifecycle

    DisposableEffect(clip) {
        // La musique se tait pendant le clip (chez un invité d'écoute ensemble aussi), puis reprend.
        val music = PlayerManager.player
        val resume = music.playWhenReady
        val held = PartyManager.held
        PartyManager.held = true
        music.pause()
        val observer = LifecycleEventObserver { _, event -> if (event == Lifecycle.Event.ON_STOP) clip.player.pause() }
        lifecycle.addObserver(observer)
        onDispose {
            lifecycle.removeObserver(observer)
            val at = clip.musicPositionMs
            if (at != null && PartyManager.state.value?.isHost != false && PlayerManager.state.value.current?.id == track.id) {
                PlayerManager.seekTo(if (music.duration > 0) at.coerceAtMost(music.duration - 1_000) else at)
            }
            clip.release()
            PartyManager.held = held
            if (resume) music.play()
        }
    }
    // Plein écran : le téléphone passe en largeur, barres du système cachées ; tout revient en sortant.
    DisposableEffect(wide) {
        val activity = context.activity()
        val bars = activity?.let { WindowCompat.getInsetsController(it.window, it.window.decorView) }
        if (wide) {
            activity?.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
            bars?.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            bars?.hide(WindowInsetsCompat.Type.systemBars())
        }
        onDispose {
            if (wide) { activity?.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED; bars?.show(WindowInsetsCompat.Type.systemBars()) }
        }
    }
    LaunchedEffect(touches, playing, controls) { if (playing && controls) { delay(3_500); controls = false } }
    LaunchedEffect(phase) { slow = false; if (phase == ClipPlayer.Phase.Loading) { delay(6_000); slow = true } }
    LaunchedEffect(ended) { if (ended) onClose() }
    BackHandler { if (wide) wide = false else onClose() }

    BoxWithConstraints(Modifier.fillMaxSize().background(Color.Black).pointerInput(Unit) { detectTapGestures { controls = !controls } }, Alignment.Center) {
        AndroidView(
            factory = { TextureView(it).also { view -> view.keepScreenOn = true; clip.player.setVideoTextureView(view) } },
            modifier = Modifier.aspectRatio(aspect, matchHeightConstraintsFirst = maxWidth / maxHeight > aspect),
        )
        when {
            phase == ClipPlayer.Phase.Failed -> Column(Modifier.padding(32.dp), Arrangement.spacedBy(16.dp), Alignment.CenterHorizontally) {
                Text("Le clip ne se lance pas pour l'instant.", style = Typo.headline, color = Color.White, textAlign = TextAlign.Center)
                PillButton("Réessayer", { clip.retry() }, Modifier.width(180.dp))
            }
            phase == ClipPlayer.Phase.Loading || buffering && !ended -> Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(14.dp)) {
                CircularProgressIndicator(Modifier.size(40.dp), color = Color.White, strokeWidth = 3.dp)
                if (slow) Text("Le clip se prépare, encore un instant…", style = Typo.rowSubtitle, color = Tone.secondary)
            }
        }
        AnimatedVisibility(controls && phase == ClipPlayer.Phase.Showing, Modifier.align(Alignment.BottomCenter), enter = fadeIn(tween(200)), exit = fadeOut(tween(400))) {
            ClipBar(track, clip, playing, wide, { wide = !wide; touches++ }) { touches++ }
        }
        AnimatedVisibility(controls || phase != ClipPlayer.Phase.Showing, Modifier.align(Alignment.TopStart), enter = fadeIn(tween(200)), exit = fadeOut(tween(400))) {
            CircleButton(Icons.Rounded.Close, "Fermer le clip", onClose, Modifier.safeDrawingPadding().padding(14.dp))
        }
    }
}

@Composable
private fun ClipBar(track: Track, clip: ClipPlayer, playing: Boolean, wide: Boolean, onWide: () -> Unit, onTouch: () -> Unit) {
    val position by clip.positionMs.collectAsStateCompat()
    val duration by clip.durationMs.collectAsStateCompat()
    var drag by remember { mutableStateOf<Float?>(null) }
    val total = duration.coerceAtLeast(1L).toFloat()
    val at = (drag ?: position.toFloat()).coerceIn(0f, total)
    Column(
        Modifier.fillMaxWidth().background(Brush.verticalGradient(listOf(Color.Transparent, Color.Black.copy(alpha = 0.85f))))
            .pointerInput(Unit) { detectTapGestures { onTouch() } }.safeDrawingPadding().padding(start = 20.dp, end = 20.dp, top = 40.dp, bottom = 12.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
            Box(Modifier.size(52.dp).pressable(scale = 0.88f) { onTouch(); clip.toggle() }.clip(CircleShape).background(Color.White), Alignment.Center) { PlayPauseIcon(playing, 30.dp, Color.Black) }
            Column(Modifier.weight(1f)) {
                Text(track.shownTitle, style = Typo.headline, color = Color.White, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(track.artistLine, style = Typo.rowSubtitle, color = Tone.secondary, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            CircleButton(if (wide) Icons.Rounded.FullscreenExit else Icons.Rounded.Fullscreen, if (wide) "Quitter le plein écran" else "Plein écran", onWide)
        }
        Slider(
            at, { drag = it; onTouch() }, valueRange = 0f..total,
            onValueChangeFinished = { drag?.let { clip.seekTo(it.toLong()) }; drag = null },
            colors = SliderDefaults.colors(thumbColor = Color.White, activeTrackColor = Color.White, inactiveTrackColor = Color.White.copy(alpha = 0.25f)),
        )
        Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween) {
            val digits = Typo.caption.copy(fontFeatureSettings = "tnum")
            Text(fmt(at.toLong()), style = digits, color = Tone.secondary)
            Text("-" + fmt((duration - at.toLong()).coerceAtLeast(0L)), style = digits, color = Tone.secondary)
        }
    }
}
