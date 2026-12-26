package fr.trysona.sona.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.animateScrollBy
import androidx.compose.foundation.interaction.DragInteraction
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.rounded.Timer
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.CircularProgressIndicator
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
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.BlurredEdgeTreatment
import androidx.compose.ui.draw.blur
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.Shadow
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import fr.trysona.sona.net.Lyrics
import fr.trysona.sona.net.LyricsLine
import fr.trysona.sona.net.Prefs
import fr.trysona.sona.net.SonaApi
import fr.trysona.sona.net.Track
import fr.trysona.sona.player.PlayerManager
import kotlinx.coroutines.launch
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.sin

/** Le contenu s'efface en haut et en bas au lieu d'être tranché (`EdgeFade`). */
fun Modifier.fadingEdges() = graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }.drawWithContent {
    drawContent()
    drawRect(Brush.verticalGradient(0f to Color.Transparent, 0.08f to Color.Black, 0.9f to Color.Black, 1f to Color.Transparent), blendMode = BlendMode.DstIn)
}

data class TimedWord(val start: Double, val end: Double, val text: String)

/** Les mots d'une ligne et leurs instants : ceux de la source, sinon une part de la ligne selon leur longueur (`timedWords`). */
fun timedWords(line: LyricsLine, next: Double?): List<TimedWord> {
    val start = line.time ?: 0.0
    val given = line.words
    if (!given.isNullOrEmpty()) return given.mapIndexed { i, w ->
        val following = w.end ?: given.getOrNull(i + 1)?.time ?: min(next ?: (w.time + 1), w.time + 1.2)
        // Fin devinée suivie d'une longue pause : plafonnée à une durée de chant plausible.
        val sung = 0.5 + 0.12 * w.text.trim().length
        val end = if (w.end == null && following - w.time > 1.5) min(following, w.time + sung) else following
        TimedWord(w.time, max(w.time + 0.05, end), w.text)
    }
    val tokens = line.text.split(' ').filter { it.isNotEmpty() }
    if (tokens.isEmpty()) return emptyList()
    val natural = tokens.sumOf { it.length } * 0.085 + 0.8
    val duration = max(0.6, min(natural, (next ?: (start + natural)) - start - 0.15))
    val total = tokens.sumOf { it.length + 2 }.toDouble()
    var cursor = start
    return tokens.mapIndexed { i, t ->
        val length = duration * (t.length + 2) / total
        TimedWord(cursor, cursor + length, if (i + 1 < tokens.size) "$t " else t).also { cursor += length }
    }
}

/** Position exacte en secondes, lue à chaque image tant que `running`. */
@Composable
private fun exactSeconds(running: Boolean): Double = produceState(PlayerManager.positionMs() / 1000.0, running) {
    value = PlayerManager.positionMs() / 1000.0
    while (running) withFrameNanos { value = PlayerManager.positionMs() / 1000.0 }
}.value

private val lineStyle = TextStyle(fontSize = 28.sp, lineHeight = 34.sp, fontWeight = FontWeight.Bold)

/** La ligne chantée, allumée mot par mot ; un mot tenu s'allume lettre par lettre, grossit et rayonne. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun KaraokeLine(words: List<TimedWord>, active: Boolean, playing: Boolean, offset: Double) {
    val now = if (active) exactSeconds(playing) + 0.05 + offset else null
    FlowRow(Modifier.fillMaxWidth()) {
        words.forEach { word ->
            val time = now ?: (word.start - 10)
            val duration = max(0.05, word.end - word.start)
            val progress = ((time - word.start) / duration).coerceIn(0.0, 1.0)
            val rise = ((time - word.start) / min(0.35, duration * 0.6)).coerceIn(0.0, 1.0)
            val fall = if (time > word.end) (1 - (time - word.end) / 0.4).coerceIn(0.0, 1.0) else 1.0
            val held = (rise * rise * (3 - 2 * rise) * fall * ((duration - 0.5) / 0.6).coerceIn(0.0, 1.0)).toFloat()
            val body = word.text.trim()
            fun level(p: Double) = Color.White.copy(alpha = if (now != null) (0.4 + 0.6 * p).toFloat() else 0.5f)
            val text = buildAnnotatedString {
                if (duration >= 0.9 && body.length >= 3) body.forEachIndexed { i, c -> withStyle(SpanStyle(level((progress * body.length - i).coerceIn(0.0, 1.0)))) { append(c) } }
                else withStyle(SpanStyle(level(progress))) { append(body) }
            }
            Text(
                text,
                style = if (held > 0.02f) lineStyle.copy(shadow = Shadow(Color.White.copy(alpha = 0.8f * held), Offset.Zero, 28f * held)) else lineStyle,
                modifier = Modifier.padding(end = if (word.text.lastOrNull()?.isWhitespace() == true) 8.dp else 0.dp)
                    .graphicsLayer { val k = 1 + 0.08f * held; scaleX = k; scaleY = k },
            )
        }
    }
}

/** Pause instrumentale : trois points qui respirent et s'allument l'un après l'autre. */
@Composable
private fun InterludeDots(start: Double, end: Double, active: Boolean, playing: Boolean, offset: Double) {
    val now = if (active) exactSeconds(playing) + offset else 0.0
    val progress = if (end > start) ((now - start) / (end - start)).coerceIn(0.0, 1.0) else 0.0
    Row(
        Modifier.height(30.dp).graphicsLayer {
            val k = if (active) 1 + 0.1f * sin(now * 2.4).toFloat() else 0.85f
            scaleX = k; scaleY = k; transformOrigin = TransformOrigin(0f, 0.5f)
        },
        Arrangement.spacedBy(10.dp), Alignment.CenterVertically,
    ) {
        repeat(3) { dot ->
            val lit = (progress * 3 - dot).coerceIn(0.0, 1.0).toFloat()
            Box(Modifier.size(11.dp).background(Color.White.copy(alpha = if (active) 0.3f + 0.7f * lit else 0.22f), CircleShape))
        }
    }
}

