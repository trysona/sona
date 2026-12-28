package fr.trysona.sona.ui

import android.provider.Settings
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.min
import kotlin.math.sin

enum class SonaMixState { Off, On, Mixing }

/** Un tour toutes les [millis] ms, figé quand le téléphone coupe les animations. */
@Composable
private fun turning(millis: Int, moving: Boolean): State<Float> {
    val context = LocalContext.current
    val still = remember { Settings.Global.getFloat(context.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f }
    if (still || !moving) return remember { mutableFloatStateOf(0.1f) }
    return rememberInfiniteTransition(label = "sonamix").animateFloat(0f, 1f, infiniteRepeatable(tween(millis, easing = LinearEasing), RepeatMode.Restart), label = "tour")
}

/** Icône de SonaMix : une ligne par titre. Éteint, elles courent côte à côte ; allumé, elles se tressent et ondulent ; pendant un mix, elles s'emballent. */
@Composable
fun SonaMixIcon(state: SonaMixState, modifier: Modifier = Modifier, tint: Color = Color.White) {
    val turn by turning(if (state == SonaMixState.Mixing) 1360 else 3700, state != SonaMixState.Off)
    val braid by animateFloatAsState(if (state == SonaMixState.Off) 0f else 1f, spring(0.62f, 190f), label = "tresse")
    val swell by animateFloatAsState(if (state == SonaMixState.Mixing) 0.34f else 0.27f, spring(0.62f, 190f), label = "ampleur")
    val path = remember { Path() }
    Canvas(modifier) {
        val s = min(size.width, size.height)
        for (side in intArrayOf(-1, 1)) {
            path.rewind()
            for (i in 0..32) {
                val u = i / 32f
                val wave = cos(2 * PI * (u - turn)).toFloat()
                val x = center.x + s * (0.84f * u - 0.42f)
                val y = center.y - side * s * ((1 - braid) * 0.17f + braid * swell * wave)
                if (i == 0) path.moveTo(x, y) else path.lineTo(x, y)
            }
            drawPath(path, tint, alpha = if (side < 0) 0.45f else 1f, style = Stroke(s * 0.105f, cap = StrokeCap.Round, join = StrokeJoin.Round))
        }
    }
}

/** Pastille du lecteur pendant un mix : l'icône s'emballe, un reflet fait le tour du bord. */
@Composable
fun SonaMixPill(detail: String, modifier: Modifier = Modifier) {
    val turn by turning(2400, true)
    Row(
        modifier.background(Color.White.copy(alpha = 0.14f), CircleShape).drawWithContent {
            drawContent()
            val line = 1.dp.toPx()
            // Le reflet : une tache claire qui tourne autour de la pastille, visible seulement sur son bord.
            val at = Offset(center.x + size.width / 2 * cos(2 * PI * turn).toFloat(), center.y + size.height / 2 * sin(2 * PI * turn).toFloat())
            val brush = Brush.radialGradient(listOf(Color.White.copy(alpha = 0.9f), Color.White.copy(alpha = 0.1f)), at, size.width * 0.45f)
            drawRoundRect(brush, Offset(line / 2, line / 2), Size(size.width - line, size.height - line), CornerRadius(size.height / 2), style = Stroke(line))
        }.padding(horizontal = 11.dp, vertical = 4.dp).clearAndSetSemantics { contentDescription = if (detail.isEmpty()) "SonaMix" else "SonaMix, $detail" },
        verticalAlignment = Alignment.CenterVertically,
    ) {
        SonaMixIcon(SonaMixState.Mixing, Modifier.size(16.dp))
        Text("SonaMix", style = Typo.caption.copy(fontWeight = FontWeight.Bold), color = Color.White, maxLines = 1, modifier = Modifier.padding(start = 6.dp))
        if (detail.isNotEmpty()) Text(detail, style = Typo.caption, color = Tone.secondary, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(start = 6.dp))
    }
}
