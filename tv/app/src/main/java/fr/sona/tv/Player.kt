package fr.sona.tv

import androidx.compose.animation.animateColorAsState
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
import androidx.compose.material3.Icon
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
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties

private enum class Pane(val label: String) { None(""), Lyrics("Paroles"), Queue("À suivre") }

/** Le volet choisi est gardé d'une ouverture à l'autre. */
private var lastPane = Pane.Lyrics

/**
 * Le lecteur plein écran : pochette, titre, paroles ou file d'attente. À la télécommande : le focus arrive sur
 * lecture/pause, « haut » mène à la barre (gauche/droite = ±10 s), « Retour » referme.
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
    val track = queue.getOrNull(index)
    var pane by remember { mutableStateOf(lastPane) }
    var focusQueue by remember { mutableStateOf(false) }
    var devices by remember { mutableStateOf(false) }
    var sleep by remember { mutableStateOf(false) }

    fun toggle(p: Pane) {
        pane = if (pane == p) Pane.None else p
        lastPane = pane
        focusQueue = pane == Pane.Queue
    }

    // Le fond prend la couleur de la pochette (Sona), l'or d'Archive, ou le coucher de soleil de Vice City.
    val tint by animateColorAsState(coverColor?.let { Color(it) } ?: Color(0xFF1C1C24), tween(800), label = "tint")
    val backdrop: Brush = when (look.id) {
        ThemeId.Gta -> look.backgroundBrush ?: Brush.verticalGradient(listOf(look.background, look.background))
        ThemeId.Archive -> Brush.verticalGradient(listOf(tint.copy(alpha = 0.40f), look.background))
        ThemeId.Sona -> Brush.verticalGradient(listOf(tint, Color.Black))
    }
    Box(
        Modifier
            .fillMaxSize()
            .background(look.background)
            .background(backdrop)
            // La télécommande reste dans le lecteur tant qu'il est ouvert.
            .focusProperties { exit = { if (Nav.playerOpen.value) FocusRequester.Cancel else FocusRequester.Default } }
            .focusGroup(),
    ) {
        if (track == null) {
            EmptyState("Rien en lecture", "Retour pour choisir une musique.")
            return@Box
        }
        Column(Modifier.fillMaxSize().padding(horizontal = 48.dp, vertical = 24.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(24.dp)) {
                SonaText(
                    if (queueName.isNotBlank()) "EN LECTURE · ${queueName.uppercase()}" else "EN LECTURE",
                    12.sp, FontWeight.Bold, tone = 1, maxLines = 1, modifier = Modifier.weight(1f),
                )
                queue.getOrNull(index + 1)?.let {
                    SonaText("Ensuite : ${it.title} — ${it.artist}", 12.sp, tone = 2, maxLines = 1, modifier = Modifier.weight(1f), align = TextAlign.End)
                }
            }
            BoxWithConstraints(Modifier.weight(1f).fillMaxWidth()) {
                if (pane == Pane.None) {
                    val cover = (maxHeight - 16.dp).coerceIn(150.dp, 320.dp)
                    Row(Modifier.fillMaxSize(), horizontalArrangement = Arrangement.spacedBy(36.dp), verticalAlignment = Alignment.CenterVertically) {
                        Cover(track.coverUrl, Modifier.size(cover))
                        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                            SonaText(track.title, 40.sp, FontWeight.ExtraBold, maxLines = 3, title = true)
                            SonaText(track.artist, 22.sp, tone = 1, maxLines = 2)
                            track.album?.let { SonaText(it, 16.sp, tone = 2, maxLines = 1) }
                        }
                    }
                } else {
                    val cover = (maxHeight - 96.dp).coerceIn(130.dp, 250.dp)
                    Row(Modifier.fillMaxSize(), horizontalArrangement = Arrangement.spacedBy(36.dp)) {
                        Column(Modifier.width(cover).fillMaxHeight(), verticalArrangement = Arrangement.spacedBy(10.dp, Alignment.CenterVertically)) {
                            Cover(track.coverUrl, Modifier.size(cover))
                            Column {
                                SonaText(track.title, 21.sp, FontWeight.ExtraBold, maxLines = 2, title = true)
                                SonaText(track.artist, 16.sp, tone = 1, maxLines = 1)
                            }
                        }
                        Box(Modifier.weight(1f).fillMaxHeight()) {
                            if (pane == Pane.Lyrics) LyricsView(Modifier.fillMaxSize(), 30.sp)
                            else QueuePane(focusQueue)
                        }
                    }
                }
            }
            TvSeekBar()
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                Row(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Chip(Pane.Lyrics.label, pane == Pane.Lyrics, { toggle(Pane.Lyrics) })
                    Chip(Pane.Queue.label, pane == Pane.Queue, { toggle(Pane.Queue) })
                }
                TransportControls(playFocus = Modifier.autoFocus())
                Row(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(10.dp, Alignment.End)) {
                    val like = liked.contains(Hub.likeKey(track))
                    TvIconButton(
                        if (like) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                        if (like) "Retirer des titres aimés" else "Ajouter aux titres aimés",
                        { Hub.toggleLike(track) }, size = 52.dp, iconSize = 26.dp, tint = if (like) look.accent else look.secondary,
                    )
                    TvIconButton(Icons.Filled.Cast, "Écouter sur un autre appareil", { devices = true }, size = 52.dp, iconSize = 26.dp, tint = look.secondary)
                    TvIconButton(Icons.Filled.Bedtime, "Minuteur de sommeil", { sleep = true }, size = 52.dp, iconSize = 26.dp, tint = if (sleepEnd != null) look.accent else look.secondary)
                }
            }
        }
    }
    if (devices) DevicePicker { devices = false }
    if (sleep) SleepDialog { sleep = false }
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
