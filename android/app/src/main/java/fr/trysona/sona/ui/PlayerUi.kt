package fr.trysona.sona.ui

import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.QueueMusic
import androidx.compose.material.icons.filled.Bedtime
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.Lyrics
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Repeat
import androidx.compose.material.icons.filled.RepeatOne
import androidx.compose.material.icons.filled.Shuffle
import androidx.compose.material.icons.filled.Tune
import androidx.compose.material.icons.filled.SkipNext
import androidx.compose.material.icons.filled.SkipPrevious
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.TextButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.scale
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.media3.common.Player
import androidx.palette.graphics.Palette
import coil3.SingletonImageLoader
import coil3.request.ImageRequest
import coil3.request.SuccessResult
import coil3.request.allowHardware
import coil3.toBitmap
import fr.trysona.sona.net.Lyrics
import fr.trysona.sona.net.SonaApi
import fr.trysona.sona.net.Track
import fr.trysona.sona.player.PlayerManager
import fr.trysona.sona.player.SleepTimer
import kotlinx.coroutines.delay
import kotlin.math.abs

/** Position de lecture, rafraîchie 4 fois par seconde. */
@Composable
fun positionMs(): Long = produceState(PlayerManager.positionMs()) {
    while (true) { value = PlayerManager.positionMs(); delay(250) }
}.value

/** Couleur dominante (sombre) de la pochette : le fond vivant du lecteur. */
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