/** Une ligne : plus elle est loin de la ligne chantée, plus elle est floue et pâle. */
@Composable
private fun LyricRow(line: LyricsLine, next: Double?, distance: Int?, playing: Boolean, offset: Double, modifier: Modifier) {
    val d = distance?.coerceAtMost(4)
    val spec = tween<Float>(800, easing = Motion.lyrics)
    val alpha by animateFloatAsState(when (d) { null, 0 -> 1f; 1 -> 0.82f; 2 -> 0.62f; 3 -> 0.48f; else -> 0.38f }, spec, label = "dim")
    val blur by animateFloatAsState(when (d) { null, 0 -> 0f; 1 -> 0.7f; 2 -> 1.5f; 3 -> 2.2f; else -> 2.8f }, spec, label = "blur")
    val size by animateFloatAsState(if (d == 0) 1f else 0.94f, spec, label = "size")
    Box(
        modifier.fillMaxWidth()
            .graphicsLayer { this.alpha = alpha; scaleX = size; scaleY = size; transformOrigin = TransformOrigin(0f, 0.5f) }
            .then(if (blur > 0.05f) Modifier.blur(blur.dp, BlurredEdgeTreatment.Unbounded) else Modifier),
    ) {
        if (line.text.isBlank()) InterludeDots(line.time ?: 0.0, next ?: ((line.time ?: 0.0) + 4), d == 0, playing, offset)
        else KaraokeLine(timedWords(line, next), d == 0, playing, offset)
    }
}

/** Changement de ligne « en vague » : la liste saute d'un coup, puis chaque ligne revient en glissant, celles du dessous après. */
private data class Wave(val startNanos: Long = 0, val from: Map<Int, Float> = emptyMap(), val delay: Map<Int, Long> = emptyMap()) {
    fun offset(index: Int, now: Long): Float {
        val origin = from[index] ?: return 0f
        val k = ((now - startNanos) / 1_000_000 - (delay[index] ?: 0)) / 820f
        return if (k >= 1) 0f else if (k <= 0) origin else origin * (1 - Motion.wave.transform(k))
    }
    val endNanos get() = startNanos + (820 + (delay.values.maxOrNull() ?: 0)) * 1_000_000
}

/** Paroles synchronisées (`LyricsView`) : flou de profondeur, vague, mot par mot, défilement libre, décalage par titre. */
@Composable
fun LyricsPage(track: Track) {
    val state by load(track.id) { SonaApi.lyrics(track) }
    when (val st = state) {
        Load.Loading -> Box(Modifier.fillMaxSize(), Alignment.Center) { CircularProgressIndicator(color = Color.White) }
        is Load.Failed -> EmptyState("Paroles indisponibles", st.message)
        is Load.Done -> {
            val lyrics = st.value
            if (lyrics == null || lyrics.lines.isEmpty() || lyrics.instrumental) EmptyState(if (lyrics?.instrumental == true) "Instrumental" else "Paroles indisponibles")
            else if (lyrics.synced) Synced(track, lyrics)
            else LazyColumn(Modifier.fillMaxSize().fadingEdges(), contentPadding = PaddingValues(vertical = 30.dp)) {
                item { Text(lyrics.lines.joinToString("\n") { it.text }, style = lineStyle.copy(fontSize = 22.sp, lineHeight = 32.sp), color = Color.White) }
                item { Source(lyrics) }
            }
        }
    }
}

@Composable
private fun Source(lyrics: Lyrics) {
    lyrics.sourceName?.let { Text("Paroles : $it" + if (lyrics.approximate == true) " · synchro approximative" else "", style = Typo.caption, color = Color.White.copy(alpha = 0.4f), modifier = Modifier.padding(top = 16.dp)) }
}

