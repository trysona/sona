package fr.trysona.sona.ui

import android.graphics.Bitmap
import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import coil3.SingletonImageLoader
import coil3.compose.AsyncImage
import coil3.request.ImageRequest
import coil3.request.SuccessResult
import coil3.request.allowHardware
import coil3.toBitmap
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.max
import kotlin.math.min
import kotlin.math.sin

private val fallback = IntArray(16) { intArrayOf(0xFF1C1C22.toInt(), 0xFF121216.toInt(), 0xFF0C0C10.toInt(), 0xFF18181D.toInt())[(it / 8) * 2 + (it % 4) / 2] }

/** Les 16 couleurs de `ArtworkPalette.meshColors` : la pochette en grille 4 × 4, les cases grises teintées par la plus vive. */
fun meshColors(bitmap: Bitmap): IntArray {
    val small = Bitmap.createScaledBitmap(bitmap, 32, 32, true)
    val cells = Array(16) { i ->
        var r = 0; var g = 0; var b = 0
        for (y in 0 until 8) for (x in 0 until 8) {
            val p = small.getPixel(i % 4 * 8 + x, i / 4 * 8 + y)
            r += p shr 16 and 0xFF; g += p shr 8 and 0xFF; b += p and 0xFF
        }
        FloatArray(3).also { android.graphics.Color.RGBToHSV(r / 64, g / 64, b / 64, it) }
    }
    val vivid = cells.maxBy { it[1] * it[2] }
    return IntArray(16) { i ->
        val c = cells[i]
        var hue = c[0]
        var sat = min(1f, c[1] * 1.2f)
        if (c[1] < 0.25f && vivid[1] > 0.35f) { hue = vivid[0]; sat = max(sat, vivid[1] * 0.45f) }
        android.graphics.Color.HSVToColor(floatArrayOf(hue, sat, c[2].coerceIn(0.14f, 0.62f)))
    }
}

@Composable
fun rememberMesh(url: String?): IntArray {
    val context = LocalContext.current
    return produceState(fallback, url) {
        if (url.isNullOrBlank()) { value = fallback; return@produceState }
        val result = SingletonImageLoader.get(context).execute(ImageRequest.Builder(context).data(url).size(96).allowHardware(false).build())
        (result as? SuccessResult)?.image?.toBitmap()?.let { value = meshColors(it) }
    }.value
}

/** Positions des 16 points à l'instant `t` : coins fixes, bords qui glissent, intérieur qui dérive (`LivingBackground.points`). */
fun meshPoints(t: Float, energy: Float): FloatArray {
    val amplitude = 0.085f + 0.06f * energy
    val out = FloatArray(32)
    for (row in 0..3) for (column in 0..3) {
        val seed = (row * 4 + column).toFloat()
        var x = column / 3f
        var y = row / 3f
        if (column != 0 && column != 3) x += amplitude * sin(t * (0.21f + 0.031f * seed) + seed * 1.7f)
        if (row != 0 && row != 3) y += amplitude * cos(t * (0.17f + 0.027f * seed) + seed * 2.3f)
        out[(row * 4 + column) * 2] = x
        out[(row * 4 + column) * 2 + 1] = y
    }
    return out
}

/** Respiration sur le tempo : attaque rapide, retombée lente (`PulseFollower`, sans mesure du son). */
class Pulse {
    private var smoothed = 0f
    private var last = 0f
    fun energy(t: Float, tempo: Double?): Float {
        val elapsed = (t - last).coerceIn(0f, 0.1f)
        last = t
        val target = if (tempo != null && tempo > 40) (0.22f * (0.5f + 0.5f * cos(2 * PI * ((t * tempo / 60) % 1.0))).toFloat()) else 0f
        val rate = if (target > smoothed) 16f else 3.5f
        smoothed += (target - smoothed) * min(1f, rate * elapsed)
        return smoothed
    }
}

/** Horloge d'animation en secondes, arrêtée en pause ou avec « Réduire les animations ». */
@Composable
fun rememberSeconds(running: Boolean): State<Long> {
    val clock = remember { mutableLongStateOf(0L) }
    val active by rememberUpdatedState(running && !reduceMotion())
    LaunchedEffect(active) {
        if (!active) return@LaunchedEffect
        var last = withFrameNanos { it }
        while (true) withFrameNanos { now -> clock.longValue += (now - last) / 1_000_000; last = now }
    }
    return clock
}

private const val W = 36
private const val H = 72
private const val STEP = 12

/**
 * Le fond vivant du lecteur : un dégradé maillé 4 × 4 aux couleurs de la pochette, qui dérive et bat sur le tempo.
 * Dessiné en petit (36 × 72) puis étiré : lisse, peu coûteux et identique sur tous les Android.
 */
