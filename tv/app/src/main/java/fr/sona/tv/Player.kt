package fr.sona.tv

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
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
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties

private enum class Pane(val label: String) { Lyrics("Paroles"), Queue("À suivre") }

/**
 * Le lecteur plein écran : pochette, titre, paroles qui défilent. À la télécommande :
 * OK = lecture/pause (le bouton est déjà posé dessus), flèches gauche/droite sur la barre = ±10 s,
 * Retour = on referme.
 */
@Composable
fun PlayerScreen() {
    val look = LocalLook.current
    val queue by Hub.queue.collectAsState()
    val index by Hub.index.collectAsState()
    val queueName by Hub.queueName.collectAsState()
    val coverColor by Hub.coverColor.collectAsState()
    val sleepEnd by Hub.sleepEndsAt.collectAsState()
    val track = queue.getOrNull(index)
    var pane by remember { mutableStateOf(Pane.Lyrics) }
    var devices by remember { mutableStateOf(false) }
    var sleep by remember { mutableStateOf(false) }

    // Le fond prend la couleur de la pochette (Sona), l'or d'Archive, ou le coucher de soleil de Vice City.
    val tint by animateColorAsState(coverColor?.let { Color(it) } ?: Color(0xFF1C1C24), tween(800), label = "tint")
    val backdrop: Brush = when (look.id) {
        ThemeId.Gta -> look.backgroundBrush ?: Brush.verticalGradient(listOf(look.background, look.background))
        ThemeId.Archive -> Brush.verticalGradient(listOf(tint.copy(alpha = 0.40f), look.background))
        ThemeId.Sona -> Brush.verticalGradient(listOf(tint, Color.Black))
    }
    Box(Modifier.fillMaxSize().background(look.background).background(backdrop)) {
        if (track == null) return@Box
        Column(Modifier.fillMaxSize().padding(horizontal = 56.dp, vertical = 30.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            // Zone du haut : pochette + titre à gauche, paroles ou file d'attente à droite.
            BoxWithConstraints(Modifier.weight(1f).fillMaxWidth()) {
                val cover = (maxHeight - 112.dp).coerceIn(150.dp, 440.dp)
                Row(Modifier.fillMaxSize(), horizontalArrangement = Arrangement.spacedBy(48.dp)) {
                    Column(Modifier.width(cover), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                        Cover(track.coverUrl, Modifier.size(cover))
                        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                            SonaText(track.title, 28.sp, FontWeight.ExtraBold, maxLines = 2, title = true)
                            SonaText(track.artist, 19.sp, tone = 1, maxLines = 1)
                        }
                    }
                    Column(Modifier.weight(1f).fillMaxHeight()) {
                        SonaText(
                            if (pane == Pane.Queue) "À SUIVRE" else if (queueName.isNotBlank()) "EN LECTURE · ${queueName.uppercase()}" else "EN LECTURE",
                            13.sp, FontWeight.Bold, tone = 2, maxLines = 1,
                        )
                        Box(Modifier.weight(1f).fillMaxWidth()) { PaneContent(pane) }
                    }
                }
            }
            TvSeekBar()
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                Row(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    Pane.entries.forEach { p -> Chip(p.label, p == pane, { pane = p }) }
                }
                TransportControls(playFocus = Modifier.autoFocus())
                Row(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(12.dp, Alignment.End)) {
                    TvIconButton(Icons.Filled.Cast, "Écouter sur un autre appareil", { devices = true }, size = 56.dp, iconSize = 28.dp, tint = look.secondary)
                    TvIconButton(Icons.Filled.Bedtime, "Minuteur de sommeil", { sleep = true }, size = 56.dp, iconSize = 28.dp, tint = if (sleepEnd != null) look.accent else look.secondary)
                }
            }
        }
    }
    if (devices) DevicePicker { devices = false }
    if (sleep) SleepDialog { sleep = false }
}

@Composable
private fun PaneContent(pane: Pane) {
    when (pane) {
        Pane.Lyrics -> LyricsView(Modifier.fillMaxSize(), 34.sp)
        Pane.Queue -> QueuePane()
    }
}

@Composable
private fun QueuePane() {
    val queue by Hub.queue.collectAsState()
    val index by Hub.index.collectAsState()
    val state = rememberLazyListState()
    LaunchedEffect(Unit) { state.scrollToItem((index - 1).coerceAtLeast(0)) }
    LazyColumn(Modifier.fillMaxSize(), state = state, contentPadding = PaddingValues(vertical = 12.dp, horizontal = 6.dp)) {
        itemsIndexed(queue) { i, t -> TrackItem(t, { Hub.jumpTo(i) }, current = i == index) }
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
