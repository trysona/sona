package fr.trysona.sona.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Bluetooth
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.SkipPrevious
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.blur
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.coerceAtLeast
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.min
import androidx.compose.ui.unit.sp
import coil3.compose.AsyncImage
import fr.trysona.sona.net.SonaApi
import fr.trysona.sona.net.mixes
import fr.trysona.sona.player.Likes
import fr.trysona.sona.player.PlayerManager
import fr.trysona.sona.player.PlayerState
import kotlin.math.abs

// MARK: - Mode voiture (`CarMode.swift`)

private val GAP = 14.dp

/** Lance la musique en voiture : le titre en cours, sinon le premier mix du jour. */
suspend fun startCarMusic() {
    if (PlayerManager.state.value.current != null) { PlayerManager.player.play(); return }
    runCatching { SonaApi.mixes().firstOrNull { it.tracks.isNotEmpty() } }.getOrNull()?.let { PlayerManager.play(it.tracks, 0, it.title) }
}

/**
 * La pochette, le titre en gros, des boutons géants à la mesure de l'écran, par-dessus tout le reste (ni onglets ni
 * mini-lecteur). Un glissement à gauche ou à droite change aussi de titre ; le téléphone peut être posé à l'horizontale.
 */
@Composable
fun CarScreen(onClose: () -> Unit) {
    val s by PlayerManager.state.collectAsStateCompat()
    val likes by Likes.ids.collectAsStateCompat()
    val view = LocalView.current
    var picking by remember { mutableStateOf(false) }
    var starting by remember { mutableStateOf(false) }
    LaunchedEffect(starting) { if (starting) { startCarMusic(); starting = false } }
    LaunchedEffect(Unit) { Likes.refresh() }
    DisposableEffect(Unit) { view.keepScreenOn = true; onDispose { view.keepScreenOn = false } }
    val track = s.current
    val liked = track != null && track.id in likes
    val play: () -> Unit = { if (track == null) starting = true else PlayerManager.togglePlayPause() }

    Box(
        Modifier.fillMaxSize().background(Color.Black)
            // Rien de ce qui est dessous ne reçoit les touchers.
            .pointerInput(Unit) {
                var x = 0f; var y = 0f
                detectDragGestures(onDragStart = { x = 0f; y = 0f }, onDragEnd = {
                    when {
                        abs(x) > 80.dp.toPx() && abs(x) > 2 * abs(y) -> if (x < 0) PlayerManager.next() else PlayerManager.previous()
                        y > 140.dp.toPx() && y > 2 * abs(x) -> onClose()
                    }
                }) { change, d -> change.consume(); x += d.x; y += d.y }
            },
    ) {
        // Un voile de la pochette : l'écran reste sombre, rien n'éblouit la nuit.
        AsyncImage(track?.coverUrl, null, Modifier.fillMaxSize().blur(60.dp), contentScale = ContentScale.Crop, alpha = 0.38f)
        Box(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(Color.Black.copy(alpha = 0.35f), Color.Black.copy(alpha = 0.8f)))))
        BoxWithConstraints(Modifier.fillMaxSize().safeDrawingPadding().padding(20.dp)) {
            val (w, h) = maxWidth to maxHeight
            if (w > h) {
                val cover = min(h, w * 0.38f)
                Row(Modifier.fillMaxSize(), Arrangement.spacedBy(28.dp), Alignment.CenterVertically) {
                    Artwork(track?.coverUrl, cover, corner = 22.dp)
                    Column(Modifier.weight(1f).fillMaxHeight(), Arrangement.spacedBy(10.dp)) {
                        TopBar(onClose) { picking = !picking }
                        Spacer(Modifier.weight(1f))
                        Titles(s, TextAlign.Start, 26)
                        Progress(s)
                        Row(horizontalArrangement = Arrangement.spacedBy(GAP), verticalAlignment = Alignment.CenterVertically) {
                            Transport(s, w - cover - 28.dp - 64.dp - GAP, h * 0.27f, play, Modifier.weight(1f))
                            Round(if (liked) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder, 64.dp, if (liked) "Retirer des favoris" else "Ajouter aux favoris", enabled = track != null) { track?.let(Likes::toggle) }
                        }
                        Spacer(Modifier.weight(1f))
                    }
                }
            } else {
                Column(Modifier.fillMaxSize(), Arrangement.spacedBy(if (h < 640.dp) 10.dp else 16.dp), Alignment.CenterHorizontally) {
                    TopBar(onClose) { picking = !picking }
                    // La pochette prend la place qui reste : les boutons, eux, tiennent toujours, même sur un petit écran.
                    BoxWithConstraints(Modifier.fillMaxWidth().weight(1f), Alignment.Center) { Artwork(track?.coverUrl, min(min(maxWidth * 0.86f, maxHeight), 460.dp), corner = 22.dp) }
                    Titles(s, TextAlign.Center, if (h < 640.dp) 24 else 30)
                    Progress(s)
                    Transport(s, w, h * 0.16f, play, Modifier.fillMaxWidth())
                    Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(GAP)) {
                        Wide(if (liked) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder, if (liked) "Aimé" else "J'aime", liked, track != null) { track?.let(Likes::toggle) }
                        Wide(Icons.Rounded.Shuffle, "Aléatoire", s.shuffle, track != null, PlayerManager::toggleShuffle)
                    }
                }
            }
            if (picking) Box(Modifier.align(Alignment.TopEnd).padding(top = 64.dp).height(h * 0.6f).clip(RoundedCornerShape(22.dp)).background(Color(0xFF1C1C1E)).verticalScroll(rememberScrollState()).padding(12.dp)) { CarDevicePicker() }
        }
    }
}