@Composable
private fun Synced(track: Track, lyrics: Lyrics) {
    val lines = lyrics.lines
    val s by PlayerManager.state.collectAsStateCompat()
    val key = "lyricsOffset.${track.id}"
    var offset by remember(track.id) { mutableFloatStateOf(Prefs.getString(key, "0").toFloatOrNull() ?: 0f) }
    var tuning by remember { mutableStateOf(false) }
    // Légère avance : la ligne s'allume quand elle est chantée, pas un demi-temps après.
    val position = positionMs() / 1000.0 + 0.25 + offset
    val active = lines.indexOfLast { (it.time ?: 0.0) <= position }
    val listState = rememberLazyListState()
    val interaction = listState.interactionSource
    var free by remember(track.id) { mutableStateOf(false) }
    var wave by remember { mutableStateOf(Wave()) }
    var clock by remember { androidx.compose.runtime.mutableLongStateOf(0L) }
    val scope = rememberCoroutineScope()
    val still = reduceMotion()
    LaunchedEffect(interaction) { interaction.interactions.collect { if (it is DragInteraction.Start) { free = true; wave = Wave() } } }
    LaunchedEffect(wave) { while (clock < wave.endNanos) withFrameNanos { clock = it } }
    var first by remember(track.id) { mutableStateOf(true) }
    suspend fun follow(index: Int, animate: Boolean) {
        val info = listState.layoutInfo
        val height = info.viewportSize.height
        val item = info.visibleItemsInfo.firstOrNull { it.index == index + 1 }
        if (item == null || height == 0) { listState.animateScrollToItem(index + 1, -(height * 0.36f).toInt()); return }
        val delta = item.offset - info.viewportStartOffset - height * 0.36f
        if (abs(delta) < 1) return
        if (!animate || still || abs(delta) > height * 1.1f) { listState.animateScrollBy(delta, Motion.smooth()); return }
        withFrameNanos { now ->
            val from = mutableMapOf<Int, Float>()
            val delay = mutableMapOf<Int, Long>()
            for (row in max(0, index - 12)..min(lines.size - 1, index + 14)) {
                from[row] = wave.offset(row, now) + delta
                delay[row] = if (row > index) min(row - index, 6) * 34L else 0L
            }
            clock = now
            wave = Wave(now, from, delay)
            // Dans la même image que le décalage des lignes : aucun saut visible.
            listState.dispatchRawDelta(delta)
        }
    }
    LaunchedEffect(active, free) {
        if (free || active < 0) return@LaunchedEffect
        if (first) { first = false; withFrameNanos { }; follow(active, false) } else follow(active, true)
    }
    Box(Modifier.fillMaxSize()) {
        LazyColumn(Modifier.fillMaxSize().fadingEdges(), state = listState, contentPadding = PaddingValues(top = 80.dp, bottom = 260.dp), verticalArrangement = Arrangement.spacedBy(22.dp)) {
            item {
                val start = lines.firstOrNull()?.time ?: 0.0
                if (active < 0 && start > 4) InterludeDots(0.0, start, true, s.playing, offset.toDouble()) else Box(Modifier.height(1.dp))
            }
            itemsIndexed(lines) { i, line ->
                LyricRow(
                    line, lines.getOrNull(i + 1)?.time, if (active < 0) null else abs(i - active), s.playing, offset.toDouble(),
                    Modifier.graphicsLayer { translationY = wave.offset(i, clock) }
                        .clickable(interactionSource = remember { MutableInteractionSource() }, indication = null, enabled = line.time != null) {
                            free = false; PlayerManager.seekTo(((line.time!! - offset) * 1000).toLong().coerceAtLeast(0))
                        },
                )
            }
            item { Source(lyrics) }
        }
        Column(Modifier.align(Alignment.BottomCenter).padding(bottom = 10.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            AnimatedVisibility(free && active >= 0, enter = fadeIn() + slideInVertically { it }, exit = fadeOut() + slideOutVertically { it }) {
                Chip("Revenir à la ligne en cours") { free = false; scope.launch { follow(active, false) } }
            }
            AnimatedVisibility(tuning, enter = fadeIn() + slideInVertically { it }, exit = fadeOut() + slideOutVertically { it }) {
                fun set(v: Float) { offset = (Math.round(v.coerceIn(-10f, 10f) * 10) / 10f); Prefs.putString(key, offset.toString()) }
                Row(Modifier.padding(top = 8.dp), Arrangement.spacedBy(8.dp)) {
                    Chip("− 0,5 s") { set(offset - 0.5f) }
                    Chip(if (offset == 0f) "Décalage" else "%+.1f s".format(offset)) { set(0f) }
                    Chip("+ 0,5 s") { set(offset + 0.5f) }
                }
            }
        }
        Box(Modifier.align(Alignment.TopEnd).size(44.dp).pressable(scale = 0.88f) { tuning = !tuning }.padding(4.dp).clip(CircleShape).background(Color.White.copy(alpha = if (tuning) 1f else 0.15f)), Alignment.Center) {
            androidx.compose.material3.Icon(androidx.compose.material.icons.Icons.Rounded.Timer, "Décalage des paroles", Modifier.size(18.dp), tint = if (tuning) Color.Black else Color.White)
        }
    }
}

@Composable
private fun Chip(label: String, onClick: () -> Unit) =
    Box(Modifier.pressable(onClick = onClick).clip(CircleShape).background(Color.White.copy(alpha = 0.18f)).padding(horizontal = 14.dp, vertical = 9.dp)) {
        Text(label, style = Typo.rowSubtitle, fontWeight = FontWeight.SemiBold, color = Color.White)
    }
