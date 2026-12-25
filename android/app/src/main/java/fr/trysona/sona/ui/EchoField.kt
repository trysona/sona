package fr.trysona.sona.ui

import android.graphics.LinearGradient
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path
import android.graphics.PathMeasure
import android.graphics.Shader
import android.graphics.SweepGradient
import androidx.compose.foundation.Canvas
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asAndroidPath
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.pow
import kotlin.math.sin

/** Vrai tant que l'animation d'ouverture cache l'appli : l'écran de connexion attend pour jouer son entrée. */
val LocalLaunchCovered = compositionLocalOf { false }

/** Le noir de Sona (`Tone.background` d'iOS) : un cheveu au-dessus du noir pur. */
val loginBackground = Color(0xFF0A0A0A)

/** Ce qui fait vivre [EchoField] sans recomposer l'écran autour : son horloge et les battements en cours. */
class EchoState {
    /** Secondes depuis le début de l'entrée ; négatif tant qu'elle n'a pas commencé. */
    var time by mutableFloatStateOf(-1f)
    internal var beats = emptyList<Pair<Float, Float>>()
        private set

    /** Une onde part du « S » : frappe au clavier (faible), bouton ou réussite (forte). */
    fun beat(force: Float = 1f) { beats = beats.filter { time - it.first < 1.6f }.takeLast(5) + (time to force) }
}

private const val SIDE = 600f

/** Les contours parallèles du « S », calculés une fois : le bord extérieur du tracé épaissi (les boucles intérieures se croiseraient). */
private val mark: Path by lazy { sonaMarkPath(SIDE).asAndroidPath() }
private val rings: List<Path> by lazy {
    var offset = 0f
    List(13) { i ->
        offset += (13f + i * 1.8f) * SIDE / 190f
        val pen = Paint().apply { style = Paint.Style.STROKE; strokeWidth = offset * 2; strokeJoin = Paint.Join.ROUND; strokeCap = Paint.Cap.ROUND }
        outline(Path().also { pen.getFillPath(mark, it); it.op(mark, Path.Op.UNION) })
    }
}

private fun outline(path: Path): Path {
    val measure = PathMeasure(path, false)
    var best = Path(); var longest = 0f
    do {
        if (measure.length > longest) { longest = measure.length; best = Path().also { measure.getSegment(0f, longest, it, true); it.close() } }
    } while (measure.nextContour())
    return best
}

private fun eased(v: Float) = 1f - (1f - v.coerceIn(0f, 1f)).pow(3)

/** Place du « S » : grand à droite sur l'accueil ([k] = 0), petit en haut à droite sur les formulaires ([k] = 1). */
fun echoMark(size: Size, top: Float, k: Float, density: Density): Rect = with(density) {
    val big = minOf(size.width * 0.485f, 230.dp.toPx())
    val side = big + (44.dp.toPx() - big) * k
    val x = size.width * 0.665f + (size.width - 46.dp.toPx() - size.width * 0.665f) * k
    val y = size.height * 0.245f + (top + 34.dp.toPx() - size.height * 0.245f) * k
    Rect(x - side / 2, y - side / 2, x + side / 2, y + side / 2)
}

/**
 * Le décor de la connexion, le même que sur iPhone (`EchoField.swift`) : le « S » de Sona et son écho, des contours parallèles
 * d'où la lumière part comme une onde sonore.
 */
