package fr.trysona.sona.ui

import androidx.compose.ui.draw.drawWithContent
import androidx.compose.animation.Crossfade
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.offset
import androidx.compose.ui.draw.blur
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.unit.IntOffset
import coil3.compose.AsyncImage
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.Bedtime
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.Lyrics
import androidx.compose.material.icons.rounded.MoreHoriz
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Repeat
import androidx.compose.material.icons.rounded.RepeatOne
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material.icons.rounded.FastForward
import androidx.compose.material.icons.rounded.FastRewind
import androidx.compose.material.icons.rounded.AddReaction
import androidx.compose.material.icons.rounded.KeyboardArrowUp
import androidx.compose.material.icons.rounded.Close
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
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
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

/** Mini-lecteur : une capsule au-dessus des onglets. Toucher l'ouvre, glisser change de titre. */
@Composable
fun MiniPlayer(onOpen: () -> Unit) {
    val s by PlayerManager.state.collectAsStateCompat()
    val track = s.current ?: return
    val pos = positionMs()
    val base = rememberCoverColor(track.coverUrl)
    var drag by remember { mutableFloatStateOf(0f) }
    Row(
        Modifier.fillMaxWidth().height(64.dp).pressable(scale = 0.98f, onClick = onOpen).clip(CircleShape)
            .background(Brush.horizontalGradient(listOf(base, Color(0xFF1B1B1F))))
            .pointerInput(Unit) {
                // Le titre suit le doigt : à gauche le suivant, à droite le précédent ; sans suivant, il résiste.
                detectHorizontalDragGestures(
                    onDragEnd = { if (drag < -120f && PlayerManager.canNext) PlayerManager.next() else if (drag > 120f) PlayerManager.previousTrack(); drag = 0f },
                    onDragCancel = { drag = 0f },
                ) { _, d -> drag += d }
            }
            .padding(start = 9.dp, end = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Artwork(track.coverUrl, 46.dp, circle = true)
        Column(Modifier.weight(1f).padding(horizontal = 12.dp).graphicsLayer {
            translationX = if (drag < 0 && !PlayerManager.canNext) drag / 4 else drag
            alpha = 1 - (abs(drag) / 600f).coerceAtMost(0.6f)
        }) {
            Text(track.title, style = Typo.rowTitle, color = Color.White, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(track.artist, style = Typo.rowSubtitle, color = Color.White.copy(alpha = 0.7f), maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        // La progression entoure le bouton lecture.
        Box(Modifier.size(48.dp).pressable(scale = 0.85f, onClick = PlayerManager::togglePlayPause), Alignment.Center) {
            val progress = if (s.durationMs > 0) (pos.toFloat() / s.durationMs).coerceIn(0f, 1f) else 0f
            Canvas(Modifier.size(38.dp)) {
                val line = Stroke(2.5.dp.toPx(), cap = StrokeCap.Round)
                drawCircle(Color.White.copy(alpha = 0.2f), style = line)
                drawArc(Color.White, -90f, 360f * progress, false, style = line)
            }
            if (s.buffering) CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp, color = Color.White)
            else Icon(if (s.playing) Icons.Rounded.Pause else Icons.Rounded.PlayArrow, "Lecture/pause", Modifier.size(24.dp), tint = Color.White)
        }
        Box(Modifier.size(48.dp).pressable(enabled = PlayerManager.canNext, scale = 0.85f, onClick = PlayerManager::next), Alignment.Center) {
            Icon(Icons.Rounded.FastForward, "Suivant", Modifier.size(28.dp), tint = if (PlayerManager.canNext) Color.White else Tone.tertiary)
        }
    }
}

private enum class PlayerPage { Cover, Lyrics, Queue }

/** La pochette, très floutée et assombrie : le fond vivant du lecteur. */
@Composable
private fun Backdrop(url: String?, base: Color) {
    val context = LocalContext.current
    Box(Modifier.fillMaxSize().background(Color.Black)) {
        Crossfade(url, animationSpec = tween(700), label = "backdrop") { shown ->
            // Chargée toute petite puis étirée : floue sur tous les Android, et lissée à partir d'Android 12.
            AsyncImage(
                ImageRequest.Builder(context).data(shown).size(24).build(), null,
                Modifier.fillMaxSize().graphicsLayer { scaleX = 1.3f; scaleY = 1.3f }.blur(60.dp),
                contentScale = ContentScale.Crop, filterQuality = FilterQuality.High,
            )
        }
        Box(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(base.copy(alpha = 0.55f), Color.Black.copy(alpha = 0.6f), Color.Black.copy(alpha = 0.9f)))))
    }
}

/** Lecteur plein écran : pochette en fond flou, pochette qui se rétracte en pause ; glisser vers le bas le referme. */
@Composable
fun FullPlayer(onClose: () -> Unit, onOpenArtist: (Track) -> Unit, onOpenAlbum: (Track) -> Unit, onOpenMoments: () -> Unit = {}) {
    val s by PlayerManager.state.collectAsStateCompat()
    val track = s.current ?: run { LaunchedEffect(Unit) { onClose() }; return }
    val base = rememberCoverColor(track.coverUrl)
    var page by remember { mutableStateOf(PlayerPage.Cover) }
    var showSound by remember { mutableStateOf(false) }
    var pulled by remember { mutableFloatStateOf(0f) }
    if (showSound) SoundDialog { showSound = false }
    // La boîte avale les touchers : rien de l'écran dessous ne réagit à travers le lecteur.
    Box(Modifier.fillMaxSize().offset { IntOffset(0, pulled.toInt()) }.pointerInput(Unit) { detectTapGestures { } }) {
        Backdrop(track.coverUrl, base)
        Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding().padding(horizontal = 26.dp)) {
            Row(
                Modifier.fillMaxWidth().padding(vertical = 8.dp).pointerInput(Unit) {
                    detectVerticalDragGestures(
                        onDragEnd = { if (pulled > 220f) onClose(); pulled = 0f }, onDragCancel = { pulled = 0f },
                    ) { _, d -> pulled = (pulled + d).coerceAtLeast(0f) }
                },
                verticalAlignment = Alignment.CenterVertically,
            ) {
                CircleButton(Icons.Rounded.KeyboardArrowDown, "Fermer le lecteur", onClose, size = 40.dp)
                Text(s.contextName ?: "Lecture en cours", Modifier.weight(1f).padding(horizontal = 12.dp), style = Typo.caption, color = Color.White.copy(alpha = 0.75f), textAlign = TextAlign.Center, maxLines = 1, overflow = TextOverflow.Ellipsis)
                TrackMenu(track, onArtist = { onClose(); onOpenArtist(it) }, onAlbum = { onClose(); onOpenAlbum(it) }) { open ->
                    CircleButton(Icons.Rounded.MoreHoriz, "Plus d'actions", open, size = 40.dp)
                }
            }
            Crossfade(page, Modifier.weight(1f).fillMaxWidth(), label = "playerPage") { shown ->
                when (shown) {
                    PlayerPage.Cover -> CoverPage(track, s.playing)
                    PlayerPage.Lyrics -> LyricsPage(track)
                    PlayerPage.Queue -> QueuePage()
                }
            }
            Row(Modifier.fillMaxWidth().padding(top = 8.dp, bottom = 10.dp), verticalAlignment = Alignment.CenterVertically) {
                if (page != PlayerPage.Cover) Artwork(track.coverUrl, 48.dp, Modifier.padding(end = 12.dp))
                Column(Modifier.weight(1f)) {
                    Text(track.title, style = if (page == PlayerPage.Cover) Typo.largeTitle.copy(fontSize = 26.sp) else Typo.headline, fontFamily = DisplayFamily, color = Color.White, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(
                        track.artist, style = if (page == PlayerPage.Cover) Typo.body.copy(fontSize = 18.sp) else Typo.rowSubtitle, color = Color.White.copy(alpha = 0.7f), maxLines = 1, overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.clickable(enabled = track.artistSourceId != null) { onClose(); onOpenArtist(track) },
                    )
                }
                CircleButton(Icons.Rounded.AddReaction, "Moments", { onClose(); onOpenMoments() }, Modifier.padding(start = 12.dp), size = 40.dp)
            }
            SeekBar()
            Row(Modifier.fillMaxWidth().padding(vertical = 14.dp), Arrangement.SpaceEvenly, Alignment.CenterVertically) {
                Transport(Icons.Rounded.FastRewind, "Précédent", 48.dp, PlayerManager::previous)
                if (s.buffering) Box(Modifier.size(84.dp), Alignment.Center) { CircularProgressIndicator(Modifier.size(40.dp), strokeWidth = 3.dp, color = Color.White) }
                else Transport(if (s.playing) Icons.Rounded.Pause else Icons.Rounded.PlayArrow, "Lecture/pause", 68.dp, PlayerManager::togglePlayPause)
                Transport(Icons.Rounded.FastForward, "Suivant", 48.dp, PlayerManager::next)
            }
            s.error?.let { Text(it, style = Typo.caption, color = Tone.danger, textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth()) }
            Row(Modifier.fillMaxWidth().padding(bottom = 10.dp), Arrangement.SpaceBetween, Alignment.CenterVertically) {
                Toggle(Icons.Rounded.Shuffle, "Aléatoire", s.shuffle, PlayerManager::toggleShuffle)
                Toggle(if (s.repeat == Player.REPEAT_MODE_ONE) Icons.Rounded.RepeatOne else Icons.Rounded.Repeat, "Répéter", s.repeat != Player.REPEAT_MODE_OFF, PlayerManager::cycleRepeat)
                Toggle(Icons.Rounded.Lyrics, "Paroles", page == PlayerPage.Lyrics) { page = if (page == PlayerPage.Lyrics) PlayerPage.Cover else PlayerPage.Lyrics }
                Toggle(Icons.Rounded.Tune, "Son", false) { showSound = true }
                SleepButton(s.sleep)
                Toggle(Icons.AutoMirrored.Rounded.QueueMusic, "File d'attente", page == PlayerPage.Queue) { page = if (page == PlayerPage.Queue) PlayerPage.Cover else PlayerPage.Queue }
            }
        }
    }
}

@Composable
private fun Transport(icon: ImageVector, label: String, size: androidx.compose.ui.unit.Dp, onClick: () -> Unit) =
    Box(Modifier.size(84.dp).pressable(scale = 0.8f, onClick = onClick), Alignment.Center) { Icon(icon, label, Modifier.size(size), tint = Color.White) }

/** Réglage du bas du lecteur : une pastille claire quand il est actif. */
@Composable
private fun Toggle(icon: ImageVector, label: String, on: Boolean, onClick: () -> Unit) =
    Box(
        Modifier.size(48.dp).pressable(scale = 0.85f, onClick = onClick).clip(CircleShape).background(if (on) Color.White else Color.Transparent),
        Alignment.Center,
    ) { Icon(icon, if (on) "$label, activé" else label, Modifier.size(24.dp), tint = if (on) Color.Black else Color.White.copy(alpha = 0.65f)) }

/** Pochette pleine largeur, qui se rétracte en pause ; glisser à l'horizontale passe au titre suivant/précédent. */
@Composable
private fun CoverPage(track: Track, playing: Boolean) {
    val scale by animateFloatAsState(if (playing) 1f else 0.84f, androidx.compose.animation.core.spring(dampingRatio = 0.68f, stiffness = 200f), label = "cover")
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
        Crossfade(track.coverUrl, animationSpec = tween(350), label = "art") { url ->
            Artwork(
                url, 420.dp,
                Modifier.fillMaxWidth().aspectRatio(1f).graphicsLayer { translationX = drag * 0.6f; rotationZ = drag / 90f }.scale(scale)
                    .shadow(if (playing) 40.dp else 16.dp, RoundedCornerShape(18.dp)),
                corner = 18.dp,
            )
        }
    }
}

