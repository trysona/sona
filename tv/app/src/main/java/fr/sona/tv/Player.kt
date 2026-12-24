package fr.sona.tv

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.togetherWith
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Bedtime
import androidx.compose.material.icons.filled.Cast
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.PlaylistAdd
import androidx.compose.material.icons.rounded.SmartDisplay
import androidx.compose.material3.Icon
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.layout.layout
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import kotlinx.coroutines.delay
import kotlin.math.roundToInt

private enum class Pane(val label: String) { None(""), Lyrics("Paroles"), Queue("À suivre") }

/** Le volet choisi est gardé d'une ouverture à l'autre. */
private var lastPane = Pane.Lyrics

/** Sans un appui pendant ce temps, les commandes s'effacent et la musique prend tout l'écran. */
private const val IDLE_MS = 8_000L

private val NAV_KEYS = setOf(
    Key.DirectionUp, Key.DirectionDown, Key.DirectionLeft, Key.DirectionRight, Key.DirectionCenter, Key.Enter, Key.NumPadEnter,
)

/** La touche qui a réveillé les commandes : son relâchement ne doit rien activer. */
private class Held(var key: Key? = null)

/**
 * Le lecteur plein écran, immersif : la pochette en fond, les paroles mot par mot ou la pochette en grand. À la
 * télécommande : le focus arrive sur lecture/pause, « haut » mène à la barre (gauche/droite = ±10 s), « Retour »
 * referme. Au repos, les commandes s'effacent ; la première flèche (ou OK) les fait revenir sans rien changer.
 */