/** Mini-lecteur posé au-dessus de la barre d'onglets : toucher l'ouvre, glisser change de titre. */
@Composable
fun MiniPlayer(onOpen: () -> Unit) {
    val s by PlayerManager.state.collectAsStateCompat()
    val track = s.current ?: return
    val pos = positionMs()
    var drag by remember { mutableFloatStateOf(0f) }
    Column(
        Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 4.dp).clip(RoundedCornerShape(16.dp)).background(Color(0xFF1C1C1E))
            .clickable(onClick = onOpen)
            .pointerInput(Unit) {
                // Le titre suit le doigt : à gauche le suivant, à droite le précédent ; sans suivant, il résiste.
                detectHorizontalDragGestures(
                    onDragEnd = { if (drag < -120f && PlayerManager.canNext) PlayerManager.next() else if (drag > 120f) PlayerManager.previousTrack(); drag = 0f },
                    onDragCancel = { drag = 0f },
                ) { _, d -> drag += d }
            },
    ) {
        Row(Modifier.padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
            Artwork(track.coverUrl, 44.dp, corner = 6.dp)
            Column(Modifier.weight(1f).padding(horizontal = 12.dp).graphicsLayer {
                translationX = if (drag < 0 && !PlayerManager.canNext) drag / 4 else drag
                alpha = 1 - (kotlin.math.abs(drag) / 600f).coerceAtMost(0.6f)
            }) {
                Text(track.title, style = Typo.rowTitle, color = Color.White, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(track.artist, style = Typo.rowSubtitle, color = Tone.secondary, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            if (s.buffering) CircularProgressIndicator(Modifier.size(24.dp), strokeWidth = 2.dp, color = Color.White)
            else IconButton(PlayerManager::togglePlayPause) { Icon(if (s.playing) Icons.Filled.Pause else Icons.Filled.PlayArrow, "Lecture/pause", tint = Color.White) }
            IconButton(PlayerManager::next, enabled = PlayerManager.canNext) { Icon(Icons.Filled.SkipNext, "Suivant", tint = if (PlayerManager.canNext) Color.White else Tone.tertiary) }
        }
        LinearProgressIndicator(
            progress = { if (s.durationMs > 0) (pos.toFloat() / s.durationMs).coerceIn(0f, 1f) else 0f },
            Modifier.fillMaxWidth().height(2.dp), color = Color.White, trackColor = Color.Transparent,
        )
    }
}

private enum class PlayerPage { Cover, Lyrics, Queue }

/** Lecteur plein écran : fond aux couleurs de la pochette, pochette qui se rétracte en pause, glisser pour changer de titre. */
@Composable
fun FullPlayer(onClose: () -> Unit, onOpenArtist: (Track) -> Unit, onOpenAlbum: (Track) -> Unit, onOpenMoments: () -> Unit = {}) {
    val s by PlayerManager.state.collectAsStateCompat()
    val track = s.current ?: run { LaunchedEffect(Unit) { onClose() }; return }
    val base = rememberCoverColor(track.coverUrl)
    var page by remember { mutableStateOf(PlayerPage.Cover) }
    var showSound by remember { mutableStateOf(false) }
    if (showSound) SoundDialog { showSound = false }
    Box(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(base, Color.Black)))) {
        Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding().padding(horizontal = 24.dp)) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClose) { Icon(Icons.Filled.KeyboardArrowDown, "Fermer", tint = Color.White, modifier = Modifier.size(32.dp)) }
                Text(s.contextName ?: "Lecture en cours", Modifier.weight(1f), style = Typo.caption, color = Tone.secondary, textAlign = TextAlign.Center, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Spacer(Modifier.width(48.dp))
            }
            Box(Modifier.weight(1f).fillMaxWidth()) {
                when (page) {
                    PlayerPage.Cover -> CoverPage(track, s.playing)
                    PlayerPage.Lyrics -> LyricsPage(track)
                    PlayerPage.Queue -> QueuePage()
                }
            }
            if (page != PlayerPage.Cover) {
                Row(Modifier.padding(vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                    Artwork(track.coverUrl, 44.dp, corner = 6.dp)
                    Column(Modifier.padding(start = 12.dp)) {
                        Text(track.title, style = Typo.rowTitle, color = Color.White, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Text(track.artist, style = Typo.rowSubtitle, color = Tone.secondary, maxLines = 1)
                    }
                }
            } else {
                Row(Modifier.fillMaxWidth().padding(top = 16.dp)) {
                    Column(Modifier.weight(1f)) {
                        Text(track.title, style = Typo.largeTitle.copy(fontSize = 24.sp), color = Color.White, maxLines = 2, overflow = TextOverflow.Ellipsis)
                        Text(
                            track.artist, style = Typo.body, color = Tone.secondary, maxLines = 1, overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.clickable(enabled = track.artistSourceId != null) { onClose(); onOpenArtist(track) },
                        )
                    }
                    TrackMenu(track, onArtist = { onClose(); onOpenArtist(it) }, onAlbum = { onClose(); onOpenAlbum(it) }) { open ->
                        IconButton(open) { Icon(Icons.Filled.MoreVert, "Plus", tint = Color.White) }
                    }
                }
            }
            if (page == PlayerPage.Cover) TextButton({ onClose(); onOpenMoments() }) { Text("✨ Moments", color = Tone.secondary) }
            SeekBar()
            Row(Modifier.fillMaxWidth().padding(vertical = 4.dp), Arrangement.SpaceEvenly, Alignment.CenterVertically) {
                IconButton(PlayerManager::previous, Modifier.size(64.dp)) { Icon(Icons.Filled.SkipPrevious, "Précédent", tint = Color.White, modifier = Modifier.size(40.dp)) }
                Box(Modifier.size(72.dp).clip(CircleShape).background(Color.White).clickable(onClick = PlayerManager::togglePlayPause), Alignment.Center) {
                    if (s.buffering) CircularProgressIndicator(Modifier.size(28.dp), strokeWidth = 3.dp, color = Color.Black)
                    else Icon(if (s.playing) Icons.Filled.Pause else Icons.Filled.PlayArrow, "Lecture/pause", tint = Color.Black, modifier = Modifier.size(40.dp))
                }
                IconButton(PlayerManager::next, Modifier.size(64.dp)) { Icon(Icons.Filled.SkipNext, "Suivant", tint = Color.White, modifier = Modifier.size(40.dp)) }
            }
            s.error?.let { Text(it, style = Typo.caption, color = Tone.danger, textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth()) }
            Row(Modifier.fillMaxWidth().padding(bottom = 8.dp), Arrangement.SpaceEvenly, Alignment.CenterVertically) {
                IconButton(PlayerManager::toggleShuffle) { Icon(Icons.Filled.Shuffle, "Aléatoire", tint = if (s.shuffle) Color.White else Tone.tertiary) }
                IconButton(PlayerManager::cycleRepeat) {
                    Icon(if (s.repeat == Player.REPEAT_MODE_ONE) Icons.Filled.RepeatOne else Icons.Filled.Repeat, "Répéter", tint = if (s.repeat == Player.REPEAT_MODE_OFF) Tone.tertiary else Color.White)
                }
                IconButton({ page = if (page == PlayerPage.Lyrics) PlayerPage.Cover else PlayerPage.Lyrics }) {
                    Icon(Icons.Filled.Lyrics, "Paroles", tint = if (page == PlayerPage.Lyrics) Color.White else Tone.tertiary)
                }
                IconButton({ showSound = true }) { Icon(Icons.Filled.Tune, "Son", tint = Tone.tertiary) }
                SleepButton(s.sleep)
                IconButton({ page = if (page == PlayerPage.Queue) PlayerPage.Cover else PlayerPage.Queue }) {
                    Icon(Icons.AutoMirrored.Filled.QueueMusic, "File d'attente", tint = if (page == PlayerPage.Queue) Color.White else Tone.tertiary)
                }
            }
        }
    }
}

