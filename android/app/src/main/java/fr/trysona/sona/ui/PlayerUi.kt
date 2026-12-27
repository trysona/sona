@file:OptIn(androidx.compose.animation.ExperimentalSharedTransitionApi::class)

package fr.trysona.sona.ui

import android.media.AudioManager
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.SharedTransitionLayout
import androidx.compose.animation.SharedTransitionScope
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.basicMarquee
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.automirrored.rounded.VolumeMute
import androidx.compose.material.icons.automirrored.rounded.VolumeUp
import androidx.compose.material.icons.rounded.AddReaction
import androidx.compose.material.icons.rounded.Bedtime
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Devices
import androidx.compose.material.icons.rounded.DirectionsCar
import androidx.compose.material.icons.rounded.FastForward
import androidx.compose.material.icons.rounded.FastRewind
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.KeyboardArrowUp
import androidx.compose.material.icons.rounded.Lyrics
import androidx.compose.material.icons.rounded.MoreHoriz
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Repeat
import androidx.compose.material.icons.rounded.RepeatOne
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material.icons.rounded.SmartDisplay
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material.icons.rounded.Waves
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.media3.common.Player
import androidx.palette.graphics.Palette
import coil3.SingletonImageLoader
import coil3.compose.AsyncImage
import coil3.request.ImageRequest
import coil3.request.SuccessResult
import coil3.request.allowHardware
import coil3.toBitmap
import fr.trysona.sona.net.SonaApi
import fr.trysona.sona.net.Track
import fr.trysona.sona.net.clip
import fr.trysona.sona.player.Likes
import fr.trysona.sona.player.PlayerManager
import fr.trysona.sona.player.SleepTimer
import fr.trysona.sona.player.mix.MixEngine
import kotlin.math.abs
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** Position de lecture, rafraîchie 4 fois par seconde. */
@Composable
fun positionMs(): Long = produceState(PlayerManager.positionMs()) {
    while (true) { value = PlayerManager.positionMs(); delay(250) }
}.value

/** Couleur dominante (sombre) de la pochette : mini-lecteur et fiches. */
@Composable
fun rememberCoverColor(url: String?): Color {
    val context = LocalContext.current
    val color by produceState(Color(0xFF202020), url) {
        if (url.isNullOrBlank()) return@produceState
        val result = SingletonImageLoader.get(context).execute(ImageRequest.Builder(context).data(url).allowHardware(false).build())
        val bitmap = (result as? SuccessResult)?.image?.toBitmap() ?: return@produceState
        val p = Palette.from(bitmap).generate()
        val swatch = p.darkVibrantSwatch ?: p.darkMutedSwatch ?: p.vibrantSwatch ?: p.dominantSwatch
        if (swatch != null) value = Color(swatch.rgb)
    }
    return animateColorAsState(color, tween(600), label = "cover").value
}

/** Lecture/pause : le pictogramme sortant rapetisse, l'entrant grandit (`symbolEffect(.replace)`). */
@Composable
fun PlayPauseIcon(playing: Boolean, size: Dp, tint: Color = Color.White) {
    AnimatedContent(playing, label = "playPause", transitionSpec = {
        (scaleIn(Motion.snappy(), 0.4f) + fadeIn(tween(120))) togetherWith (scaleOut(tween(120), 0.4f) + fadeOut(tween(100)))
    }) { on -> Icon(if (on) Icons.Rounded.Pause else Icons.Rounded.PlayArrow, "Lecture/pause", Modifier.size(size), tint = tint) }
}