@Composable
fun PlayerScreen() {
    val look = LocalLook.current
    val queue by Hub.queue.collectAsState()
    val index by Hub.index.collectAsState()
    val queueName by Hub.queueName.collectAsState()
    val coverColor by Hub.coverColor.collectAsState()
    val sleepEnd by Hub.sleepEndsAt.collectAsState()
    val liked by Hub.liked.collectAsState()
    val playing by Hub.playing.collectAsState()
    val lyrics by Hub.lyrics.collectAsState()
    val track = queue.getOrNull(index)
    var pane by remember { mutableStateOf(lastPane) }
    var focusQueue by remember { mutableStateOf(false) }
    var devices by remember { mutableStateOf(false) }
    var sleep by remember { mutableStateOf(false) }
    val clip by Hub.clip.collectAsState()
    var watching by remember { mutableStateOf(false) }
    var controls by remember { mutableStateOf(true) }
    var presses by remember { mutableIntStateOf(0) }
    val held = remember { Held() }

    fun toggle(p: Pane) {
        pane = if (pane == p) Pane.None else p
        lastPane = pane
        focusQueue = pane == Pane.Queue
    }

    // Les commandes restent quand on en a besoin : en pause, dans la file, une fenêtre ouverte, ou quand les
    // paroles sans minutage se font défiler à la main.
    val scrollingLyrics = pane == Pane.Lyrics && lyrics?.let { !it.synced && it.lines.isNotEmpty() } == true
    val stay = !playing || pane == Pane.Queue || devices || sleep || watching || scrollingLyrics
    LaunchedEffect(presses, stay, pane) {
        controls = true
        if (!stay) {
            delay(IDLE_MS)
            controls = false
        }
    }
    val shown by animateFloatAsState(if (controls) 1f else 0f, tween(500), label = "controls")

    val tint by animateColorAsState(coverColor?.let { Color(it) } ?: Color(0xFF1C1C24), tween(800), label = "tint")
    Box(
        Modifier
            .fillMaxSize()
            .onPreviewKeyEvent { e ->
                if (watching) return@onPreviewKeyEvent false // le clip gère ses touches
                if (e.type == KeyEventType.KeyUp) {
                    if (e.key != held.key) return@onPreviewKeyEvent false
                    held.key = null
                    return@onPreviewKeyEvent true
                }
                if (e.key !in NAV_KEYS) return@onPreviewKeyEvent false
                presses++
                if (controls) return@onPreviewKeyEvent false
                held.key = e.key
                controls = true
                true
            }
            // La télécommande reste dans le lecteur tant qu'il est ouvert.
            .focusProperties { exit = { if (Nav.playerOpen.value) FocusRequester.Cancel else FocusRequester.Default } }
            .focusGroup(),
    ) {
        Backdrop(track?.coverUrl, tint, Modifier.fillMaxSize())
        if (track == null) {
            EmptyState("Rien en lecture", "Retour pour choisir une musique.")
            return@Box
        }
        Column(Modifier.fillMaxSize().padding(start = 48.dp, end = 48.dp, top = 26.dp, bottom = 22.dp)) {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(24.dp)) {
                SonaText(
                    if (queueName.isNotBlank()) "EN LECTURE · ${queueName.uppercase()}" else "EN LECTURE",
                    12.sp, FontWeight.Bold, tone = 1, maxLines = 1, modifier = Modifier.weight(1f),
                )
                queue.getOrNull(index + 1)?.let {
                    SonaText("Ensuite : ${it.title} — ${it.artistLine}", 12.sp, tone = 2, maxLines = 1, modifier = Modifier.weight(1f), align = TextAlign.End)
                }
            }
            BoxWithConstraints(Modifier.weight(1f).fillMaxWidth().padding(vertical = 10.dp)) {
                if (pane == Pane.None) {
                    val art = (maxHeight - 100.dp).coerceIn(140.dp, 340.dp)
                    Column(Modifier.fillMaxSize(), verticalArrangement = Arrangement.Center, horizontalAlignment = Alignment.CenterHorizontally) {
                        BigCover(track.coverUrl, art)
                        Spacer(Modifier.height(20.dp))
                        SonaText(track.title, 32.sp, FontWeight.ExtraBold, maxLines = 1, title = true, align = TextAlign.Center)
                        SonaText(listOfNotNull(track.artistLine, track.album).joinToString(" · "), 18.sp, tone = 1, maxLines = 1, align = TextAlign.Center)
                    }
                } else {
                    val art = (maxHeight - 110.dp).coerceIn(130.dp, 280.dp)
                    Row(Modifier.fillMaxSize(), horizontalArrangement = Arrangement.spacedBy(44.dp)) {
                        Column(Modifier.width(art).fillMaxHeight(), verticalArrangement = Arrangement.Center) {
                            BigCover(track.coverUrl, art)
                            Spacer(Modifier.height(18.dp))
                            SonaText(track.title, 23.sp, FontWeight.ExtraBold, maxLines = 2, title = true)
                            SonaText(track.artistLine, 16.sp, tone = 1, maxLines = 1)
                        }
                        Box(Modifier.weight(1f).fillMaxHeight()) {
                            if (pane == Pane.Lyrics) LyricsView(Modifier.fillMaxSize(), 36.sp)
                            else QueuePane(focusQueue)
                        }
                    }
                }
            }
            // Les commandes se replient sans disparaître de l'écran : le focus reste en place.
            Column(Modifier.fillMaxWidth().collapse { shown }, verticalArrangement = Arrangement.spacedBy(6.dp)) {
                TvSeekBar()
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                    Row(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Chip(Pane.Lyrics.label, pane == Pane.Lyrics, { toggle(Pane.Lyrics) })
                        Chip(Pane.Queue.label, pane == Pane.Queue, { toggle(Pane.Queue) })
                    }
                    // Le clip refermé, le focus revient ici.
                    TransportControls(playFocus = if (watching) Modifier else Modifier.autoFocus())
                    Row(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.End)) {
                        val like = liked.contains(Hub.likeKey(track))
                        val beat by animateFloatAsState(if (like) 1f else 0.86f, spring(dampingRatio = 0.35f, stiffness = 500f), label = "like")
                        TvIconButton(
                            if (like) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                            if (like) "Retirer des titres aimés" else "Ajouter aux titres aimés",
                            { Hub.toggleLike(track) }, size = 44.dp, iconSize = 24.dp * beat, tint = if (like) look.accent else look.secondary,
                        )
                        // Seulement quand le titre a un clip.
                        AnimatedVisibility(clip != null, enter = scaleIn(spring(dampingRatio = 0.6f)) + fadeIn(), exit = fadeOut()) {
                            TvIconButton(Icons.Rounded.SmartDisplay, "Voir le clip", { watching = true }, size = 44.dp, iconSize = 24.dp, tint = look.secondary)
                        }
                        TvIconButton(Icons.Rounded.PlaylistAdd, "Ajouter à une playlist", { Hub.playlistFor.value = track }, size = 44.dp, iconSize = 24.dp, tint = look.secondary)
                        TvIconButton(Icons.Filled.Cast, "Écouter sur un autre appareil", { devices = true }, size = 44.dp, iconSize = 24.dp, tint = look.secondary)
                        TvIconButton(Icons.Filled.Bedtime, "Minuteur de sommeil", { sleep = true }, size = 44.dp, iconSize = 24.dp, tint = if (sleepEnd != null) look.accent else look.secondary)
                    }
                }
            }
        }
        // Commandes effacées : il reste un fil de progression tout en bas.
        if (shown < 1f) ProgressThread(Modifier.align(Alignment.BottomCenter).graphicsLayer { alpha = 1f - shown })
        if (watching) ClipScreen(track) { watching = false }
    }
    if (devices) DevicePicker { devices = false }
    if (sleep) SleepDialog { sleep = false }
}

@Composable
private fun BigCover(url: String?, side: Dp) {
    val playing by Hub.playing.collectAsState()
    // Comme dans Musique : la pochette respire, un peu plus petite en pause.
    val scale by animateFloatAsState(if (playing) 1f else 0.92f, spring(dampingRatio = 0.65f, stiffness = 220f), label = "cover")
    AnimatedContent(
        url,
        Modifier.size(side).graphicsLayer { scaleX = scale; scaleY = scale },
        transitionSpec = { (fadeIn(tween(420)) + scaleIn(tween(420), 0.9f)) togetherWith fadeOut(tween(300)) },
        label = "art",
    ) { shown -> Cover(shown, Modifier.size(side).shadow(28.dp, RoundedCornerShape(LocalLook.current.corner))) }
}