/** Barre de lecture sans poignée, qui s'épaissit sous le doigt, comme sur iOS. */
@Composable
private fun SeekBar() {
    val s by PlayerManager.state.collectAsStateCompat()
    val pos = positionMs()
    var drag by remember { mutableStateOf<Float?>(null) }
    val duration = s.durationMs.coerceAtLeast(1)
    val fraction = drag ?: (pos.toFloat() / duration).coerceIn(0f, 1f)
    val shown = (fraction * duration).toLong()
    val thickness by animateFloatAsState(if (drag != null) 14f else 7f, label = "thickness")
    Column {
        Canvas(
            Modifier.fillMaxWidth().height(28.dp)
                .semantics {
                    contentDescription = "Position dans le titre"
                    progressBarRangeInfo = ProgressBarRangeInfo(fraction, 0f..1f)
                    setProgress { PlayerManager.seekTo((it * duration).toLong()); true }
                }
                .pointerInput(duration) { detectTapGestures { PlayerManager.seekTo((it.x / size.width * duration).toLong()) } }
                .pointerInput(duration) {
                    detectHorizontalDragGestures(
                        onDragStart = { drag = (it.x / size.width).coerceIn(0f, 1f) },
                        onDragEnd = { drag?.let { PlayerManager.seekTo((it * duration).toLong()) }; drag = null },
                        onDragCancel = { drag = null },
                    ) { change, _ -> drag = (change.position.x / size.width).coerceIn(0f, 1f) }
                },
        ) {
            val h = thickness.dp.toPx()
            val top = Offset(0f, (size.height - h) / 2)
            val round = CornerRadius(h / 2)
            drawRoundRect(Color.White.copy(alpha = 0.22f), top, Size(size.width, h), round)
            drawRoundRect(Color.White.copy(alpha = if (drag != null) 1f else 0.85f), top, Size((size.width * fraction).coerceAtLeast(h), h), round)
        }
        Row(Modifier.fillMaxWidth()) {
            val digits = Typo.caption.copy(fontFeatureSettings = "tnum")
            Text(fmt(shown), style = digits, color = Color.White.copy(alpha = 0.65f))
            Spacer(Modifier.weight(1f))
            Text("-" + fmt((duration - shown).coerceAtLeast(0)), style = digits, color = Color.White.copy(alpha = 0.65f))
        }
    }
}