/** Mini-lecteur façon Cider : carte teintée par la pochette, titre qui suit le doigt, barre droite, grand bouton lecture. */
@Composable
fun MiniPlayer(modifier: Modifier = Modifier, onOpen: () -> Unit) {
    val s by PlayerManager.state.collectAsStateCompat()
    val track = s.current ?: return
    val pos = positionMs()
    val base = rememberCoverColor(track.coverUrl)
    val haptic = rememberHaptic()
    var drag by remember { mutableFloatStateOf(0f) }
    val shownDrag by animateFloatAsState(drag, if (drag == 0f) Motion.snappy() else androidx.compose.animation.core.snap(), label = "drag")
    var backwards by remember { mutableStateOf(false) }
    val artScale by animateFloatAsState(if (s.playing) 1f else 0.9f, Motion.bouncy(), label = "miniArt")
    val progress by animateFloatAsState(if (s.durationMs > 0) (pos.toFloat() / s.durationMs).coerceIn(0f, 1f) else 0f, tween(500, easing = androidx.compose.animation.core.LinearEasing), label = "miniProgress")
    val tint = Tint(base)
    Box(modifier.fillMaxWidth().height(68.dp).pressable(scale = 0.98f, onClick = onOpen).clip(RoundedCornerShape(30.dp)).background(tint.container)) {
        Row(Modifier.fillMaxSize().padding(start = 12.dp, end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Artwork(track.coverUrl, 46.dp, Modifier.graphicsLayer { scaleX = artScale; scaleY = artScale }, circle = true)
            AnimatedContent(
                track, Modifier.weight(1f).fillMaxSize().clip(RoundedCornerShape(0.dp)).pointerInput(Unit) {
                    // À gauche le suivant, à droite le précédent ; sans suivant, le titre résiste.
                    detectHorizontalDragGestures(
                        onDragEnd = {
                            if (drag < -110f && PlayerManager.canNext) { backwards = false; haptic(); PlayerManager.next() }
                            else if (drag > 110f) { backwards = true; haptic(); PlayerManager.previousTrack() }
                            drag = 0f
                        },
                        onDragCancel = { drag = 0f },
                    ) { _, d -> drag += if (drag + d < 0 && !PlayerManager.canNext) d / 4 else d }
                },
                contentKey = { it.id }, label = "miniTitle",
                transitionSpec = {
                    val side = if (backwards) -1 else 1
                    (slideInHorizontally(Motion.snappy()) { it * side } + fadeIn()) togetherWith (slideOutHorizontally(Motion.snappy()) { -it * side } + fadeOut())
                },
            ) { t ->
                Column(Modifier.fillMaxSize().padding(horizontal = 12.dp).graphicsLayer { translationX = shownDrag; alpha = 1 - (abs(shownDrag) / 600f).coerceAtMost(0.6f) }, Arrangement.Center) {
                    Text(t.shownTitle, style = Typo.rowTitle.copy(fontSize = 15.sp), color = Color.White, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(t.artistLine, style = Typo.rowSubtitle.copy(fontSize = 13.sp), color = Color.White.copy(alpha = 0.65f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Canvas(Modifier.padding(top = 6.dp).fillMaxWidth().height(3.dp)) {
                        val round = CornerRadius(size.height / 2)
                        drawRoundRect(Color.White.copy(alpha = 0.22f), cornerRadius = round)
                        drawRoundRect(tint.accent, size = Size(size.width * progress, size.height), cornerRadius = round)
                    }
                }
            }
            Box(Modifier.size(48.dp).pressable(scale = 0.85f) { haptic(); PlayerManager.togglePlayPause() }.clip(RoundedCornerShape(16.dp)).background(tint.accent), Alignment.Center) {
                if (s.buffering) CircularProgressIndicator(Modifier.size(22.dp), strokeWidth = 2.dp, color = tint.onAccent) else PlayPauseIcon(s.playing, 28.dp, tint.onAccent)
            }
            Box(Modifier.size(44.dp).pressable(enabled = PlayerManager.canNext, scale = 0.85f) { backwards = false; PlayerManager.next() }, Alignment.Center) {
                Icon(Icons.Rounded.FastForward, "Suivant", Modifier.size(28.dp), tint = if (PlayerManager.canNext) Color.White else Tone.tertiary)
            }
        }
    }
}

/** Les teintes tirées de la pochette, comme les couleurs dynamiques de Cider : fond de carte, accent clair et son contraire. */
class Tint(base: Color) {
    // La couleur ne vient que de la pochette, en sourdine ; le reste est blanc.
    val container = lerp(base, Color(0xFF1C1C1E), 0.55f)
    val accent = Color.White
    val onAccent = Color.Black
}

private enum class Panel { Cover, Lyrics, Queue }

/**
 * Lecteur plein écran (`FullPlayerView`) : fond vivant aux couleurs de la pochette, pochette immersive qui rétrécit en
 * vignette quand on passe aux paroles ou à la file, commandes qui s'effacent pendant les paroles ; glisser vers le bas le referme.
 */
@Composable
fun FullPlayer(
    onClose: () -> Unit, onOpenArtist: (Track) -> Unit, onOpenAlbum: (Track) -> Unit,
    onOpenMoments: () -> Unit = {}, onOpenDevices: () -> Unit = {}, onOpenCar: () -> Unit = {},
) {
    val s by PlayerManager.state.collectAsStateCompat()
    val track = s.current ?: run { LaunchedEffect(Unit) { onClose() }; return }
    val mesh = rememberMesh(track.coverUrl)
    val haptic = rememberHaptic()
    var panel by remember { mutableStateOf(Panel.Cover) }
    var showSound by remember { mutableStateOf(false) }
    var showSleep by remember { mutableStateOf(false) }
    var pulled by remember { mutableFloatStateOf(0f) }
    val shownPull by animateFloatAsState(pulled, if (pulled == 0f) Motion.smooth() else androidx.compose.animation.core.snap(), label = "pull")
    var activity by remember { mutableIntStateOf(0) }
    var scrubbing by remember { mutableStateOf(false) }
    var hidden by remember { mutableStateOf(false) }
    // Paroles : les commandes s'effacent après 4 secondes sans toucher, un toucher les ramène.
    LaunchedEffect(panel, activity, s.playing, scrubbing) {
        if (panel != Panel.Lyrics || !s.playing || scrubbing) { hidden = false; return@LaunchedEffect }
        delay(4000); hidden = true
    }
    BackHandler(panel != Panel.Cover) { panel = Panel.Cover }
    if (showSound) SoundDialog { showSound = false }
    if (showSleep) SleepDialog(s.sleep) { showSleep = false }
    // Y a-t-il un clip ? Demandé seulement quand le lecteur est ouvert ; tant qu'on ne sait pas, pas de bouton.
    var clip by remember { mutableStateOf<Track?>(null) }
    val hasClip by produceState(false, track.id) {
        value = false
        if (track.source !in clipSources) return@produceState
        repeat(3) { attempt ->
            delay(if (attempt == 0) 400 else 3_000)
            val info = try { SonaApi.clip(track) } catch (e: kotlinx.coroutines.CancellationException) { throw e } catch (_: Exception) { null }
            if (info != null) { value = info.available; return@produceState }
        }
    }

    val density = LocalDensity.current
    val top = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    val bottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    var controlsHeight by remember { mutableStateOf(300.dp) }
    val reserved by animateDpAsState(if (hidden) 0.dp else controlsHeight, Motion.smooth(), label = "reserved")

    Box(
        Modifier.fillMaxSize().offset { IntOffset(0, shownPull.toInt()) }
            .clip(RoundedCornerShape(if (shownPull > 0f) 38.dp else 0.dp))
            // La boîte avale les touchers : rien de l'écran dessous ne réagit à travers le lecteur.
            .pointerInput(Unit) { detectTapGestures { } }
            .pointerInput(Unit) { awaitPointerEventScope { while (true) { val e = awaitPointerEvent(PointerEventPass.Initial); if (e.changes.any { it.pressed && !it.previousPressed }) { if (hidden) hidden = false; activity++ } } } }
            .pointerInput(panel) {
                if (panel == Panel.Cover) detectVerticalDragGestures(
                    onDragEnd = { if (pulled > 260f) { haptic(); onClose() } else pulled = 0f }, onDragCancel = { pulled = 0f },
                ) { _, d -> pulled = (pulled + d).coerceAtLeast(0f) }
            },
    ) {
        LivingBackground(mesh, s.playing, track.bpm)
        SharedTransitionLayout(Modifier.fillMaxSize()) {
            AnimatedContent(panel, label = "panel", transitionSpec = { fadeIn(tween(260)) togetherWith fadeOut(tween(200)) }) { shown ->
                val art = Modifier.sharedBounds(
                    rememberSharedContentState("art"), this@AnimatedContent,
                    boundsTransform = { _, _ -> Motion.smooth() },
                    resizeMode = SharedTransitionScope.ResizeMode.ScaleToBounds(ContentScale.Crop),
                )
                Box(Modifier.fillMaxSize()) {
                    if (shown == Panel.Cover) CoverLayer(track, s.playing, art)
                    Column(Modifier.fillMaxSize().padding(top = top + 56.dp, bottom = bottom + reserved).padding(horizontal = 26.dp)) {
                        if (shown == Panel.Cover) {
                            Spacer(Modifier.weight(1f))
                            TitleRow(track, compact = false, Modifier.padding(bottom = 14.dp), onClose, onOpenArtist, hasClip) { haptic(); clip = track }
                        } else {
                            Row(Modifier.padding(top = 10.dp, bottom = 10.dp), verticalAlignment = Alignment.CenterVertically) {
                                Box(art.size(62.dp).shadow(10.dp, RoundedCornerShape(8.dp)).clip(RoundedCornerShape(8.dp)).clickable { panel = Panel.Cover }) {
                                    AsyncImage(track.coverUrl, "Revenir à la pochette", Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
                                }
                                TitleRow(track, compact = true, Modifier.padding(start = 14.dp), onClose, onOpenArtist, hasClip) { haptic(); clip = track }
                            }
                            Box(Modifier.weight(1f).animateEnterExit(slideInVertically(Motion.smooth()) { it / 5 } + fadeIn(), fadeOut(tween(120)))) {
                                if (shown == Panel.Lyrics) LyricsPage(track) else QueuePage()
                            }
                        }
                    }
                }
            }
        }
        Row(Modifier.fillMaxWidth().padding(top = top + 8.dp, start = 18.dp, end = 18.dp).height(44.dp), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.size(40.dp).pressable(scale = 0.85f, onClick = onClose), Alignment.Center) { Icon(Icons.Rounded.KeyboardArrowDown, "Fermer le lecteur", Modifier.size(30.dp), tint = Color.White) }
            Column(Modifier.weight(1f), horizontalAlignment = Alignment.CenterHorizontally) {
                Box(Modifier.size(38.dp, 5.dp).background(Color.White.copy(alpha = 0.35f), CircleShape))
                s.sleep?.let { SleepBadge(it) }
                MixBadge()
            }
            TrackMenu(
                track, onArtist = { onClose(); onOpenArtist(it) }, onAlbum = { onClose(); onOpenAlbum(it) },
                extras = listOf(
                    MenuExtra(Icons.Rounded.Tune, "Son : AutoMix et mode chant") { showSound = true },
                    MenuExtra(Icons.Rounded.Bedtime, if (s.sleep == null) "Minuteur de sommeil" else "Minuteur activé") { showSleep = true },
                    MenuExtra(Icons.Rounded.AddReaction, "Réagir à ce moment") { onClose(); onOpenMoments() },
                    MenuExtra(Icons.Rounded.DirectionsCar, "Mode voiture") { onClose(); onOpenCar() },
                ),
            ) { open -> CircleButton(Icons.Rounded.MoreHoriz, "Plus d'options", open, size = 40.dp) }
        }
        AnimatedVisibility(
            !hidden, Modifier.align(Alignment.BottomCenter),
            enter = slideInVertically(Motion.smooth()) { it } + fadeIn(), exit = slideOutVertically(tween(500)) { it } + fadeOut(tween(400)),
        ) {
            Column(Modifier.fillMaxWidth().onSizeChanged { controlsHeight = with(density) { it.height.toDp() } - bottom }.padding(horizontal = 26.dp).padding(bottom = bottom + 8.dp)) {
                SeekBar { scrubbing = it; if (!it) activity++ }
                s.error?.let { Text(it, style = Typo.rowSubtitle, color = Tone.danger, textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth().padding(top = 6.dp)) }
                Row(Modifier.fillMaxWidth().padding(vertical = 14.dp), Arrangement.SpaceEvenly, Alignment.CenterVertically) {
                    Skip(Icons.Rounded.FastRewind, "Précédent", -1, PlayerManager::previous)
                    Box(Modifier.size(84.dp).pressable(scale = 0.82f) { haptic(); PlayerManager.togglePlayPause() }, Alignment.Center) {
                        if (s.buffering) CircularProgressIndicator(Modifier.size(40.dp), strokeWidth = 3.dp, color = Color.White) else PlayPauseIcon(s.playing, 68.dp)
                    }
                    Skip(Icons.Rounded.FastForward, "Suivant", 1, PlayerManager::next)
                }
                VolumeBar()
                Row(Modifier.fillMaxWidth().padding(horizontal = 30.dp).padding(top = 14.dp), Arrangement.SpaceBetween) {
                    PanelButton(Icons.Rounded.Lyrics, "Paroles", panel == Panel.Lyrics) { haptic(); panel = if (panel == Panel.Lyrics) Panel.Cover else Panel.Lyrics }
                    PanelButton(Icons.Rounded.Devices, "Appareils", false) { onClose(); onOpenDevices() }
                    PanelButton(Icons.AutoMirrored.Rounded.QueueMusic, "File d'attente", panel == Panel.Queue) { haptic(); panel = if (panel == Panel.Queue) Panel.Cover else Panel.Queue }
                }
            }
        }
    }
    // Par-dessus le lecteur, hors de la boîte qui suit le doigt : glisser sur le clip ne ferme pas le lecteur.
    AnimatedVisibility(clip != null, enter = fadeIn(tween(220)), exit = fadeOut(tween(220))) {
        val shown = remember { clip }
        if (shown != null) ClipScreen(shown) { clip = null }
    }
}

private val clipSources = setOf("deezer", "apple", "spotify", "youtube", "soundcloud")

/** La pochette immersive ; glisser à l'horizontale change de titre. */
@Composable
private fun CoverLayer(track: Track, playing: Boolean, modifier: Modifier) {
    var drag by remember { mutableFloatStateOf(0f) }
    val shown by animateFloatAsState(drag, if (drag == 0f) Motion.smooth() else androidx.compose.animation.core.snap(), label = "coverDrag")
    val haptic = rememberHaptic()
    ImmersiveArtwork(
        track.coverUrl, playing, track.bpm,
        modifier.pointerInput(Unit) {
            detectHorizontalDragGestures(
                onDragEnd = { if (drag < -160f) { haptic(); PlayerManager.next() } else if (drag > 160f) { haptic(); PlayerManager.previousTrack() }; drag = 0f },
                onDragCancel = { drag = 0f },
            ) { _, d -> drag += d }
        }.graphicsLayer { translationX = shown * 0.35f; alpha = 1 - (abs(shown) / 1400f).coerceAtMost(0.5f) },
    )
}

@Composable
private fun TitleRow(track: Track, compact: Boolean, modifier: Modifier, onClose: () -> Unit, onOpenArtist: (Track) -> Unit, hasClip: Boolean, onClip: () -> Unit) {
    val scope = rememberCoroutineScope()
    val likes by Likes.ids.collectAsStateCompat()
    val liked = track.id in likes
    val haptic = rememberHaptic()
    val bounce = remember { Animatable(1f) }
    LaunchedEffect(track.id) { Likes.refresh() }
    Row(modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        AnimatedContent(track, Modifier.weight(1f), contentKey = { it.id }, label = "title", transitionSpec = { fadeIn(tween(350)) togetherWith fadeOut(tween(200)) }) { t ->
            Column {
                // Un nom trop long défile, au lieu d'être coupé.
                Text(t.shownTitle, style = Typo.title.copy(fontSize = if (compact) 17.sp else 23.sp), color = Color.White, maxLines = 1, modifier = Modifier.basicMarquee(iterations = Int.MAX_VALUE, initialDelayMillis = 2_500, repeatDelayMillis = 2_500))
                Text(
                    t.artistLine, style = Typo.body.copy(fontSize = if (compact) 15.sp else 19.sp), color = Tone.secondary, maxLines = 1, overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.clickable(enabled = t.artistSourceId != null) { onClose(); onOpenArtist(t) },
                )
            }
        }
        AnimatedVisibility(hasClip, enter = scaleIn(Motion.bouncy(), 0.4f) + fadeIn(), exit = scaleOut(tween(150), 0.6f) + fadeOut(tween(150))) {
            Box(Modifier.padding(start = 10.dp).size(40.dp).pressable(scale = 0.8f, onClick = onClip), Alignment.Center) {
                Icon(Icons.Rounded.SmartDisplay, "Voir le clip", Modifier.size(if (compact) 23.dp else 28.dp), tint = Color.White)
            }
        }
        Box(
            Modifier.padding(start = 8.dp).size(40.dp).pressable(scale = 0.8f) {
                haptic(); Likes.toggle(track)
                scope.launch { bounce.snapTo(0.6f); bounce.animateTo(1f, androidx.compose.animation.core.spring(0.35f, 500f)) }
            },
            Alignment.Center,
        ) {
            Icon(
                if (liked) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder, if (liked) "Retirer de la bibliothèque" else "Ajouter à la bibliothèque",
                Modifier.size(if (compact) 23.dp else 28.dp).graphicsLayer { scaleX = bounce.value; scaleY = bounce.value }, tint = Color.White,
            )
        }
    }
}

/** Précédent / suivant : gros symboles nus qui sautent dans le sens du titre à chaque appui. */
@Composable
private fun Skip(icon: ImageVector, label: String, direction: Int, onClick: () -> Unit) {
    val scope = rememberCoroutineScope()
    val haptic = rememberHaptic()
    val kick = remember { Animatable(0f) }
    Box(Modifier.size(84.dp).pressable(scale = 0.8f) { haptic(); onClick(); scope.launch { kick.snapTo(1f); kick.animateTo(0f, androidx.compose.animation.core.spring(0.4f, 450f)) } }, Alignment.Center) {
        Icon(icon, label, Modifier.size(48.dp).graphicsLayer { translationX = direction * kick.value * 10.dp.toPx(); val k = 1 - 0.15f * kick.value; scaleX = k; scaleY = k }, tint = Color.White)
    }
}

@Composable
private fun PanelButton(icon: ImageVector, label: String, on: Boolean, onClick: () -> Unit) {
    val back by animateColorAsState(if (on) Color.White else Color.Transparent, label = "panelBack")
    Box(Modifier.size(48.dp, 40.dp).pressable(scale = 0.85f, onClick = onClick).clip(RoundedCornerShape(10.dp)).background(back), Alignment.Center) {
        Icon(icon, if (on) "$label, affiché" else label, Modifier.size(23.dp), tint = if (on) Color.Black else Tone.secondary)
    }
}

/** Barre sans poignée, fine au repos, qui s'épaissit, s'allume et s'élargit sous le doigt. */
@Composable
internal fun Bar(fraction: Float, description: String, onDrag: (Float?) -> Unit, onRelease: (Float) -> Unit, modifier: Modifier = Modifier) {
    var drag by remember { mutableStateOf<Float?>(null) }
    val release by rememberUpdatedState(onRelease)
    val move by rememberUpdatedState(onDrag)
    val haptic = rememberHaptic()
    val dragging = drag != null
    val thickness by animateFloatAsState(if (dragging) 12f else 6f, Motion.snappy(), label = "thickness")
    val stretch by animateFloatAsState(if (dragging) 1.03f else 1f, Motion.snappy(), label = "stretch")
    val shown = drag ?: fraction
    Canvas(
        modifier.height(24.dp).graphicsLayer { scaleX = stretch }
            .semantics { contentDescription = description; progressBarRangeInfo = ProgressBarRangeInfo(shown, 0f..1f); setProgress { release(it); true } }
            .pointerInput(Unit) { detectTapGestures { release((it.x / size.width).coerceIn(0f, 1f)) } }
            .pointerInput(Unit) {
                detectHorizontalDragGestures(
                    onDragStart = { haptic(); drag = (it.x / size.width).coerceIn(0f, 1f); move(drag) },
                    onDragEnd = { drag?.let(release); drag = null; move(null) },
                    onDragCancel = { drag = null; move(null) },
                ) { change, _ -> drag = (change.position.x / size.width).coerceIn(0f, 1f); move(drag) }
            },
    ) {
        val h = thickness.dp.toPx()
        val top = Offset(0f, (size.height - h) / 2)
        val round = CornerRadius(h / 2)
        drawRoundRect(Color.White.copy(alpha = 0.2f), top, Size(size.width, h), round)
        if (shown > 0f) drawRoundRect(Color.White.copy(alpha = if (dragging) 1f else 0.75f), top, Size((size.width * shown).coerceAtLeast(h), h), round)
    }
}

@Composable
private fun SeekBar(onScrub: (Boolean) -> Unit) {
    val s by PlayerManager.state.collectAsStateCompat()
    val pos = positionMs()
    var drag by remember { mutableStateOf<Float?>(null) }
    val duration = s.durationMs.coerceAtLeast(1)
    val total by rememberUpdatedState(duration)
    val fraction = (pos.toFloat() / duration).coerceIn(0f, 1f)
    val shown = ((drag ?: fraction) * duration).toLong()
    val color by animateColorAsState(if (drag != null) Color.White else Tone.tertiary, label = "digits")
    Column {
        Bar(fraction, "Position dans le titre", { if ((it == null) != (drag == null)) onScrub(it != null); drag = it }, { PlayerManager.seekTo((it * total).toLong()) }, Modifier.fillMaxWidth())
        Row(Modifier.fillMaxWidth().padding(top = 2.dp)) {
            val digits = Typo.caption.copy(fontFeatureSettings = "tnum")
            Text(fmt(shown), style = digits, color = color)
            Spacer(Modifier.weight(1f))
            Text("-" + fmt((duration - shown).coerceAtLeast(0)), style = digits, color = color)
        }
    }
}

/** Volume du téléphone, sous les commandes comme sur iPhone. */
@Composable
private fun VolumeBar() {
    val context = LocalContext.current
    val audio = remember { context.getSystemService(android.content.Context.AUDIO_SERVICE) as AudioManager }
    val max = remember { audio.getStreamMaxVolume(AudioManager.STREAM_MUSIC).coerceAtLeast(1) }
    var level by remember { mutableFloatStateOf(audio.getStreamVolume(AudioManager.STREAM_MUSIC).toFloat() / max) }
    var held by remember { mutableStateOf(false) }
    // Les boutons du téléphone bougent aussi la barre.
    LaunchedEffect(Unit) { while (true) { delay(300); if (!held) level = audio.getStreamVolume(AudioManager.STREAM_MUSIC).toFloat() / max } }
    fun set(v: Float) { level = v; runCatching { audio.setStreamVolume(AudioManager.STREAM_MUSIC, Math.round(v * max), 0) } }
    Row(verticalAlignment = Alignment.CenterVertically) {
        Icon(Icons.AutoMirrored.Rounded.VolumeMute, null, Modifier.size(16.dp), tint = Tone.tertiary)
        Bar(level, "Volume", { held = it != null; it?.let(::set) }, ::set, Modifier.weight(1f).padding(horizontal = 12.dp))
        Icon(Icons.AutoMirrored.Rounded.VolumeUp, null, Modifier.size(18.dp), tint = Tone.tertiary)
    }
}

private fun fmt(ms: Long): String { val s = ms / 1000; return "%d:%02d".format(s / 60, s % 60) }

/** Le temps d'une transition AutoMix : sa façon, en petit. */
@Composable
private fun MixBadge() {
    val plan by MixEngine.playing.collectAsStateCompat()
    // Garde le dernier nom pendant que la pastille s'efface.
    var label by remember { mutableStateOf("") }
    plan?.let { label = it.label }
    AnimatedVisibility(plan != null, enter = scaleIn(Motion.smooth()) + fadeIn(), exit = scaleOut(tween(300)) + fadeOut(tween(300))) {
        Text(
            label, style = Typo.caption, color = Color.White, maxLines = 1,
            modifier = Modifier.padding(top = 4.dp).background(Color.White.copy(alpha = 0.15f), CircleShape).padding(horizontal = 10.dp, vertical = 3.dp)
                .semantics { contentDescription = "AutoMix, $label" },
        )
    }
}

@Composable
private fun SleepBadge(timer: SleepTimer) {
    val now by produceState(System.currentTimeMillis()) { while (true) { delay(1000); value = System.currentTimeMillis() } }
    Row(Modifier.padding(top = 6.dp), verticalAlignment = Alignment.CenterVertically) {
        Icon(Icons.Rounded.Bedtime, null, Modifier.size(13.dp), tint = Tone.secondary)
        Text(timer.endsAtMillis?.let { fmt((it - now).coerceAtLeast(0)) } ?: "Fin du titre", style = Typo.caption.copy(fontFeatureSettings = "tnum"), color = Tone.secondary, modifier = Modifier.padding(start = 4.dp))
    }
}

@Composable
private fun SleepDialog(active: SleepTimer?, onDismiss: () -> Unit) {
    AlertDialog(
        onDismissRequest = onDismiss, containerColor = Color(0xFF1C1C1E), title = { Text("Minuteur de sommeil", color = Color.White) },
        text = {
            Column {
                @Composable fun item(label: String, timer: SleepTimer?) = Text(label, style = Typo.body, color = Color.White, modifier = Modifier.fillMaxWidth().clickable { PlayerManager.setSleepTimer(timer); onDismiss() }.padding(vertical = 12.dp))
                listOf(15, 30, 45, 60).forEach { m -> item("$m minutes", SleepTimer(System.currentTimeMillis() + m * 60_000L, false)) }
                item("À la fin du titre", SleepTimer(null, true))
                if (active != null) item("Désactiver", null)
            }
        },
        confirmButton = { TextButton(onDismiss) { Text("Fermer") } },
    )
}

/** File d'attente : les bascules en pastilles, l'historique au-dessus (hors de vue à l'ouverture), puis la suite. */
@Composable
private fun QueuePage() {
    val s by PlayerManager.state.collectAsStateCompat()
    val haptic = rememberHaptic()
    val start = s.index.coerceAtLeast(0)
    val listState = rememberLazyListState(start)
    var fade by remember { mutableIntStateOf(PlayerManager.fadeSeconds) }
    val mix by MixEngine.on.collectAsStateCompat()
    LaunchedEffect(s.current?.id) { listState.animateScrollToItem(s.index.coerceAtLeast(0)) }
    Column(Modifier.fillMaxSize()) {
        Row(Modifier.fillMaxWidth().padding(vertical = 6.dp), Arrangement.spacedBy(10.dp)) {
            QueueToggle(Icons.Rounded.Shuffle, "Aléatoire", s.shuffle, Modifier.weight(1f)) { haptic(); PlayerManager.toggleShuffle() }
            QueueToggle(if (s.repeat == Player.REPEAT_MODE_ONE) Icons.Rounded.RepeatOne else Icons.Rounded.Repeat, "Répéter", s.repeat != Player.REPEAT_MODE_OFF, Modifier.weight(1f)) { haptic(); PlayerManager.cycleRepeat() }
            if (MixEngine.available) QueueToggle(Icons.Rounded.Waves, "AutoMix", mix, Modifier.weight(1f)) { haptic(); MixEngine.setOn(!mix) }
            else QueueToggle(Icons.Rounded.Waves, "Fondu enchaîné", fade > 0, Modifier.weight(1f)) { haptic(); fade = if (fade > 0) 0 else 6; PlayerManager.fadeSeconds = fade }
        }
        LazyColumn(Modifier.weight(1f).fillMaxWidth().fadingEdges(), state = listState) {
            itemsIndexed(s.queue, key = { _, t -> t.id }) { i, t ->
                val past = i < s.index
                val current = i == s.index
                Column(Modifier.animateItem(placementSpec = androidx.compose.animation.core.spring(0.9f, 130f))) {
                    if (current) {
                        Text("Poursuivre la lecture", style = Typo.headline, color = Color.White, modifier = Modifier.padding(top = 14.dp))
                        s.contextName?.let { Text("De $it", style = Typo.rowSubtitle, color = Tone.secondary) }
                    }
                    if (i == 0 && s.index > 0) Text("Historique", style = Typo.headline, color = Color.White, modifier = Modifier.padding(top = 8.dp))
                    Row(Modifier.fillMaxWidth().alpha(if (past) 0.6f else 1f).pressable(scale = 0.98f) { PlayerManager.skipTo(i) }.padding(vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                        Artwork(t.coverUrl, 44.dp, corner = 6.dp)
                        Column(Modifier.weight(1f).padding(horizontal = 12.dp)) {
                            Text(t.shownTitle, style = Typo.rowTitle.copy(fontWeight = if (current) FontWeight.Bold else FontWeight.Medium), color = Color.White, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            Text(t.artistLine, style = Typo.rowSubtitle, color = Tone.secondary, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                        if (current) EqualizerBars(s.playing, Modifier.padding(end = 12.dp).size(16.dp))
                        if (i > s.index) {
                            IconButton({ PlayerManager.move(i, i - 1) }) { Icon(Icons.Rounded.KeyboardArrowUp, "Monter", tint = Tone.tertiary) }
                            IconButton({ PlayerManager.removeAt(i) }) { Icon(Icons.Rounded.Close, "Retirer de la file", tint = Tone.tertiary) }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun QueueToggle(icon: ImageVector, label: String, on: Boolean, modifier: Modifier, onClick: () -> Unit) {
    val back by animateColorAsState(if (on) Color.White else Color.White.copy(alpha = 0.12f), label = "queueToggle")
    Box(modifier.height(38.dp).pressable(scale = 0.9f, onClick = onClick).clip(CircleShape).background(back), Alignment.Center) {
        Icon(icon, if (on) "$label, activé" else label, Modifier.size(20.dp), tint = if (on) Color.Black else Color.White)
    }
}