/** Pochette pleine largeur, qui se rétracte en pause ; glisser à l'horizontale passe au titre suivant/précédent. */
@Composable
private fun CoverPage(track: Track, playing: Boolean) {
    val scale by animateFloatAsState(if (playing) 1f else 0.86f, tween(350), label = "cover")
    var drag by remember { mutableFloatStateOf(0f) }
    Box(
        Modifier.fillMaxSize().pointerInput(track.id) {
            detectHorizontalDragGestures(
                onDragEnd = { if (drag < -150f) PlayerManager.next() else if (drag > 150f) PlayerManager.previous(); drag = 0f },
                onDragCancel = { drag = 0f },
            ) { _, d -> drag += d }
        },
        Alignment.Center,
    ) {
        Artwork(track.coverUrl, 400.dp, Modifier.fillMaxWidth().aspectRatio(1f).scale(scale), corner = 14.dp)
    }
}

@Composable
private fun SeekBar() {
    val s by PlayerManager.state.collectAsStateCompat()
    val pos = positionMs()
    var dragging by remember { mutableStateOf(false) }
    var dragValue by remember { mutableFloatStateOf(0f) }
    val duration = s.durationMs.coerceAtLeast(1)
    val shown = if (dragging) dragValue else pos.toFloat()
    Column {
        // Barre qui s'épaissit sous le doigt, comme sur iOS.
        val height by animateFloatAsState(if (dragging) 8f else 4f, label = "thickness")
        Slider(
            value = shown.coerceIn(0f, duration.toFloat()), valueRange = 0f..duration.toFloat(),
            onValueChange = { dragging = true; dragValue = it },
            onValueChangeFinished = { PlayerManager.seekTo(dragValue.toLong()); dragging = false },
            colors = SliderDefaults.colors(thumbColor = Color.White, activeTrackColor = Color.White, inactiveTrackColor = Color.White.copy(alpha = 0.25f)),
            modifier = Modifier.height((16 + height).dp),
        )
        Row(Modifier.fillMaxWidth()) {
            Text(fmt(shown.toLong()), style = Typo.caption, color = Tone.secondary)
            Spacer(Modifier.weight(1f))
            Text("-" + fmt((duration - shown.toLong()).coerceAtLeast(0)), style = Typo.caption, color = Tone.secondary)
        }
    }
}

private fun fmt(ms: Long): String { val s = ms / 1000; return "%d:%02d".format(s / 60, s % 60) }

@Composable
private fun SleepButton(active: SleepTimer?) {
    var open by remember { mutableStateOf(false) }
    Box {
        IconButton({ open = true }) { Icon(Icons.Filled.Bedtime, "Minuteur", tint = if (active != null) Color.White else Tone.tertiary) }
        DropdownMenu(open, { open = false }, containerColor = Color(0xFF1C1C1E)) {
            @Composable fun item(label: String, timer: SleepTimer?) = DropdownMenuItem(text = { Text(label, color = Color.White) }, onClick = { open = false; PlayerManager.setSleepTimer(timer) })
            listOf(15, 30, 45, 60).forEach { m -> item("$m minutes", SleepTimer(System.currentTimeMillis() + m * 60_000L, false)) }
            item("À la fin du titre", SleepTimer(null, true))
            if (active != null) item("Désactiver", null)
        }
    }
}