private fun fmt(ms: Long): String { val s = ms / 1000; return "%d:%02d".format(s / 60, s % 60) }

@Composable
private fun SleepButton(active: SleepTimer?) {
    var open by remember { mutableStateOf(false) }
    Box {
        Toggle(Icons.Rounded.Bedtime, "Minuteur", active != null) { open = true }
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
        item { Text("File d'attente", style = Typo.title, fontFamily = DisplayFamily, color = Color.White, modifier = Modifier.padding(vertical = 12.dp)) }
        itemsIndexed(s.queue, key = { i, t -> "$i-${t.id}" }) { i, t ->
            val current = i == s.index
            Row(Modifier.fillMaxWidth().clickable { PlayerManager.skipTo(i) }.padding(vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                Artwork(t.coverUrl, 46.dp, Modifier.alpha(if (i < s.index) 0.45f else 1f))
                Column(Modifier.weight(1f).padding(horizontal = 12.dp)) {
                    Text(t.title, style = Typo.rowTitle.copy(fontWeight = if (current) FontWeight.Bold else FontWeight.Medium), color = Color.White.copy(alpha = if (i < s.index) 0.45f else 1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(t.artist, style = Typo.rowSubtitle, color = Color.White.copy(alpha = 0.6f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                if (current) EqualizerBars(s.playing, Modifier.padding(end = 12.dp).size(16.dp))
                if (i > s.index) {
                    IconButton({ PlayerManager.move(i, i - 1) }) { Icon(Icons.Rounded.KeyboardArrowUp, "Monter", tint = Color.White.copy(alpha = 0.65f)) }
                    IconButton({ PlayerManager.removeAt(i) }) { Icon(Icons.Rounded.Close, "Retirer de la file", tint = Color.White.copy(alpha = 0.65f)) }
                }
            }
        }
    }
}

/** Les paroles s'effacent en haut et en bas au lieu d'être tranchées. */
private fun Modifier.fadingEdges() = graphicsLayer { compositingStrategy = androidx.compose.ui.graphics.CompositingStrategy.Offscreen }.drawWithContent {
    drawContent()
    drawRect(Brush.verticalGradient(0f to Color.Transparent, 0.1f to Color.Black, 0.88f to Color.Black, 1f to Color.Transparent), blendMode = androidx.compose.ui.graphics.BlendMode.DstIn)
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
                LazyColumn(Modifier.fillMaxSize().fadingEdges(), state = listState, contentPadding = androidx.compose.foundation.layout.PaddingValues(vertical = 36.dp)) {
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