@Composable
fun LivingBackground(colors: IntArray, playing: Boolean, tempo: Double?, modifier: Modifier = Modifier) {
    val ms by rememberSeconds(playing)
    val pulse = remember { Pulse() }
    val frame = remember { Bitmap.createBitmap(W, H, Bitmap.Config.ARGB_8888) }
    val canvas = remember { android.graphics.Canvas(frame) }
    val verts = remember { FloatArray((STEP + 1) * (STEP + 1) * 2) }
    val tint = remember { IntArray((STEP + 1) * (STEP + 1)) }
    val from = remember { IntArray(16).also { colors.copyInto(it) } }
    val shown = remember { IntArray(16).also { colors.copyInto(it) } }
    val fade = remember { androidx.compose.animation.core.Animatable(1f) }
    LaunchedEffect(colors) { shown.copyInto(from); fade.snapTo(0f); fade.animateTo(1f, tween(900)) }
    Canvas(modifier.fillMaxSize().background(Color.Black)) {
        val t = ms / 1000f
        val energy = if (playing) pulse.energy(t, tempo) else 0f
        for (i in 0..15) shown[i] = androidx.core.graphics.ColorUtils.blendARGB(from[i], colors[i], fade.value)
        val points = meshPoints(t, energy)
        // Chaque case de la grille est découpée en 4 × 4 : couleurs et positions interpolées.
        for (j in 0..STEP) for (i in 0..STEP) {
            val u = i * 3f / STEP; val v = j * 3f / STEP
            val c = min(u.toInt(), 2); val r = min(v.toInt(), 2)
            val fu = u - c; val fv = v - r
            val a = r * 4 + c; val b = a + 1; val d = a + 4; val e = d + 1
            fun mix(p: Int, q: Int, k: Float) = androidx.core.graphics.ColorUtils.blendARGB(p, q, k)
            val n = j * (STEP + 1) + i
            tint[n] = mix(mix(shown[a], shown[b], fu), mix(shown[d], shown[e], fu), fv)
            for (axis in 0..1) {
                val top = points[a * 2 + axis] * (1 - fu) + points[b * 2 + axis] * fu
                val bottom = points[d * 2 + axis] * (1 - fu) + points[e * 2 + axis] * fu
                verts[n * 2 + axis] = (top * (1 - fv) + bottom * fv) * if (axis == 0) W else H
            }
        }
        canvas.drawBitmapMesh(solid, STEP, STEP, verts, 0, tint, 0, null)
        val grow = 1 + 0.03f * energy
        val size = IntSize((this.size.width * grow).toInt(), (this.size.height * grow).toInt())
        drawImage(frame.asImageBitmap(), dstSize = size, dstOffset = androidx.compose.ui.unit.IntOffset((this.size.width.toInt() - size.width) / 2, (this.size.height.toInt() - size.height) / 2), filterQuality = FilterQuality.Medium)
        // Voile sombre pour le texte blanc, un peu levé sur les temps forts.
        drawRect(Color.Black.copy(alpha = 0.3f - 0.1f * energy))
    }
}

/** Support blanc du maillage : seules les couleurs des sommets se voient. */
internal val solid: Bitmap by lazy { Bitmap.createBitmap(2, 2, Bitmap.Config.ARGB_8888).apply { eraseColor(android.graphics.Color.WHITE) } }

/**
 * La pochette immersive : pleine largeur, un peu plus haute que large, sous la barre d'état, fondue vers le bas dans le
 * fond vivant. Elle zoome et dérive sans fin pendant la lecture, et gonfle sur le tempo (`ImmersiveArtwork`).
 */
@Composable
fun ImmersiveArtwork(url: String?, playing: Boolean, tempo: Double?, modifier: Modifier = Modifier) {
    val ms by rememberSeconds(playing)
    val pulse = remember { Pulse() }
    Box(
        modifier.fillMaxWidth().aspectRatio(1f / 1.15f)
            .graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }
            .drawWithContent {
                drawContent()
                drawRect(Brush.verticalGradient(0f to Color.Black, 0.6f to Color.Black, 1f to Color.Transparent), blendMode = BlendMode.DstIn)
            },
    ) {
        Crossfade(url, animationSpec = tween(600), label = "immersive") { shown ->
            AsyncImage(
                shown, null,
                Modifier.fillMaxSize().graphicsLayer {
                    val t = ms / 1000f
                    val bump = if (playing) pulse.energy(t, tempo) else 0f
                    val s = 1.08f + 0.03f * sin(t * 0.23f) + 0.04f * bump
                    scaleX = s; scaleY = s
                    translationX = 8.dp.toPx() * sin(t * 0.17f)
                    translationY = 6.dp.toPx() * cos(t * 0.21f)
                },
                contentScale = ContentScale.Crop,
            )
        }
        // Les boutons du haut restent lisibles sur une pochette claire.
        Box(Modifier.fillMaxWidth().height(150.dp).background(Brush.verticalGradient(listOf(Color.Black.copy(alpha = 0.45f), Color.Transparent))))
    }
}
