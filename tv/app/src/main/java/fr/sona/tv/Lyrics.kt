package fr.sona.tv

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.border
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.animateScrollBy
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameMillis
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Paint
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.launch

/**
 * Les paroles suivent la lecture : la ligne chantée reste au même endroit et se remplit mot par mot. Sans
 * minutage, on fait défiler le texte avec les flèches haut / bas.
 */
@Composable
fun LyricsView(modifier: Modifier = Modifier, fontSize: TextUnit = 36.sp) {
    val look = LocalLook.current
    val lyrics by Hub.lyrics.collectAsState()
    val l = lyrics
    when {
        l == null -> Box(modifier, Alignment.Center) {
            CircularProgressIndicator(Modifier.size(32.dp), color = look.accent, strokeWidth = 3.dp)
        }
        l.instrumental -> Box(modifier, Alignment.Center) { SonaText("Instrumental", 26.sp, tone = 2) }
        l.lines.isEmpty() -> Box(modifier, Alignment.Center) { SonaText("Pas de paroles pour ce titre", 22.sp, tone = 2) }
        // Un nouveau titre repart du début (et pas de la position des paroles précédentes).
        else -> key(l) {
            if (l.synced && l.lines.any { it.time != null }) SyncedLyrics(l, modifier, fontSize)
            else PlainLyrics(l, modifier, fontSize)
        }
    }
}

/** La position de lecture, rafraîchie à chaque image. */
@Composable
private fun rememberPosition(): State<Long> {
    val position = remember { mutableLongStateOf(Hub.preciseMs()) }
    LaunchedEffect(Unit) {
        while (true) {
            withFrameMillis { }
            position.longValue = Hub.preciseMs()
        }
    }
    return position
}

/** Fondu en haut et en bas : une ligne coupée ne saute pas aux yeux. */
private fun Modifier.fadedEdges() = drawWithContent {
    // Un calque à part : le masque n'efface que les paroles, pas le fond derrière elles.
    drawIntoCanvas { canvas ->
        canvas.saveLayer(Rect(Offset.Zero, size), Paint())
        drawContent()
        drawRect(Brush.verticalGradient(0f to Color.Transparent, 0.1f to Color.Black, 0.86f to Color.Black, 1f to Color.Transparent), blendMode = BlendMode.DstIn)
        canvas.restore()
    }
}

@Composable
private fun SyncedLyrics(l: LyricsOut, modifier: Modifier, fontSize: TextUnit) {
    val lines = remember(l) { sungLines(l) }
    val now = rememberPosition()
    // La liste ne se recompose qu'au changement de ligne ; le remplissage des mots ne fait que redessiner.
    val current by remember(lines) { derivedStateOf { lines.indexOfLast { it.start <= now.value } } }
    val listState = rememberLazyListState(current.coerceAtLeast(0))
    LaunchedEffect(current) { listState.animateScrollToItem(current.coerceAtLeast(0)) }
    BoxWithConstraints(modifier) {
        LazyColumn(
            Modifier.fillMaxSize().fadedEdges(),
            state = listState,
            userScrollEnabled = false,
            contentPadding = PaddingValues(top = maxHeight * 0.26f, bottom = maxHeight * 0.7f, start = 12.dp, end = 12.dp),
        ) {
            itemsIndexed(lines) { i, line ->
                val active = i == current
                val alpha by animateFloatAsState(if (active) 1f else if (i < current) 0.26f else 0.44f, tween(350), label = "alpha")
                val scale by animateFloatAsState(if (active) 1f else 0.93f, tween(350), label = "scale")
                Column(
                    Modifier.fillMaxWidth().padding(vertical = 11.dp).graphicsLayer {
                        this.alpha = alpha
                        scaleX = scale
                        scaleY = scale
                        transformOrigin = TransformOrigin(0f, 0.5f)
                    },
                ) {
                    if (line.interlude) Interlude(line, active, now)
                    else {
                        SungText(line.main, active, now, fontSize)
                        line.back?.let { SungText(it, active, now, fontSize * 0.62f) }
                    }
                }
            }
        }
    }
}