@Composable
private fun ProgressThread(modifier: Modifier) {
    val look = LocalLook.current
    val position by Hub.positionMs.collectAsState()
    val duration by Hub.durationMs.collectAsState()
    val done = if (duration > 0) (position.toFloat() / duration).coerceIn(0f, 1f) else 0f
    Box(modifier.fillMaxWidth().height(4.dp).background(look.primary.copy(alpha = 0.16f))) {
        Box(Modifier.fillMaxWidth(done).height(4.dp).background(look.accent.copy(alpha = 0.85f)))
    }
}

/** Réduit la hauteur et estompe, selon `fraction` (1 : entier). */
private fun Modifier.collapse(fraction: () -> Float) = layout { measurable, constraints ->
    val placeable = measurable.measure(constraints)
    val f = fraction()
    layout(placeable.width, (placeable.height * f).roundToInt()) {
        placeable.placeWithLayer(0, 0) { alpha = f }
    }
}

@Composable
private fun QueuePane(takeFocus: Boolean) {
    val queue by Hub.queue.collectAsState()
    val index by Hub.index.collectAsState()
    val state = rememberLazyListState()
    // Le titre en cours est à l'écran à l'ouverture, et reçoit le focus quand on vient de demander la file.
    LaunchedEffect(Unit) { state.scrollToItem((index - 1).coerceAtLeast(0)) }
    val start = remember { index }
    LazyColumn(Modifier.fillMaxSize(), state = state, contentPadding = PaddingValues(vertical = 8.dp, horizontal = 6.dp)) {
        itemsIndexed(queue) { i, t ->
            TrackItem(t, { Hub.jumpTo(i) }, if (takeFocus && i == start) Modifier.autoFocus() else Modifier, current = i == index)
        }
    }
}

// ── Fenêtres : écouter sur un autre appareil, minuteur de sommeil ────────────────────────

@Composable
fun DevicePicker(onDismiss: () -> Unit) {
    val look = LocalLook.current
    val devices by Hub.devices.collectAsState()
    val active by Hub.activeDeviceId.collectAsState()
    val me = Hub.settings.deviceId
    Dialog(onDismissRequest = onDismiss, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Column(
            Modifier.width(620.dp).background(look.background, RoundedCornerShape(26.dp)).glass(26.dp, strong = true).padding(24.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            SonaText("Écouter sur", 26.sp, FontWeight.Bold, title = true)
            SonaText("Sona Connect : la musique passe d'un appareil à l'autre.", 16.sp, tone = 1)
            Spacer(Modifier.height(6.dp))
            if (devices.isEmpty()) SonaText("Aucun appareil connecté pour l'instant.", 17.sp, tone = 2)
            devices.forEachIndexed { i, d ->
                Row(
                    Modifier
                        .then(if (i == 0) Modifier.autoFocus() else Modifier)
                        .fillMaxWidth()
                        .pressable(RoundedCornerShape(look.corner), focusScale = 1.02f) {
                            Hub.remote(if (d.isMe) me else d.id, "transfer")
                            onDismiss()
                        }
                        .clip(RoundedCornerShape(look.corner))
                        .padding(12.dp),
                    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp),
                ) {
                    Icon(kindIcon(d.kind), null, tint = if (d.id == active) look.accent else look.secondary, modifier = Modifier.size(30.dp))
                    Column(Modifier.weight(1f)) {
                        SonaText(if (d.isMe) "${d.name} (cette TV)" else d.name, 19.sp, FontWeight.SemiBold, maxLines = 1)
                        SonaText(if (d.id == active) "En lecture" else "Disponible", 15.sp, tone = if (d.id == active) 3 else 2)
                    }
                }
            }
            Spacer(Modifier.height(4.dp))
            PillButton("Fermer", onDismiss, Modifier.fillMaxWidth().then(if (devices.isEmpty()) Modifier.autoFocus() else Modifier), primary = false)
        }
    }
}

@Composable
fun SleepDialog(onDismiss: () -> Unit) {
    val look = LocalLook.current
    val end by Hub.sleepEndsAt.collectAsState()
    Dialog(onDismissRequest = onDismiss, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Column(
            Modifier.width(520.dp).background(look.background, RoundedCornerShape(26.dp)).glass(26.dp, strong = true).padding(24.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            SonaText("Minuteur de sommeil", 26.sp, FontWeight.Bold, title = true)
            SonaText("La musique s'arrête en fondu à l'heure choisie.", 16.sp, tone = 1)
            Spacer(Modifier.height(4.dp))
            listOf(15, 30, 45, 60, 90).forEachIndexed { i, m ->
                PillButton(
                    "$m minutes", { Hub.setSleepTimer(m); onDismiss() },
                    Modifier.fillMaxWidth().then(if (i == 0) Modifier.autoFocus() else Modifier), primary = false,
                )
            }
            if (end != null) {
                PillButton("Annuler le minuteur", { Hub.setSleepTimer(null); onDismiss() }, Modifier.fillMaxWidth())
            }
        }
    }
}
