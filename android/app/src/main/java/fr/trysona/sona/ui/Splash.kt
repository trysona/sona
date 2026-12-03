package fr.trysona.sona.ui

import android.graphics.BlurMaskFilter
import android.graphics.Paint
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Matrix
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.PathMeasure
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.asAndroidPath
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.core.content.res.ResourcesCompat
import fr.trysona.sona.R
import kotlin.math.hypot
import kotlin.math.pow

/** Mêmes durées que le site et l'iPhone : départ après 0,35 s, puis 4,4 s ; la plongée dure 0,9 s. */
const val INTRO_MILLIS = 4750L
const val EXIT_MILLIS = 900L

private val splashBackground = Color(0xFF0A0A0B)
private val markGray = Color(0xFFD2D1D8)

private fun clamp(v: Float) = v.coerceIn(0f, 1f)
private fun segment(p: Float, from: Float, to: Float) = clamp((p - from) / (to - from))
private fun eased(v: Float) = 1f - (1f - v).pow(3)

/** Lueur du logo : un éclat juste après le tracé, qui retombe. */
private fun glow(p: Float): Float {
    val pulse = segment(p, 0.42f, 0.5f) * (1 - segment(p, 0.5f, 0.66f))
    return minOf(1f, pulse * 1.6f + 0.25f * segment(p, 0.4f, 0.5f) * (1 - segment(p, 0.66f, 1f)))
}

/**
 * Animation d'ouverture, portée de la nouvelle `LaunchSplashView` (la même intro que le site) : le « S » se trace, se remplit en
 * s'illuminant, puis « ona » apparaît à sa droite. Avec [leaving], on plonge dans le « S » : il devient une ouverture qui grandit
 * jusqu'à montrer toute l'appli dessous.
 */
@Composable
fun SplashScreen(leaving: Boolean) {
    var t by remember { mutableFloatStateOf(0f) }
    var q by remember { mutableFloatStateOf(0f) }
    LaunchedEffect(Unit) {
        val start = withFrameNanos { it }
        while (true) withFrameNanos { t = (it - start) / 1e9f }
    }
    LaunchedEffect(leaving) {
        if (!leaving) return@LaunchedEffect
        val start = withFrameNanos { it }
        while (q < 1f) withFrameNanos { q = clamp((it - start) / (EXIT_MILLIS * 1e6f)) }
    }
    val context = LocalContext.current
    val font = remember { ResourcesCompat.getFont(context, R.font.familjen_grotesk_bold) }
    val text = remember { Paint(Paint.ANTI_ALIAS_FLAG).apply { typeface = font } }
    val halo = remember { Paint(Paint.ANTI_ALIAS_FLAG) }

    Box(Modifier.fillMaxSize()) {
        Canvas(Modifier.fillMaxSize()) {
            val p = clamp((t - 0.35f) / 4.4f)
            val light = glow(p)
            val word = (minOf(size.width, size.height) / density * 0.24f).coerceIn(88f, 240f) * density
            val side = word * 0.72f
            text.textSize = word
            val widths = "ona".map { text.measureText(it.toString()) }
            val rest = word * 0.14f + widths.sum() - word * 0.1f
            val opening = eased(segment(p, 0.52f, 0.85f))
            // La place de « ona » s'ouvre peu à peu : le « S », centré avec elle, glisse vers la gauche.
            val left = center.x - (side + opening * rest) / 2
            val ascent = -text.fontMetrics.ascent
            val block = maxOf(side, ascent) + text.fontMetrics.descent
            val baseline = center.y - block / 2 + maxOf(side, ascent)
            val logo = Offset(left, baseline - side)
            val mark = sonaMarkPath(side).apply { translate(logo) }

            if (q <= 0f) {
                drawRect(splashBackground)
            } else {
                // La plongée : le fond est percé d'un « S » qui grandit autour de son point profond, ramené au centre.
                val anchor = Offset(logo.x + 0.3833f * side, logo.y + 0.2733f * side)
                val travel = q * q * (3 - 2 * q)
                val target = anchor + (center - anchor) * travel
                val full = hypot(size.width, size.height) / 2 / maxOf(1f, 0.26f * side) * 1.1f
                val zoom = full.pow(q.pow(1.5f))
                val hole = Path().apply { addPath(mark) }
                hole.transform(Matrix().apply { translate(target.x, target.y); scale(zoom, zoom); translate(-anchor.x, -anchor.y) })
                val cover = Path().apply { fillType = PathFillType.EvenOdd; addRect(androidx.compose.ui.geometry.Rect(-4f, -4f, size.width + 4, size.height + 4)); addPath(hole) }
                drawPath(cover, splashBackground)
                drawPath(hole, markGray.copy(alpha = 1 - clamp(q / 0.35f)))
                // Contour blanc, de la même épaisseur tout du long.
                drawPath(hole, Color.White, style = Stroke(2.5.dp.toPx(), join = StrokeJoin.Round))
            }

            if (light > 0f && q <= 0f) {
                val radius = minOf(size.width, size.height) * 0.35f * (0.8f + light * 0.4f)
                drawCircle(Brush.radialGradient(listOf(markGray.copy(alpha = 0.22f * light), Color.Transparent), center, radius), radius, center)
            }

            drawIntoCanvas { canvas ->
                if (q <= 0f) {
                    if (light > 0.01f) {
                        halo.color = Color(0xFFECECF4).copy(alpha = light * 0.95f).toArgb()
                        halo.maskFilter = BlurMaskFilter(light * 18.dp.toPx() + 0.1f, BlurMaskFilter.Blur.NORMAL)
                        if (segment(p, 0.4f, 0.5f) > 0f) canvas.nativeCanvas.drawPath(mark.asAndroidPath(), halo)
                    }
                }
                // « ona »
                var x = left + side + word * 0.04f + q * 90.dp.toPx()
                "ona".forEachIndexed { i, letter ->
                    val from = 0.56f + i * 0.07f
                    val shown = eased(segment(p, from, from + 0.22f))
                    if (shown > 0f) {
                        val blur = (1 - shown) * 14.dp.toPx()
                        text.color = markGray.copy(alpha = shown * (1 - clamp(q / 0.2f))).toArgb()
                        text.maskFilter = if (blur > 0.5f) BlurMaskFilter(blur, BlurMaskFilter.Blur.NORMAL) else null
                        canvas.nativeCanvas.drawText(letter.toString(), x, baseline + (1 - shown) * word * 0.4f, text)
                    }
                    x += widths[i] - word * 0.05f
                }
            }

            if (q <= 0f) {
                drawPath(mark, markGray.copy(alpha = segment(p, 0.4f, 0.5f)))
                val traced = eased(segment(p, 0f, 0.42f))
                if (traced > 0f) {
                    val measure = PathMeasure().apply { setPath(mark, false) }
                    val part = Path()
                    measure.getSegment(0f, measure.length * traced, part, true)
                    drawPath(part, markGray, style = Stroke(side * 3 / 163, join = StrokeJoin.Round))
                }
            }
        }
        // Le compte se vérifie encore après l'intro : on le montre.
        if (!leaving && t > INTRO_MILLIS / 1000f + 0.4f) CircularProgressIndicator(Modifier.align(Alignment.Center).offset(y = 150.dp), Color.White)
    }
}
