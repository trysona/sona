package fr.sona.tv

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.gestures.animateScrollBy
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
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Repeat
import androidx.compose.material.icons.filled.RepeatOne
import androidx.compose.material.icons.filled.Shuffle
import androidx.compose.material.icons.filled.SkipNext
import androidx.compose.material.icons.filled.SkipPrevious
import androidx.compose.material.icons.rounded.MusicNote
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.foundation.gestures.LocalBringIntoViewSpec
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Paint
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.zIndex
import androidx.media3.common.Player
import coil.compose.AsyncImage
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlin.math.min

fun formatTime(ms: Long): String {
    val s = (ms / 1000).coerceAtLeast(0)
    return "%d:%02d".format(s / 60, s % 60)
}

// ── Télécommande : tout ce qui se touche sur le téléphone se « focus » ici ────────────────

/**
 * Élément activable à la télécommande : flèches pour s'y poser, OK (ou Entrée) pour l'activer.
 * Posé, il grossit un peu et prend un liseré clair — c'est le seul repère de l'utilisateur sur une TV.
 * À placer EN PREMIER dans la chaîne de modifiers : le grossissement ne doit pas être rogné par un `clip` parent.
 */
fun Modifier.pressable(shape: Shape? = null, focusScale: Float = 1.05f, onClick: () -> Unit): Modifier = composed {
    val look = LocalLook.current
    val source = remember { MutableInteractionSource() }
    val pressed by source.collectIsPressedAsState()
    val focused by source.collectIsFocusedAsState()
    val scale by animateFloatAsState(
        when {
            pressed -> 0.97f
            focused -> focusScale
            else -> 1f
        },
        spring(stiffness = 600f), label = "focus",
    )
    val outline = shape ?: RoundedCornerShape(look.corner)
    this
        .zIndex(if (focused) 1f else 0f)
        .graphicsLayer {
            scaleX = scale
            scaleY = scale
        }
        .then(if (focused) Modifier.border(BorderStroke(3.dp, look.primary), outline) else Modifier)
        .clickable(interactionSource = source, indication = null, onClick = onClick)
}

/** Donne le focus à cet élément dès son apparition (fenêtres, lecteur) : on n'attend pas la première flèche. */
fun Modifier.autoFocus(): Modifier = composed {
    val requester = remember { FocusRequester() }
    var focused by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        // Une fenêtre qui s'ouvre n'est pas toujours prête du premier coup : on insiste jusqu'à l'avoir.
        repeat(12) {
            delay(80)
            if (focused) return@LaunchedEffect
            runCatching { requester.requestFocus() }
        }
    }
    this.onFocusChanged { if (it.isFocused) focused = true }.focusRequester(requester)
}

fun Modifier.reveal(index: Int = 0): Modifier = composed {
    val progress = remember { Animatable(0f) }
    LaunchedEffect(Unit) {
        delay(min(index, 8) * 60L)
        progress.animateTo(1f, tween(480, easing = FastOutSlowInEasing))
    }
    this.graphicsLayer {
        alpha = progress.value
        translationY = (1f - progress.value) * 28f
    }
}

// ── Fonds et surfaces ────────────────────────────────────────────────────────────────────

@Composable
fun LookBackground(modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    val look = LocalLook.current
    Box(
        modifier
            .fillMaxSize()
            .then(if (look.backgroundBrush != null) Modifier.background(look.backgroundBrush) else Modifier.background(look.background)),
    ) { content() }
}

/** Le « verre fumé » de Sona : une surface à peine détachée du fond, un filet clair. */
fun Modifier.glass(corner: Dp? = null, strong: Boolean = false): Modifier = composed {
    val look = LocalLook.current
    val shape = RoundedCornerShape(corner ?: look.corner)
    this
        .clip(shape)
        .background(if (strong) look.surfaceStrong else look.surface, shape)
        .border(BorderStroke(1.dp, look.separator), shape)
}

@Composable
fun SonaText(
    text: String,
    size: TextUnit = 18.sp,
    weight: FontWeight = FontWeight.Normal,
    tone: Int = 0,
    modifier: Modifier = Modifier,
    maxLines: Int = Int.MAX_VALUE,
    align: TextAlign? = null,
    title: Boolean = false,
    color: Color? = null,
) {
    val look = LocalLook.current
    val tint = color ?: when (tone) {
        1 -> look.secondary
        2 -> look.tertiary
        3 -> look.accent
        else -> look.primary
    }
    Text(
        text = if (title && look.uppercaseTitles) text.uppercase() else text,
        color = tint,
        fontSize = size,
        // Sans interligne explicite, celui du thème (24 sp) reste : deux grandes lignes se chevauchent.
        lineHeight = size * 1.25f,
        fontWeight = weight,
        fontFamily = look.font,
        letterSpacing = if (title) (-0.4).sp else 0.sp,
        maxLines = maxLines,
        overflow = TextOverflow.Ellipsis,
        textAlign = align,
        modifier = modifier,
    )
}