/** Le texte en retrait, et par-dessus la partie déjà chantée, qui avance dans le mot en cours. */
@Composable
private fun SungText(part: SungPart, active: Boolean, now: State<Long>, size: TextUnit) {
    val look = LocalLook.current
    var layout by remember(part) { mutableStateOf<TextLayoutResult?>(null) }
    val style = TextStyle(fontSize = size, lineHeight = size * 1.3f, fontWeight = FontWeight.ExtraBold, fontFamily = look.font)
    Box {
        Text(part.text, style = style, color = look.primary.copy(alpha = if (active) 0.46f else 1f), onTextLayout = { layout = it })
        if (active) {
            Text(
                part.text,
                style = style,
                color = look.primary,
                modifier = Modifier.drawWithContent {
                    val measured = layout ?: return@drawWithContent
                    val sung = sungPath(measured, part, now.value)
                    if (!sung.isEmpty) clipPath(sung) { this@drawWithContent.drawContent() }
                },
            )
        }
    }
}

/** La zone du texte chantée à l'instant `now` : les lignes finies, puis le mot en cours jusqu'où il en est. */
private fun sungPath(layout: TextLayoutResult, part: SungPart, now: Long): Path {
    val path = Path()
    val length = layout.layoutInput.text.length
    val word = part.words.lastOrNull { it.start <= now } ?: return path
    if (length == 0) return path
    val done = ((now - word.start).toFloat() / (word.end - word.start).coerceAtLeast(1)).coerceIn(0f, 1f)
    val first = word.from.coerceIn(0, length - 1)
    val last = (word.to - 1).coerceIn(first, length - 1)
    val row = layout.getLineForOffset(first)
    val spill = 6f // certaines lettres débordent un peu de leur case
    if (row > 0) path.addRect(Rect(-spill, -spill, layout.size.width + spill, layout.getLineTop(row)))
    val left = layout.getBoundingBox(first).left
    val right = if (layout.getLineForOffset(last) == row) layout.getBoundingBox(last).right else layout.getLineRight(row)
    path.addRect(Rect(-spill, if (row == 0) -spill else layout.getLineTop(row), left + (right - left) * done, layout.getLineBottom(row)))
    return path
}

/** Trois points qui se remplissent pendant un passage sans chant. */
@Composable
private fun Interlude(line: SungLine, active: Boolean, now: State<Long>) {
    val look = LocalLook.current
    Row(Modifier.height(30.dp), horizontalArrangement = Arrangement.spacedBy(16.dp), verticalAlignment = Alignment.CenterVertically) {
        repeat(3) { i ->
            Canvas(Modifier.size(18.dp)) {
                if (!active) return@Canvas
                val done = ((now.value - line.start).toFloat() / (line.end - line.start).coerceAtLeast(1)).coerceIn(0f, 1f)
                val fill = (done * 3 - i).coerceIn(0f, 1f)
                drawCircle(look.primary.copy(alpha = 0.25f + 0.75f * fill), radius = size.minDimension / 2 * (0.75f + 0.25f * fill))
            }
        }
    }
}

@Composable
private fun PlainLyrics(l: LyricsOut, modifier: Modifier, fontSize: TextUnit) {
    val look = LocalLook.current
    val listState = rememberLazyListState()
    val scope = rememberCoroutineScope()
    var focused by remember { mutableStateOf(false) }
    BoxWithConstraints(modifier) {
        val step = with(LocalDensity.current) { (maxHeight * 0.4f).toPx() }
        LazyColumn(
            Modifier
                .fillMaxSize()
                .fadedEdges()
                .onFocusChanged { focused = it.isFocused }
                .onPreviewKeyEvent { e ->
                    if (e.type != KeyEventType.KeyDown) return@onPreviewKeyEvent false
                    val dy = when {
                        e.key == Key.DirectionDown && listState.canScrollForward -> step
                        e.key == Key.DirectionUp && listState.canScrollBackward -> -step
                        else -> return@onPreviewKeyEvent false // au bout : la flèche sort des paroles
                    }
                    scope.launch { listState.animateScrollBy(dy) }
                    true
                }
                .focusable()
                .border(BorderStroke(2.dp, if (focused) look.separator else Color.Transparent), RoundedCornerShape(look.corner)),
            state = listState,
            userScrollEnabled = false,
            contentPadding = PaddingValues(top = 24.dp, bottom = 40.dp, start = 12.dp, end = 12.dp),
        ) {
            itemsIndexed(l.lines) { _, line ->
                Text(
                    text = line.text.ifBlank { "♪" },
                    fontSize = fontSize * 0.8f,
                    lineHeight = fontSize * 1.1f,
                    fontWeight = FontWeight.Bold,
                    fontFamily = look.font,
                    color = look.primary.copy(alpha = 0.92f),
                    modifier = Modifier.fillMaxWidth().padding(vertical = 8.dp),
                )
            }
        }
    }
}
