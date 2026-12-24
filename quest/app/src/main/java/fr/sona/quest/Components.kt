package fr.sona.quest

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.togetherWith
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
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.hoverable
import androidx.compose.foundation.interaction.collectIsHoveredAsState
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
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
import androidx.compose.material.icons.filled.Favorite
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Repeat
import androidx.compose.material.icons.filled.RepeatOne
import androidx.compose.material.icons.filled.Shuffle
import androidx.compose.material.icons.filled.SkipNext
import androidx.compose.material.icons.filled.SkipPrevious
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.media3.common.Player
import coil.compose.AsyncImage
import coil.request.ImageRequest
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import kotlin.math.min

fun formatTime(ms: Long): String {
    val s = (ms / 1000).coerceAtLeast(0)
    return "%d:%02d".format(s / 60, s % 60)
}

// ── Mouvement : enfoncement au toucher et apparition en cascade (comme l'app iPhone) ─────

/** `onLongClick` : appui maintenu (menu d'un titre). */
@OptIn(ExperimentalFoundationApi::class)
fun Modifier.pressable(onLongClick: (() -> Unit)? = null, onClick: () -> Unit): Modifier = composed {
    val source = remember { MutableInteractionSource() }
    val pressed by source.collectIsPressedAsState()
    val scale by animateFloatAsState(if (pressed) 0.96f else 1f, spring(dampingRatio = 0.7f, stiffness = 520f), label = "press")
    // Le pointeur des manettes survole : l'élément visé s'éclaire et se soulève à peine.
    val hovered by source.collectIsHoveredAsState()
    val lift by animateFloatAsState(if (hovered && !pressed) 1.02f else 1f, spring(stiffness = 520f), label = "hover")
    this
        .graphicsLayer {
            scaleX = scale * lift
            scaleY = scale * lift
            alpha = if (pressed) 0.8f else 1f
        }
        .hoverable(source)
        .combinedClickable(interactionSource = source, indication = null, onLongClick = onLongClick, onClick = onClick)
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
    size: TextUnit = 16.sp,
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
        SonaText(text, 38.sp, FontWeight.Bold, title = true)
        if (sub != null) SonaText(sub, 16.sp, tone = 1)
    }
}

@Composable
fun SectionHeader(title: String, modifier: Modifier = Modifier) {
    SonaText(title, 24.sp, FontWeight.Bold, modifier = modifier.padding(top = 18.dp, bottom = 10.dp), title = true)
}