@Composable
fun PageTitle(text: String, sub: String? = null, modifier: Modifier = Modifier) {
    Column(modifier.padding(bottom = 6.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        SonaText(text, 40.sp, FontWeight.Bold, title = true)
        if (sub != null) SonaText(sub, 18.sp, tone = 1)
    }
}

@Composable
fun SectionHeader(title: String, modifier: Modifier = Modifier) {
    SonaText(title, 26.sp, FontWeight.Bold, modifier = modifier.padding(top = 18.dp, bottom = 4.dp), title = true)
}

@Composable
fun PillButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    primary: Boolean = true,
    icon: ImageVector? = null,
) {
    val look = LocalLook.current
    Row(
        modifier
            .pressable(onClick = onClick)
            .height(54.dp)
            .clip(RoundedCornerShape(look.corner))
            .background(if (primary) look.buttonFill else look.surfaceStrong)
            .padding(horizontal = 24.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (icon != null) Icon(icon, null, tint = if (primary) look.buttonText else look.primary, modifier = Modifier.size(24.dp))
        Text(
            text, color = if (primary) look.buttonText else look.primary,
            fontWeight = FontWeight.SemiBold, fontSize = 18.sp, fontFamily = look.font, maxLines = 1,
        )
    }
}

/** Bouton rond avec une icône (transport, minuteur…), activable à la télécommande. */
@Composable
fun TvIconButton(
    icon: ImageVector,
    description: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    size: Dp = 60.dp,
    iconSize: Dp = 32.dp,
    tint: Color = LocalLook.current.primary,
    filled: Boolean = false,
) {
    val look = LocalLook.current
    Box(
        modifier
            .pressable(CircleShape, onClick = onClick)
            .size(size)
            .clip(CircleShape)
            .background(if (filled) look.buttonFill else look.surface),
        Alignment.Center,
    ) {
        Icon(icon, description, tint = if (filled) look.buttonText else tint, modifier = Modifier.size(iconSize))
    }
}

/** Pastille de choix (onglets, panneaux) : pleine si elle est choisie. */
@Composable
fun Chip(text: String, selected: Boolean, onClick: () -> Unit, modifier: Modifier = Modifier) {
    val look = LocalLook.current
    Box(
        modifier
            .pressable(RoundedCornerShape(50), onClick = onClick)
            .clip(RoundedCornerShape(50))
            .background(if (selected) look.buttonFill else look.surfaceStrong)
            .padding(horizontal = 24.dp, vertical = 12.dp),
    ) { SonaText(text, 17.sp, FontWeight.SemiBold, color = if (selected) look.buttonText else look.primary, maxLines = 1) }
}

@Composable
fun Cover(url: String?, modifier: Modifier = Modifier, round: Boolean = false, fallback: ImageVector = Icons.Rounded.MusicNote) {
    val look = LocalLook.current
    var failed by remember(url) { mutableStateOf(false) }
    Box(
        modifier
            .clip(if (round) CircleShape else RoundedCornerShape(if (look.corner < 6.dp) look.corner else 10.dp))
            .background(look.surfaceStrong),
        Alignment.Center,
    ) {
        if (url.isNullOrBlank() || failed) Icon(fallback, null, tint = look.tertiary, modifier = Modifier.fillMaxSize(0.4f))
        if (!url.isNullOrBlank()) {
            AsyncImage(model = url, contentDescription = null, contentScale = ContentScale.Crop, onError = { failed = true }, modifier = Modifier.fillMaxSize())
        }
    }
}

@Composable
fun CoverCard(
    url: String?,
    title: String,
    subtitle: String?,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    size: Dp = 190.dp,
    round: Boolean = false,
) {
    Column(
        modifier
            .width(size + 16.dp)
            .pressable(RoundedCornerShape(14.dp), onClick = onClick)
            .padding(8.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Cover(url, Modifier.size(size), round)
        SonaText(title, 17.sp, FontWeight.SemiBold, maxLines = 1, align = if (round) TextAlign.Center else null,
            modifier = Modifier.fillMaxWidth())
        if (!subtitle.isNullOrBlank()) {
            SonaText(subtitle, 15.sp, tone = 1, maxLines = 1, align = if (round) TextAlign.Center else null,
                modifier = Modifier.fillMaxWidth())
        }
    }
}

/** Les petites barres animées de « en lecture » (les barres du site). */
@Composable
fun NowBars(playing: Boolean, modifier: Modifier = Modifier, color: Color = LocalLook.current.accent) {
    val transition = rememberInfiniteTransition(label = "bars")
    val a by transition.animateFloat(0.3f, 1f, infiniteRepeatable(tween(420), RepeatMode.Reverse), label = "a")
    val b by transition.animateFloat(1f, 0.35f, infiniteRepeatable(tween(520), RepeatMode.Reverse), label = "b")
    val c by transition.animateFloat(0.5f, 0.95f, infiniteRepeatable(tween(360), RepeatMode.Reverse), label = "c")
    Canvas(modifier.size(20.dp)) {
        val w = size.width / 5f
        val hs = if (playing) listOf(a, b, c) else listOf(0.3f, 0.3f, 0.3f)
        hs.forEachIndexed { i, h ->
            val bar = size.height * h
            drawRoundRect(color, Offset(i * 2f * w, size.height - bar), Size(w, bar), CornerRadius(w / 2, w / 2))
        }
    }
}

@Composable
fun TrackItem(
    track: Track,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    number: Int? = null,
    current: Boolean = false,
    showCover: Boolean = true,
) {
    val look = LocalLook.current
    val playing by Hub.playing.collectAsState()
    var focused by remember { mutableStateOf(false) }
    Row(
        modifier
            .fillMaxWidth()
            .onFocusChanged { focused = it.isFocused }
            .pressable(RoundedCornerShape(look.corner), focusScale = 1.015f, onClick = onClick)
            .clip(RoundedCornerShape(look.corner))
            .background(if (focused) look.surfaceStrong else if (current) look.accent.copy(alpha = 0.10f) else Color.Transparent)
            .padding(horizontal = 12.dp, vertical = 9.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        if (number != null && !showCover) {
            Box(Modifier.width(32.dp), Alignment.Center) {
                if (current) NowBars(playing) else SonaText("$number", 17.sp, tone = 2)
            }
        }
        if (showCover) Cover(track.coverUrl, Modifier.size(52.dp))
        Column(Modifier.weight(1f)) {
            SonaText(track.title, 19.sp, FontWeight.Medium, maxLines = 1)
            SonaText(listOfNotNull(track.artist.ifBlank { null }, track.album).joinToString(" · "), 15.sp, tone = 1, maxLines = 1)
        }
        if (current && showCover) NowBars(playing)
        track.durationSeconds?.let { SonaText(formatTime(it * 1000L), 16.sp, tone = 2) }
    }
}

// ── Chargement d'une donnée de l'API ─────────────────────────────────────────────────────

sealed interface Load<out T> {
    data object Loading : Load<Nothing>
    data class Done<T>(val value: T) : Load<T>
    data class Failed(val message: String, val retry: () -> Unit) : Load<Nothing>
}

/** Ce qui a déjà été chargé : revenir sur un écran l'affiche tout de suite (et le focus retrouve sa place). */
object DataCache {
    private val map = java.util.concurrent.ConcurrentHashMap<Any, Any>()

    @Suppress("UNCHECKED_CAST")
    fun <T> get(key: Any): T? = map[key] as T?

    fun put(key: Any, value: Any) { map[key] = value }

    fun clear() = map.clear()
}

/** Charge une donnée : la copie gardée d'abord, puis la fraîche. */
@Composable
fun <T : Any> load(key: Any, block: suspend () -> T): State<Load<T>> {
    var attempt by remember(key) { mutableIntStateOf(0) }
    val cached = remember(key) { DataCache.get<T>(key) }
    return produceState<Load<T>>(cached?.let { Load.Done(it) } ?: Load.Loading, key, attempt) {
        try {
            val fresh = withContext(Dispatchers.IO) { block() }
            DataCache.put(key, fresh)
            value = Load.Done(fresh)
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            if (value !is Load.Done) value = Load.Failed(e.message ?: "Impossible de charger") { value = Load.Loading; attempt++ }
        }
    }
}

/** Affiche la donnée, ou un chargement discret, ou l'erreur avec « Réessayer ». */
@Composable
fun <T> Loaded(state: Load<T>, modifier: Modifier = Modifier, focusKey: String = "retry", content: @Composable (T) -> Unit) {
    when (state) {
        Load.Loading -> Box(modifier.fillMaxWidth().padding(28.dp), Alignment.Center) {
            CircularProgressIndicator(Modifier.size(30.dp), color = LocalLook.current.accent, strokeWidth = 3.dp)
        }
        is Load.Failed -> Row(modifier.padding(12.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
            SonaText(state.message, 16.sp, tone = 2, modifier = Modifier.weight(1f, fill = false))
            PillButton("Réessayer", state.retry, Modifier.focusKey(focusKey), primary = false)
        }
        is Load.Done -> content(state.value)
    }
}

@Composable
fun EmptyState(title: String, text: String = "") {
    Box(Modifier.fillMaxSize().padding(32.dp), Alignment.Center) {
        Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
            SonaText(title, 26.sp, FontWeight.Bold, align = TextAlign.Center, title = true)
            if (text.isNotEmpty()) SonaText(text, 18.sp, tone = 1, align = TextAlign.Center)
        }
    }
}

// ── Paroles synchronisées ────────────────────────────────────────────────────────────────

/**
 * Les paroles suivent la lecture : la ligne en cours reste au même endroit, les autres sont en retrait.
 * Sans minutage, on les fait défiler avec les flèches haut / bas.
 */
@Composable
fun LyricsView(modifier: Modifier = Modifier, fontSize: TextUnit = 30.sp) {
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
        else -> androidx.compose.runtime.key(l) { LyricsLines(l, modifier, fontSize) }
    }
}

@Composable
private fun LyricsLines(l: LyricsOut, modifier: Modifier, fontSize: TextUnit) {
    val look = LocalLook.current
    val position by Hub.positionMs.collectAsState()
    val synced = l.synced && l.lines.any { it.time != null }
    val current = if (synced) l.lines.indexOfLast { (it.time ?: Double.MAX_VALUE) * 1000 <= position } else -1
    val listState = rememberLazyListState()
    val scope = rememberCoroutineScope()
    var focused by remember { mutableStateOf(false) }
    LaunchedEffect(current) {
        if (synced) listState.animateScrollToItem(current.coerceAtLeast(0))
    }
    BoxWithConstraints(modifier) {
        val top = if (synced) maxHeight * 0.28f else 12.dp
        val bottom = if (synced) maxHeight * 0.65f else 32.dp
        val step = with(LocalDensity.current) { (maxHeight * 0.4f).toPx() }
        LazyColumn(
            Modifier
                .fillMaxSize()
                // Fondu en haut et en bas : une ligne coupée ne saute pas aux yeux.
                .drawWithContent {
                    // Un calque à part : le masque n'efface que les paroles, pas le fond derrière elles.
                    drawIntoCanvas { canvas ->
                        canvas.saveLayer(Rect(Offset.Zero, size), Paint())
                        drawContent()
                        drawRect(Brush.verticalGradient(0f to Color.Transparent, 0.1f to Color.Black, 0.88f to Color.Black, 1f to Color.Transparent), blendMode = BlendMode.DstIn)
                        canvas.restore()
                    }
                }
                .then(
                    if (synced) Modifier else Modifier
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
                ),
            state = listState,
            userScrollEnabled = false,
            contentPadding = PaddingValues(top = top, bottom = bottom, start = 10.dp, end = 10.dp),
        ) {
            itemsIndexed(l.lines) { i, line ->
                val alpha by animateFloatAsState(
                    when {
                        !synced -> 0.92f
                        i == current -> 1f
                        i < current -> 0.25f
                        else -> 0.45f
                    },
                    tween(300), label = "line",
                )
                Text(
                    text = line.text.ifBlank { "♪" },
                    fontSize = fontSize,
                    lineHeight = fontSize * 1.3f,
                    fontWeight = FontWeight.Bold,
                    fontFamily = look.font,
                    color = look.primary.copy(alpha = alpha),
                    modifier = Modifier.fillMaxWidth().padding(vertical = 9.dp),
                )
            }
        }
    }
}

// ── Contrôles de lecture ─────────────────────────────────────────────────────────────────

@Composable
fun TransportControls(modifier: Modifier = Modifier, playFocus: Modifier = Modifier) {
    val look = LocalLook.current
    val playing by Hub.playing.collectAsState()
    val buffering by Hub.buffering.collectAsState()
    val shuffle by Hub.shuffle.collectAsState()
    val repeat by Hub.repeat.collectAsState()
    Row(modifier, horizontalArrangement = Arrangement.spacedBy(14.dp, Alignment.CenterHorizontally), verticalAlignment = Alignment.CenterVertically) {
        TvIconButton(Icons.Filled.Shuffle, "Aléatoire", { Hub.toggleShuffle() }, size = 56.dp, iconSize = 28.dp, tint = if (shuffle) look.accent else look.tertiary)
        TvIconButton(Icons.Filled.SkipPrevious, "Précédent", { Hub.previous() }, size = 60.dp)
        Box(
            playFocus
                .pressable(CircleShape) { Hub.toggle() }
                .size(76.dp)
                .clip(CircleShape)
                .background(look.buttonFill),
            Alignment.Center,
        ) {
            if (buffering && !playing) {
                CircularProgressIndicator(Modifier.size(30.dp), color = look.buttonText, strokeWidth = 3.dp)
            } else {
                Icon(if (playing) Icons.Filled.Pause else Icons.Filled.PlayArrow, if (playing) "Pause" else "Lecture", tint = look.buttonText, modifier = Modifier.size(42.dp))
            }
        }
        TvIconButton(Icons.Filled.SkipNext, "Suivant", { Hub.next() }, size = 60.dp)
        TvIconButton(
            if (repeat == Player.REPEAT_MODE_ONE) Icons.Filled.RepeatOne else Icons.Filled.Repeat, "Répéter", { Hub.cycleRepeat() },
            size = 56.dp, iconSize = 28.dp, tint = if (repeat == Player.REPEAT_MODE_OFF) look.tertiary else look.accent,
        )
    }
}

/**
 * Barre de lecture à la télécommande : une fois posé dessus, flèche gauche / droite recule ou avance de 10 s
 * (la touche maintenue continue). Pas de curseur à glisser.
 */
@Composable
fun TvSeekBar(modifier: Modifier = Modifier) {
    val look = LocalLook.current
    val position by Hub.positionMs.collectAsState()
    val duration by Hub.durationMs.collectAsState()
    val source = remember { MutableInteractionSource() }
    val focused by source.collectIsFocusedAsState()
    val frac = if (duration > 0) (position.toFloat() / duration).coerceIn(0f, 1f) else 0f
    val thickness by animateFloatAsState(if (focused) 10f else 6f, label = "seek")
    Column(
        modifier
            .fillMaxWidth()
            .onPreviewKeyEvent { e ->
                if (!focused || e.type != KeyEventType.KeyDown) false
                else when (e.key) {
                    Key.DirectionLeft -> { Hub.seekBy(-10_000); true }
                    Key.DirectionRight -> { Hub.seekBy(10_000); true }
                    else -> false
                }
            }
            .focusable(interactionSource = source)
            .padding(vertical = 6.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Box(Modifier.fillMaxWidth().height(thickness.dp).clip(RoundedCornerShape(50)).background(look.primary.copy(alpha = 0.22f))) {
            Box(Modifier.fillMaxWidth(frac).height(thickness.dp).clip(RoundedCornerShape(50)).background(if (focused) look.accent else look.primary))
        }
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
            SonaText(formatTime(position), 15.sp, tone = if (focused) 0 else 1)
            if (focused) SonaText("◀ ▶  ±10 s", 14.sp, tone = 2)
            SonaText(formatTime(duration), 15.sp, tone = if (focused) 0 else 1)
        }
    }
}

@Composable
fun <T> HorizontalShelf(items: List<T>, modifier: Modifier = Modifier, key: ((T) -> Any)? = null, content: @Composable (Int, T) -> Unit) {
    // Dans la rangée, l'élément choisi reste près du bord gauche ; la liste autour garde son propre pivot.
    val outer = LocalBringIntoViewSpec.current
    CompositionLocalProvider(LocalBringIntoViewSpec provides remember { PivotSpec(0.02f) }) {
        // Marge verticale : l'élément posé grossit, et une liste rogne ce qui dépasse.
        LazyRow(modifier, horizontalArrangement = Arrangement.spacedBy(8.dp), contentPadding = PaddingValues(start = 6.dp, end = 40.dp, top = 8.dp, bottom = 8.dp)) {
            itemsIndexed(items, key = key?.let { k -> { _: Int, item: T -> k(item) } }) { i, item ->
                CompositionLocalProvider(LocalBringIntoViewSpec provides outer) { content(i, item) }
            }
        }
    }
}
