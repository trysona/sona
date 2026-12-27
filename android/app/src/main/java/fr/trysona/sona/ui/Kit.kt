package fr.trysona.sona.ui

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import fr.trysona.sona.R
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.sin

/** Police de la marque (celle de « Sona » à l'ouverture), réservée aux titres. */
val DisplayFamily = FontFamily(Font(R.font.familjen_grotesk_bold, FontWeight.Bold))

/** « 1 titre », « 12 titres ». */
fun nb(count: Int, word: String): String = "$count $word${if (count > 1) "s" else ""}"

/** Enfoncement au toucher, comme `PressableStyle` d'iOS : léger rétrécissement et atténuation. */
@OptIn(ExperimentalFoundationApi::class)
fun Modifier.pressable(enabled: Boolean = true, scale: Float = 0.96f, onLongClick: (() -> Unit)? = null, onClick: () -> Unit): Modifier = composed {
    val source = remember { MutableInteractionSource() }
    val pressed by source.collectIsPressedAsState()
    val k by animateFloatAsState(if (pressed) scale else 1f, spring(dampingRatio = 0.85f, stiffness = 500f), label = "press")
    graphicsLayer { scaleX = k; scaleY = k; alpha = if (pressed) 0.8f else 1f }
        .combinedClickable(source, indication = null, enabled = enabled, role = Role.Button, onLongClick = onLongClick, onClick = onClick)
}

/** Trois barres qui dansent sur le titre en cours (figées en pause). */
@Composable
fun EqualizerBars(playing: Boolean, modifier: Modifier = Modifier, color: Color = Color.White) {
    val phase = if (!playing) 0.35f else {
        val t = rememberInfiniteTransition(label = "eq")
        val v by t.animateFloat(0f, 1f, infiniteRepeatable(tween(900, easing = LinearEasing), RepeatMode.Restart), label = "eq")
        v
    }
    Canvas(modifier) {
        val w = size.width / 4.4f
        repeat(3) { i ->
            val h = size.height * (0.3f + 0.7f * abs(sin((phase * (i % 2 + 1) + i * 0.31f) * PI)).toFloat())
            drawRoundRect(color, Offset(i * (w * 1.7f), size.height - h), Size(w, h), CornerRadius(w / 2))
        }
    }
}

/** Bouton rond sur voile : retour, réglages, actions d'une fiche. */
@Composable
fun CircleButton(icon: ImageVector, label: String, onClick: () -> Unit, modifier: Modifier = Modifier, size: Dp = 44.dp, filled: Boolean = false, tint: Color? = null) {
    Box(
        modifier.size(size).pressable(scale = 0.88f, onClick = onClick).clip(CircleShape).background(if (filled) Color.White else Tone.surfaceStrong),
        Alignment.Center,
    ) { Icon(icon, label, Modifier.size(size * 0.5f), tint = tint ?: if (filled) Color.Black else Color.White) }
}

/** Grand titre d'un onglet et ses actions. */
@Composable
fun ScreenHeader(title: String, actions: @Composable RowScope.() -> Unit = {}) {
    Row(Modifier.fillMaxWidth().padding(start = 20.dp, end = 16.dp, top = 16.dp, bottom = 12.dp), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.weight(1f)) { TitleText(title) }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), content = actions)
    }
}

@Composable
private fun TitleText(title: String) {
    val gta = LocalThemeMode.current == ThemeMode.Gta
    Text(title, style = if (gta) Typo.largeTitle.copy(fontFamily = PricedownFamily) else Typo.page, color = if (gta) GtaColor.pink else Tone.primary, maxLines = 1, overflow = TextOverflow.Ellipsis)
}

/** En-tête d'une page ouverte par-dessus un onglet : retour, titre. */
@Composable
fun BackHeader(title: String, onBack: () -> Unit, actions: @Composable RowScope.() -> Unit = {}) {
    Column(Modifier.statusBarsPadding()) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            CircleButton(Icons.AutoMirrored.Rounded.ArrowBack, "Retour", onBack)
            Spacer(Modifier.weight(1f))
            actions()
        }
        Box(Modifier.padding(start = 20.dp, end = 20.dp, bottom = 8.dp)) { TitleText(title) }
    }
}

/** Rangée de pastilles à choix unique (filtres, périodes). */
@Composable
fun <T> Pills(options: List<Pair<T, String>>, selected: T, modifier: Modifier = Modifier, onSelect: (T) -> Unit) {
    LazyRow(modifier.fillMaxWidth(), contentPadding = PaddingValues(horizontal = 20.dp, vertical = 6.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        items(options) { (value, label) ->
            val on = value == selected
            Box(
                Modifier.height(38.dp).semantics { this.selected = on }.pressable(scale = 0.94f) { onSelect(value) }
                    .clip(CircleShape).background(if (on) Color.White else Tone.surfaceStrong).padding(horizontal = 18.dp),
                Alignment.Center,
            ) { Text(label, style = Typo.rowSubtitle, fontWeight = FontWeight.SemiBold, color = if (on) Color.Black else Color.White, maxLines = 1) }
        }
    }
}

/** Chargement d'une liste : des lignes vides qui respirent, à la place d'une roue au milieu du noir. */
@Composable
fun Skeleton(modifier: Modifier = Modifier) {
    val t = rememberInfiniteTransition(label = "skeleton")
    val a by t.animateFloat(0.45f, 1f, infiniteRepeatable(tween(750), RepeatMode.Reverse), label = "breath")
    Column(modifier.fillMaxSize().padding(horizontal = 20.dp, vertical = 12.dp).graphicsLayer { alpha = a }) {
        repeat(7) { i ->
            Row(Modifier.padding(vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.size(52.dp).background(Tone.surface, RoundedCornerShape(8.dp)))
                Column(Modifier.padding(start = 14.dp)) {
                    Box(Modifier.width((210 - i % 3 * 40).dp).height(13.dp).background(Tone.surfaceStrong, CircleShape))
                    Box(Modifier.padding(top = 8.dp).width((120 + i % 2 * 30).dp).height(11.dp).background(Tone.surface, CircleShape))
                }
            }
        }
    }
}