@Composable
private fun TopBar(onClose: () -> Unit, onDevice: () -> Unit) {
    Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween, Alignment.CenterVertically) {
        Round(Icons.Rounded.KeyboardArrowDown, 56.dp, "Fermer", onClick = onClose)
        Text("Mode voiture", fontSize = 16.sp, fontWeight = FontWeight.SemiBold, color = Color.White.copy(alpha = 0.7f), maxLines = 1)
        Round(Icons.Rounded.Bluetooth, 56.dp, "Bluetooth de la voiture", onClick = onDevice)
    }
}

@Composable
private fun Titles(s: PlayerState, align: TextAlign, size: Int) {
    val track = s.current
    val next = s.queue.getOrNull(s.index + 1)
    Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(4.dp)) {
        Text(track?.shownTitle ?: "Rien en lecture", Modifier.fillMaxWidth(), color = Color.White, fontSize = size.sp, lineHeight = (size * 1.15f).sp, fontWeight = FontWeight.ExtraBold, textAlign = align, maxLines = 2, overflow = TextOverflow.Ellipsis)
        Text(track?.artistLine ?: "Appuie sur lecture : ton mix du jour démarre.", Modifier.fillMaxWidth(), color = Color.White.copy(alpha = 0.7f), fontSize = (if (track == null) 17f else size * 0.72f).sp, fontWeight = FontWeight.SemiBold, textAlign = align, maxLines = if (track == null) 2 else 1, overflow = TextOverflow.Ellipsis)
        if (track != null && next != null) Text("Ensuite : ${next.shownTitle}", Modifier.fillMaxWidth(), color = Color.White.copy(alpha = 0.45f), fontSize = 15.sp, textAlign = align, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** L'avancée du titre, à lire d'un coup d'œil (elle ne se touche pas). */
@Composable
private fun Progress(s: PlayerState) {
    val at = positionMs()
    fun label(ms: Long) = "%d:%02d".format(ms / 60_000, ms / 1000 % 60)
    Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(6.dp)) {
        Box(Modifier.fillMaxWidth().height(8.dp).clip(CircleShape).background(Color.White.copy(alpha = 0.18f))) {
            Box(Modifier.fillMaxWidth(if (s.durationMs > 0) (at.toFloat() / s.durationMs).coerceIn(0f, 1f) else 0f).fillMaxHeight().clip(CircleShape).background(Color.White))
        }
        Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween) {
            listOf(at.coerceAtLeast(0), s.durationMs).forEach { Text(label(it), color = Color.White.copy(alpha = 0.6f), fontSize = 15.sp, fontWeight = FontWeight.SemiBold) }
        }
    }
}

/** Les trois boutons se partagent la largeur : celui du milieu est un peu plus grand. */
@Composable
private fun Transport(s: PlayerState, width: Dp, tallest: Dp, onPlay: () -> Unit, modifier: Modifier) {
    val unit = min(min((width - GAP * 2) / 3.2f, tallest), 132.dp).coerceAtLeast(44.dp)
    Row(modifier, Arrangement.spacedBy(GAP, Alignment.CenterHorizontally), Alignment.CenterVertically) {
        Round(Icons.Rounded.SkipPrevious, unit, "Titre précédent", enabled = s.current != null, onClick = PlayerManager::previous)
        Round(if (s.playing) Icons.Rounded.Pause else Icons.Rounded.PlayArrow, unit * 1.2f, if (s.playing) "Pause" else "Lecture", filled = true, onClick = onPlay)
        Round(Icons.Rounded.SkipNext, unit, "Titre suivant", enabled = s.current != null, onClick = PlayerManager::next)
    }
}

@Composable
private fun Round(icon: ImageVector, size: Dp, label: String, filled: Boolean = false, enabled: Boolean = true, onClick: () -> Unit) {
    Box(Modifier.size(size).pressable(enabled, 0.92f, onClick = onClick).clip(CircleShape).background(if (filled) Color.White else Color.White.copy(alpha = 0.16f)), Alignment.Center) {
        Icon(icon, label, Modifier.size(size * 0.56f), tint = if (filled) Color.Black else Color.White.copy(alpha = if (enabled) 1f else 0.4f))
    }
}

@Composable
private fun androidx.compose.foundation.layout.RowScope.Wide(icon: ImageVector, title: String, on: Boolean, enabled: Boolean, onClick: () -> Unit) {
    val ink = if (on) Color.Black else Color.White.copy(alpha = if (enabled) 1f else 0.4f)
    Row(Modifier.weight(1f).height(68.dp).pressable(enabled, onClick = onClick).clip(RoundedCornerShape(22.dp)).background(if (on) Color.White else Color.White.copy(alpha = 0.14f)), Arrangement.Center, Alignment.CenterVertically) {
        Icon(icon, null, Modifier.size(24.dp), tint = ink)
        Text(title, Modifier.padding(start = 10.dp), color = ink, fontSize = 19.sp, fontWeight = FontWeight.Bold, maxLines = 1)
    }
}