@Composable
private fun QueuePage() {
    val s by PlayerManager.state.collectAsStateCompat()
    val listState = rememberLazyListState()
    LaunchedEffect(s.index) { if (s.index > 0) listState.animateScrollToItem(s.index) }
    LazyColumn(Modifier.fillMaxSize(), state = listState) {
        item { Text("File d'attente", style = Typo.title, color = Color.White, modifier = Modifier.padding(vertical = 12.dp)) }
        itemsIndexed(s.queue, key = { i, t -> "$i-${t.id}" }) { i, t ->
            val current = i == s.index
            Row(Modifier.fillMaxWidth().clickable { PlayerManager.skipTo(i) }.padding(vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                Artwork(t.coverUrl, 44.dp, corner = 6.dp)
                Column(Modifier.weight(1f).padding(horizontal = 12.dp)) {
                    Text(t.title, style = Typo.rowTitle.copy(fontWeight = if (current) FontWeight.Bold else FontWeight.Medium), color = Color.White.copy(alpha = if (i < s.index) 0.4f else 1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(t.artist, style = Typo.rowSubtitle, color = Tone.secondary, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                if (i > s.index) {
                    Text("↑", color = Tone.secondary, modifier = Modifier.clickable { PlayerManager.move(i, i - 1) }.padding(8.dp))
                    Text("✕", color = Tone.secondary, modifier = Modifier.clickable { PlayerManager.removeAt(i) }.padding(8.dp))
                }
            }
        }
    }
}

/** Paroles synchronisées (LRCLIB…) : la ligne chantée est nette, les autres s'estompent ; toucher une ligne y saute. */
@Composable
private fun LyricsPage(track: Track) {
    val state by load(track.id) { SonaApi.lyrics(track) }
    val pos = positionMs()
    when (val st = state) {
        Load.Loading -> Box(Modifier.fillMaxSize(), Alignment.Center) { CircularProgressIndicator(color = Color.White) }
        is Load.Failed -> EmptyState("Paroles indisponibles", st.message)
        is Load.Done -> {
            val lyrics: Lyrics? = st.value
            if (lyrics == null || lyrics.lines.isEmpty() || lyrics.instrumental) {
                EmptyState(if (lyrics?.instrumental == true) "Instrumental" else "Paroles indisponibles")
            } else {
                val listState = rememberLazyListState()
                val active = if (lyrics.synced) lyrics.lines.indexOfLast { (it.time ?: Double.MAX_VALUE) * 1000 <= pos }.coerceAtLeast(0) else -1
                LaunchedEffect(active) { if (active >= 0) listState.animateScrollToItem((active - 1).coerceAtLeast(0)) }
                LazyColumn(Modifier.fillMaxSize(), state = listState, contentPadding = androidx.compose.foundation.layout.PaddingValues(vertical = 24.dp)) {
                    itemsIndexed(lyrics.lines) { i, line ->
                        val distance = if (active < 0) 0 else abs(i - active)
                        Text(
                            line.text.ifBlank { "♪" }, fontSize = 26.sp, fontWeight = FontWeight.Bold, color = Color.White,
                            modifier = Modifier.fillMaxWidth().alpha(if (active < 0 || distance == 0) 1f else (0.5f - distance * 0.08f).coerceAtLeast(0.2f))
                                .clickable(enabled = line.time != null) { PlayerManager.seekTo((line.time!! * 1000).toLong()) }.padding(vertical = 8.dp),
                        )
                    }
                    lyrics.sourceName?.let { item { Text("Paroles : $it", style = Typo.caption, color = Tone.tertiary, modifier = Modifier.padding(top = 16.dp)) } }
                }
            }
        }
    }
}
