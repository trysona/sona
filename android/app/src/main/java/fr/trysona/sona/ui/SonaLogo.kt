package fr.trysona.sona.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.unit.Dp
import kotlin.math.pow
import kotlin.math.sin

/** Temps écoulé (secondes) depuis l'apparition, rafraîchi à chaque image (équivalent de `TimelineView(.animation)`). */
@Composable
fun elapsedSeconds(): State<Float> = produceState(0f) {
    val start = withFrameNanos { it }
    while (true) value = withFrameNanos { (it - start) / 1_000_000_000f }
}

/** Le « S » de Sona dans un carré de côté [side] : même tracé que `SonaMark` (SonaLogoGeometry.swift). */
fun sonaMarkPath(side: Float): Path = Path().apply {
    fun m(x: Double, y: Double) = moveTo((x * side).toFloat(), (y * side).toFloat())
    fun l(x: Double, y: Double) = lineTo((x * side).toFloat(), (y * side).toFloat())
    fun c(ax: Double, ay: Double, bx: Double, by: Double, x: Double, y: Double) =
        cubicTo((ax * side).toFloat(), (ay * side).toFloat(), (bx * side).toFloat(), (by * side).toFloat(), (x * side).toFloat(), (y * side).toFloat())
    m(0.93234, 0.01324); l(0.09127, 0.01324)
    c(0.04086, 0.01324, 0.00000, 0.05410, 0.00000, 0.10450); l(0.00000, 0.17648)
    c(0.00001, 0.19687, 0.00684, 0.21666, 0.01941, 0.23271); l(0.33806, 0.63988)
    c(0.35670, 0.66371, 0.36011, 0.69608, 0.34686, 0.72328)
    c(0.33361, 0.75047, 0.30600, 0.76772, 0.27575, 0.76772); l(0.09127, 0.76772)
    c(0.04086, 0.76772, 0.00000, 0.80858, 0.00000, 0.85899); l(0.00000, 0.89550)
    c(0.00000, 0.94590, 0.04086, 0.98676, 0.09127, 0.98676); l(0.86541, 0.98676)
    c(0.89543, 0.98677, 0.92353, 0.97201, 0.94057, 0.94729)
    c(0.95761, 0.92257, 0.96140, 0.89106, 0.95071, 0.86300); l(0.92193, 0.78743)
    c(0.87547, 0.66548, 0.81079, 0.55127, 0.73009, 0.44871); l(0.66054, 0.36030)
    c(0.64181, 0.33650, 0.63831, 0.30409, 0.65153, 0.27685)
    c(0.66476, 0.24960, 0.69238, 0.23229, 0.72266, 0.23228); l(0.86382, 0.23228)
    c(0.89434, 0.23228, 0.92283, 0.21703, 0.93976, 0.19164); l(0.98862, 0.11838)
    c(1.00247, 0.09763, 1.00377, 0.07093, 0.99200, 0.04893)
    c(0.98022, 0.02693, 0.95729, 0.01321, 0.93234, 0.01324)
    close()
}

private val markColor = Color(0xFFD2D1D8)

/**
 * Le logo (comme `SonaLogo`) : se révèle de gauche à droite en grossissant à peine pendant [drawIn] secondes
 * (0 : déjà là, comme sur l'écran de lancement) ; ensuite, si [live], un halo discret respire autour.
 */
@Composable
fun SonaLogo(size: Dp, modifier: Modifier = Modifier, live: Boolean = true, drawIn: Float = 1f) {
    val t by elapsedSeconds()
    Canvas(modifier.size(size)) {
        val appear = if (drawIn > 0f) (t / drawIn).coerceIn(0f, 1f) else 1f
        val ease = 1f - (1f - appear).pow(3)
        val breathe = if (live) 0.5f + 0.5f * sin(t * 1.8f) else 0.5f
        val side = this.size.width
        val center = Offset(side / 2, side / 2)
        val radius = side * (0.8f + 0.12f * breathe)
        drawCircle(Brush.radialGradient(listOf(Color.White.copy(alpha = (0.10f + 0.08f * breathe) * ease), Color.Transparent), center, radius), radius, center)
        scale(0.92f + 0.08f * ease, center) {
            clipRect(right = side * minOf(1f, ease * 1.15f)) { drawPath(sonaMarkPath(side), markColor.copy(alpha = minOf(1f, ease * 2))) }
        }
    }
}