@Composable
fun EchoField(state: EchoState, k: () -> Float, top: Float, started: Boolean, modifier: Modifier = Modifier) {
    val still = reduceMotion()
    LaunchedEffect(started, still) {
        if (!started) return@LaunchedEffect
        if (still) { state.time = 3f; return@LaunchedEffect }
        val from = withFrameNanos { it } - (maxOf(state.time, 0f) * 1e9f).toLong()
        while (true) withFrameNanos { state.time = (it - from) / 1e9f }
    }
    val line = remember { Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE } }
    val fill = remember { Paint(Paint.ANTI_ALIAS_FLAG) }
    val turn = remember { Matrix() }
    val metal = remember {
        fun w(a: Float) = Color.White.copy(alpha = a).toArgb()
        SweepGradient(SIDE / 2, SIDE / 2, intArrayOf(w(1f), w(0.3f), w(0.65f), w(0.18f), w(1f)), floatArrayOf(0f, 0.18f, 0.45f, 0.7f, 1f))
    }
    val steel = remember { LinearGradient(0f, 0f, SIDE, SIDE, intArrayOf(0xFFFFFFFF.toInt(), 0xFFC4C3CC.toInt(), 0xFFF0F0F4.toInt()), null, Shader.TileMode.CLAMP) }
    val shine = remember { LinearGradient(-140f, -140f, 140f, 140f, intArrayOf(0x00FFFFFF, 0xE6FFFFFF.toInt(), 0x00FFFFFF), null, Shader.TileMode.CLAMP) }

    Canvas(modifier) {
        val t = state.time
        if (t <= 0f) return@Canvas
        val beats = state.beats.map { (t - it.first) to it.second }
        val kick = beats.sumOf { (age, force) -> (force * exp(-age * 7f)).toDouble() }.toFloat().coerceAtMost(1f)
        val near = k()
        val place = echoMark(size, top, near, this)
        val born = eased(t / 0.9f)
        val scale = place.width / SIDE * (1f + 0.012f * sin(t * 1.6f) + 0.035f * kick) * (0.82f + 0.18f * born)

        val reach = place.width * 1.5f
        drawCircle(Brush.radialGradient(listOf(Color.White.copy(alpha = 0.14f), Color.Transparent), place.center, reach), reach, place.center, alpha = (born * (0.8f + 0.4f * kick)).coerceAtMost(1f))

        drawIntoCanvas { canvas ->
            val c = canvas.nativeCanvas
            c.save()
            c.translate(place.center.x, place.center.y); c.scale(scale, scale); c.translate(-SIDE / 2, -SIDE / 2)
            turn.setRotate(t * 20f - 126f, SIDE / 2, SIDE / 2)
            metal.setLocalMatrix(turn)
            line.shader = metal
            rings.forEachIndexed { i, ring ->
                val u = (i + 1f) / (rings.size + 1)
                val appear = eased((t - 0.15f - i * 0.055f) / 0.8f)
                if (appear <= 0f) return@forEachIndexed
                // Une onde lente en continu, et une par battement.
                var light = 0.5f * cos((u * 1.5f - t * 0.2f) * 2 * PI.toFloat()).coerceAtLeast(0f).pow(6)
                for ((age, force) in beats) if (age < 1.6f) {
                    val gap = u - age * 1.05f
                    light += force * exp(-gap * gap / 0.009f) * (1f - age / 1.6f)
                }
                line.alpha = (255 * ((0.17f + light) * (1f - u).pow(0.8f) * appear * (1f - 0.3f * near)).coerceIn(0f, 1f)).toInt()
                line.strokeWidth = (1.1f + 0.9f * light.coerceAtMost(1f)).dp.toPx() / scale
                c.drawPath(ring, line)
            }
            c.restore()
        }

        // Le bas de l'écran reste au texte.
        val fade = size.height * 0.4f
        drawRect(Brush.verticalGradient(listOf(loginBackground.copy(alpha = 0f), loginBackground), fade, size.height * 0.64f), Offset(0f, fade), Size(size.width, size.height - fade))

        drawIntoCanvas { canvas ->
            val c = canvas.nativeCanvas
            c.save()
            c.translate(place.center.x, place.center.y); c.scale(scale, scale); c.translate(-SIDE / 2, -SIDE / 2)
            fill.shader = steel; fill.alpha = (255 * born).toInt()
            c.drawPath(mark, fill)
            // Un reflet traverse le « S » de temps en temps.
            val at = SIDE * ((t / 5f) % 1f * 3.2f - 0.6f)
            turn.setTranslate(at, at)
            shine.setLocalMatrix(turn)
            fill.shader = shine
            c.drawPath(mark, fill)
            c.restore()
        }
    }
}