@Composable
fun PillButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    primary: Boolean = true,
    icon: androidx.compose.ui.graphics.vector.ImageVector? = null,
) {
    val look = LocalLook.current
    Row(
        modifier
            .height(50.dp)
            .clip(RoundedCornerShape(look.corner))
            .background(if (primary) look.buttonFill else look.surfaceStrong)
            .pressable(onClick = onClick)
            .padding(horizontal = 22.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (icon != null) Icon(icon, null, tint = if (primary) look.buttonText else look.primary, modifier = Modifier.size(22.dp))
        Text(
            text, color = if (primary) look.buttonText else look.primary,
            fontWeight = FontWeight.SemiBold, fontSize = 16.sp, fontFamily = look.font,
        )
    }
}

@Composable
fun Cover(url: String?, modifier: Modifier = Modifier, round: Boolean = false) {
    val look = LocalLook.current
    AsyncImage(
        // Fondu à l'arrivée de l'image, au lieu d'un claquement.
        model = ImageRequest.Builder(LocalContext.current).data(url).crossfade(220).build(),
        contentDescription = null,
        contentScale = ContentScale.Crop,
        modifier = modifier
            .clip(if (round) CircleShape else RoundedCornerShape(if (look.corner < 6.dp) look.corner else 10.dp))
            .background(look.surfaceStrong),
    )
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
    Column(modifier.width(size).pressable(onClick = onClick), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Cover(url, Modifier.size(size), round)
        SonaText(title, 15.sp, FontWeight.SemiBold, maxLines = 1, align = if (round) TextAlign.Center else null,
            modifier = Modifier.fillMaxWidth())
        if (!subtitle.isNullOrBlank()) {
            SonaText(subtitle, 13.sp, tone = 1, maxLines = 1, align = if (round) TextAlign.Center else null,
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
    Canvas(modifier.size(18.dp)) {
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
    val liked by Hub.liked.collectAsState()
    Row(
        modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(look.corner))
            .background(if (current) look.accent.copy(alpha = 0.16f) else Color.Transparent)
            .pressable(onLongClick = { Hub.menuFor.value = track }, onClick = onClick)
            .padding(horizontal = 10.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        if (number != null && !showCover) {
            Box(Modifier.width(28.dp), Alignment.Center) {
                if (current) NowBars(playing) else SonaText("$number", 15.sp, tone = 2)
            }
        }
        if (showCover) Cover(track.coverUrl, Modifier.size(56.dp))
        Column(Modifier.weight(1f)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                SonaText(track.title, 16.sp, FontWeight.Medium, maxLines = 1, modifier = Modifier.weight(1f, fill = false))
                TrackTags(track)
            }
            SonaText(listOfNotNull(track.artistLine, track.album).joinToString(" · "), 14.sp, tone = 1, maxLines = 1)
        }
        if (current && showCover) NowBars(playing)
        if (track.key in liked) Icon(Icons.Filled.Favorite, "Dans tes titres aimés", tint = look.tertiary, modifier = Modifier.size(15.dp))
        track.durationSeconds?.let { SonaText(formatTime(it * 1000L), 14.sp, tone = 2) }
        IconButton(onClick = { Hub.menuFor.value = track }, Modifier.size(40.dp)) { Icon(Icons.Filled.MoreVert, "Plus d'options", tint = look.secondary) }
    }
}

/** « EXCLU · 2019 » et « LOSSLESS ». */
@Composable
fun TrackTags(track: Track) {
    val look = LocalLook.current
    track.tagLabel?.let { TagPill(it, look.surfaceStrong, look.primary) }
    if (track.source == "exclusive" && track.lossless == true) TagPill("LOSSLESS", Color(0x2EFFC74D), Color(0xFFF0B84A))
}

@Composable
private fun TagPill(text: String, fill: Color, color: Color) {
    Box(Modifier.clip(RoundedCornerShape(50)).background(fill).padding(horizontal = 8.dp, vertical = 2.dp)) {
        SonaText(text, 11.sp, FontWeight.Bold, color = color, maxLines = 1)
    }
}

/** Vrai seulement si l'attente dure : un chargement court ne faisait que faire clignoter le bouton. */
@Composable
fun longLoading(): Boolean {
    val playing by Hub.playing.collectAsState()
    val buffering by Hub.buffering.collectAsState()
    var long by remember { mutableStateOf(false) }
    LaunchedEffect(buffering && !playing) {
        long = false
        if (buffering && !playing) {
            delay(600)
            long = true
        }
    }
    return long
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
fun <T> Loaded(state: Load<T>, modifier: Modifier = Modifier, content: @Composable (T) -> Unit) {
    when (state) {
        Load.Loading -> Box(modifier.fillMaxWidth().padding(28.dp), Alignment.Center) {
            CircularProgressIndicator(Modifier.size(30.dp), color = LocalLook.current.accent, strokeWidth = 3.dp)
        }
        is Load.Failed -> Row(modifier.padding(12.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
            SonaText(state.message, 14.sp, tone = 2, modifier = Modifier.weight(1f, fill = false))
            PillButton("Réessayer", state.retry, primary = false)
        }
        is Load.Done -> content(state.value)
    }
}

@Composable
fun EmptyState(title: String, text: String = "") {
    Box(Modifier.fillMaxSize().padding(32.dp), Alignment.Center) {
        Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
            SonaText(title, 24.sp, FontWeight.Bold, align = TextAlign.Center, title = true)
            if (text.isNotEmpty()) SonaText(text, 16.sp, tone = 1, align = TextAlign.Center)
        }
    }
}

// ── Paroles synchronisées ────────────────────────────────────────────────────────────────

@Composable
fun LyricsView(modifier: Modifier = Modifier, fontSize: TextUnit = 30.sp) {
    val look = LocalLook.current
    val lyrics by Hub.lyrics.collectAsState()
    val position by Hub.positionMs.collectAsState()
    val l = lyrics
    val synced = l != null && l.synced && l.lines.any { it.time != null }
    val current = if (synced && l != null) {
        l.lines.indexOfLast { (it.time ?: Double.MAX_VALUE) * 1000 <= position }
    } else -1
    val listState = rememberLazyListState()
    LaunchedEffect(current) {
        if (current >= 0) listState.animateScrollToItem((current - 2).coerceAtLeast(0))
    }
    when {
        l == null -> Box(modifier, Alignment.Center) {
            CircularProgressIndicator(Modifier.size(28.dp), color = look.accent, strokeWidth = 3.dp)
        }
        l.instrumental -> Box(modifier, Alignment.Center) { SonaText("Instrumental", 22.sp, tone = 2) }
        l.lines.isEmpty() -> Box(modifier, Alignment.Center) { SonaText("Pas de paroles pour ce titre", 18.sp, tone = 2) }
        else -> LazyColumn(modifier, state = listState, contentPadding = PaddingValues(vertical = 60.dp)) {
            itemsIndexed(l.lines) { i, line ->
                val on = !synced || i == current
                val scale by animateFloatAsState(if (i == current) 1f else 0.94f, spring(stiffness = 300f), label = "line")
                Text(
                    text = line.text.ifBlank { "♪" },
                    fontSize = fontSize,
                    fontWeight = if (i == current) FontWeight.Bold else FontWeight.SemiBold,
                    fontFamily = look.font,
                    color = if (on) look.primary else look.primary.copy(alpha = 0.32f),
                    modifier = Modifier
                        .fillMaxWidth()
                        .graphicsLayer {
                            scaleX = scale
                            scaleY = scale
                            transformOrigin = androidx.compose.ui.graphics.TransformOrigin(0f, 0.5f)
                        }
                        .clickable(enabled = synced && line.time != null) { line.time?.let { Hub.seekTo(it) } }
                        .padding(vertical = 9.dp, horizontal = 8.dp),
                )
            }
        }
    }
}

// ── Contrôles de lecture ─────────────────────────────────────────────────────────────────

@Composable
fun TransportControls(modifier: Modifier = Modifier, compact: Boolean = false) {
    val look = LocalLook.current
    val playing by Hub.playing.collectAsState()
    val buffering by Hub.buffering.collectAsState()
    val shuffle by Hub.shuffle.collectAsState()
    val repeat by Hub.repeat.collectAsState()
    val side = if (compact) 44.dp else 56.dp
    Row(modifier, horizontalArrangement = Arrangement.Center, verticalAlignment = Alignment.CenterVertically) {
        if (!compact) {
            IconButton(onClick = { Hub.toggleShuffle() }) {
                Icon(Icons.Filled.Shuffle, "Aléatoire", tint = if (shuffle) look.accent else look.tertiary)
            }
        }
        IconButton(onClick = { Hub.previous() }, Modifier.size(side)) {
            Icon(Icons.Filled.SkipPrevious, "Précédent", tint = look.primary, modifier = Modifier.size(32.dp))
        }
        Box(
            Modifier
                .padding(horizontal = 10.dp)
                .size(side + 10.dp)
                .clip(CircleShape)
                .background(look.buttonFill)
                .pressable { Hub.toggle() },
            Alignment.Center,
        ) {
            if (longLoading()) {
                CircularProgressIndicator(Modifier.size(26.dp), color = look.buttonText, strokeWidth = 3.dp)
            } else {
                // Un titre qui se lance montre déjà « pause », comme si le son était là.
                AnimatedContent(
                    playing || buffering,
                    transitionSpec = { (scaleIn(tween(180), 0.6f) + fadeIn(tween(180))) togetherWith (scaleOut(tween(140), 0.6f) + fadeOut(tween(140))) },
                    label = "play",
                ) { on ->
                    Icon(if (on) Icons.Filled.Pause else Icons.Filled.PlayArrow, if (on) "Pause" else "Lecture", tint = look.buttonText, modifier = Modifier.size(34.dp))
                }
            }
        }
        IconButton(onClick = { Hub.next() }, Modifier.size(side)) {
            Icon(Icons.Filled.SkipNext, "Suivant", tint = look.primary, modifier = Modifier.size(32.dp))
        }
        if (!compact) {
            IconButton(onClick = { Hub.cycleRepeat() }) {
                Icon(
                    if (repeat == Player.REPEAT_MODE_ONE) Icons.Filled.RepeatOne else Icons.Filled.Repeat,
                    "Répéter",
                    tint = if (repeat == Player.REPEAT_MODE_OFF) look.tertiary else look.accent,
                )
            }
        }
    }
}

@Composable
fun <T> HorizontalShelf(items: List<T>, modifier: Modifier = Modifier, content: @Composable (Int, T) -> Unit) {
    LazyRow(modifier, horizontalArrangement = Arrangement.spacedBy(18.dp), contentPadding = PaddingValues(end = 24.dp)) {
        itemsIndexed(items) { i, item -> content(i, item) }
    }
}
