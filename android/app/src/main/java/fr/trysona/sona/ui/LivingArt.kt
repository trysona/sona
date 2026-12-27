package fr.trysona.sona.ui

import android.graphics.Bitmap
import androidx.compose.foundation.Canvas
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotateRad
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.unit.IntSize
import androidx.core.graphics.ColorUtils
import fr.trysona.sona.player.ArtMotif
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.floor
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.sin

/** Met en pause tous les visuels animés : lecteur plein écran ouvert par-dessus, ils tourneraient pour rien. */
val LocalArtPaused = compositionLocalOf { false }

fun hex(value: Int) = Color(value or (0xFF shl 24))
val List<Int>.colors: List<Color> get() = map(::hex)

/** L'horloge commune : 30 images par seconde quand le visuel est à l'écran, zéro sinon (page quittée, appli en arrière-plan, animations réduites). */
@Composable
private fun rememberArtTime(moves: Boolean): State<Float> {
    val time = remember { mutableFloatStateOf(if (moves) (System.currentTimeMillis() % 600_000) / 1000f else 4f) }
    val running = moves && !LocalArtPaused.current && !reduceMotion()
    LaunchedEffect(running) {
        if (!running) return@LaunchedEffect
        var last = withFrameNanos { it }
        while (true) withFrameNanos { now -> val d = (now - last) / 1e9f; if (d >= 0.031f) { time.floatValue += min(d, 0.1f); last = now } }
    }
    return time
}

/** Un visuel dessiné et animé en direct ; [colors] : fond (haut, bas), puis les deux teintes du dessin (mêmes calculs que `LivingArt.swift`). */
@Composable
fun LivingArt(motif: ArtMotif, colors: List<Color>, modifier: Modifier = Modifier, moves: Boolean = true) {
    val time by rememberArtTime(moves)
    val path = remember { Path() }
    Canvas(modifier.clipToBounds()) { ArtPainter(this, time.toDouble(), colors, path).paint(motif) }
}

private const val CELLS = 12

/** Un dégradé maillé qui ondule lentement (playlists sur mesure, bilan de l'année) ; [colors] : 9 couleurs, ligne par ligne. */
@Composable
fun LivingMesh(colors: List<Int>, modifier: Modifier = Modifier, moves: Boolean = true) {
    val time by rememberArtTime(moves)
    val frame = remember { Bitmap.createBitmap(48, 64, Bitmap.Config.ARGB_8888) }
    val canvas = remember { android.graphics.Canvas(frame) }
    val verts = remember { FloatArray((CELLS + 1) * (CELLS + 1) * 2) }
    val argb = remember(colors) { colors.map { it or (0xFF shl 24) } }
    // Les couleurs ne bougent pas dans la grille : calculées une fois.
    val tint = remember(colors) {
        IntArray((CELLS + 1) * (CELLS + 1)) { n ->
            val u = (n % (CELLS + 1)) * 2f / CELLS; val v = (n / (CELLS + 1)) * 2f / CELLS
            val c = min(u.toInt(), 1); val r = min(v.toInt(), 1)
            fun ease(k: Float) = k * k * (3 - 2 * k)
            val a = r * 3 + c
            ColorUtils.blendARGB(ColorUtils.blendARGB(argb[a], argb[a + 1], ease(u - c)), ColorUtils.blendARGB(argb[a + 3], argb[a + 4], ease(u - c)), ease(v - r))
        }
    }
    Canvas(modifier.clipToBounds()) {
        fun wave(speed: Float, phase: Float, amount: Float) = sin(time * speed + phase) * amount
        val points = floatArrayOf(
            0f, 0f, 0.5f + wave(0.42f, 0f, 0.18f), 0f, 1f, 0f,
            0f, 0.5f + wave(0.37f, 1.2f, 0.18f), 0.5f + wave(0.5f, 2.1f, 0.22f), 0.5f + wave(0.44f, 0.7f, 0.2f), 1f, 0.5f + wave(0.4f, 3.4f, 0.18f),
            0f, 1f, 0.5f + wave(0.35f, 4.2f, 0.18f), 1f, 1f, 1f,
        )
        for (j in 0..CELLS) for (i in 0..CELLS) {
            val u = i * 2f / CELLS; val v = j * 2f / CELLS
            val c = min(u.toInt(), 1); val r = min(v.toInt(), 1)
            val fu = u - c; val fv = v - r; val a = r * 3 + c; val n = j * (CELLS + 1) + i
            for (axis in 0..1) {
                val top = points[a * 2 + axis] * (1 - fu) + points[(a + 1) * 2 + axis] * fu
                val bottom = points[(a + 3) * 2 + axis] * (1 - fu) + points[(a + 4) * 2 + axis] * fu
                verts[n * 2 + axis] = (top * (1 - fv) + bottom * fv) * if (axis == 0) frame.width else frame.height
            }
        }
        canvas.drawBitmapMesh(solid, CELLS, CELLS, verts, 0, tint, 0, null)
        drawImage(frame.asImageBitmap(), dstSize = IntSize(size.width.toInt() + 1, size.height.toInt() + 1), filterQuality = FilterQuality.High)
    }
}

private class ArtPainter(private val d: DrawScope, private val t: Double, colors: List<Color>, private val path: Path) {
    private val w = d.size.width.toDouble(); private val h = d.size.height.toDouble()
    private val side = min(w, h)
    private val top = colors[0]; private val bottom = colors[1]
    private val ink = colors[2]; private val glow = colors[3]
    private fun at(x: Double, y: Double) = Offset(x.toFloat(), y.toFloat())
    private fun Color.k(a: Double) = copy(alpha = a.coerceIn(0.0, 1.0).toFloat())
    private fun disc(color: Color, x: Double, y: Double, r: Double) = d.drawCircle(color, r.toFloat(), at(x, y))

    fun paint(motif: ArtMotif) {
        d.drawRect(Brush.linearGradient(listOf(top, bottom), Offset.Zero, at(w, h)))
        when (motif) {
            ArtMotif.Beams -> beams(); ArtMotif.Pulse -> pulse(); ArtMotif.Breath -> breath(); ArtMotif.Heart -> heart(); ArtMotif.Sun -> sun()
            ArtMotif.Bars -> bars(); ArtMotif.Waves -> waves(); ArtMotif.Road -> road(); ArtMotif.Embers -> embers(); ArtMotif.Stripes -> stripes()
        }
    }

    /** Faisceaux qui balaient depuis un coin (Découverte). */
    private fun beams() {
        val x0 = -w * 0.08; val y0 = h * 1.06; val reach = hypot(w, h) * 1.4; val count = 10
        fun edge(i: Int) = -PI / 2 * i / count + 0.05 * sin(t * 0.55 + i * 0.9)
        for (i in 0 until count) {
            path.rewind(); path.moveTo(x0.toFloat(), y0.toFloat())
            for (a in listOf(edge(i), edge(i + 1))) path.lineTo((x0 + reach * cos(a)).toFloat(), (y0 + reach * sin(a)).toFloat())
            path.close()
            val light = 0.5 + 0.5 * sin(t * 0.8 - i * 0.75)
            val (near, far) = if (i % 2 == 0) ink to glow else glow to ink
            d.drawPath(path, Brush.linearGradient(listOf(near.k(0.18 + 0.72 * light), far.k(0.06 + 0.4 * light)), at(x0, y0), at(w, 0.0)))
        }
    }

    /** Ondes qui partent du centre (Ta station). */
    private fun pulse() {
        val cx = w / 2; val cy = h * 0.42; val count = 7
        for (i in 0 until count) {
            val p = (i + t * 0.45) % count / count
            val r = side * (0.12 + 0.75 * p)
            disc((if (i % 2 == 0) ink else glow).k(0.22 * (1 - p)), cx, cy, r)
            d.drawCircle(Color.White.k(0.75 * (1 - p)), r.toFloat(), at(cx, cy), style = Stroke((side * 0.012).toFloat()))
        }
        disc(Color.White, cx, cy, side * (0.105 + 0.012 * sin(t * 2.8)))
    }

    /** Pétales qui respirent (Détente). */
    private fun breath() {
        val open = 0.5 + 0.5 * sin(t * 0.75); val petals = 8
        val long = side * (0.3 + 0.09 * open); val wide = side * (0.09 + 0.075 * open)
        val box = Size((wide * 2).toFloat(), (long * 2).toFloat())
        d.translate((w / 2).toFloat(), (h * 0.42).toFloat()) {
            for (i in 0 until petals) rotateRad((i * PI / petals + t * 0.06).toFloat(), Offset.Zero) {
                drawOval(ink.k(0.1), at(-wide, -long), box)
                drawOval(ink.k(0.85), at(-wide, -long), box, style = Stroke(max(3.0, side * 0.009).toFloat()))
            }
        }
    }

    /** Cœurs qui s'éloignent (Mélancolie). */
    private fun heart() {
        val count = 6
        for (i in count - 1 downTo 0) {
            val p = (i + t * 0.32) % count / count
            val half = side * (0.08 + 0.52 * p)
            path.rewind()
            for (step in 0..60) {
                val a = step / 60.0 * 2 * PI
                val x = w / 2 + half * sin(a).pow(3)
                val y = h * 0.42 - half * (13 * cos(a) - 5 * cos(2 * a) - 2 * cos(3 * a) - cos(4 * a)) / 16
                if (step == 0) path.moveTo(x.toFloat(), y.toFloat()) else path.lineTo(x.toFloat(), y.toFloat())
            }
            path.close()
            d.drawPath(path, ink.k(0.16 * (1 - p)))
            d.drawPath(path, ink.k(0.95 * (1 - p)), style = Stroke((side * 0.013).toFloat(), join = StrokeJoin.Round))
        }
    }

    /** Soleil qui tourne (Bonne humeur). */
    private fun sun() {
        val cx = w / 2; val cy = h * 0.42; val rays = 16
        for (i in 0 until rays) {
            val a = i / rays.toDouble() * 2 * PI + t * 0.16
            val inner = side * 0.21; val outer = side * (if (i % 2 == 0) 0.4 else 0.32) + side * 0.02 * sin(t * 1.6 + i)
            d.drawLine(ink.k(0.9), at(cx + inner * cos(a), cy + inner * sin(a)), at(cx + outer * cos(a), cy + outer * sin(a)), (side * 0.028).toFloat(), StrokeCap.Round)
        }
        disc(ink, cx, cy, side * 0.15)
    }

    /** Égaliseur (Énergie, Sport). */
    private fun bars() {
        val count = 9; val gap = w / count
        for (i in 0 until count) {
            val tall = h * (0.1 + 0.46 * abs(sin(t * (1.7 + 0.23 * (i % 4)) + i * 0.8)))
            val y = h * 0.42 - tall / 2
            d.drawRoundRect(
                Brush.verticalGradient(listOf(ink, glow), y.toFloat(), (y + tall).toFloat()), at(gap * (i + 0.2), y),
                Size((gap * 0.6).toFloat(), tall.toFloat()), CornerRadius((gap * 0.3).toFloat()),
            )
        }
    }

    /** Lignes d'eau (Concentration, acoustique). */
    private fun waves() {
        val count = 9
        for (i in 0 until count) {
            val depth = i / (count - 1.0); val base = h * (0.14 + 0.62 * depth)
            path.rewind()
            for (step in 0..40) {
                val x = step / 40.0
                val y = base + h * 0.035 * sin(x * 7 + t * (0.5 + 0.35 * depth) + i * 0.7) * (0.5 + 0.5 * sin(t * 0.3 + i))
                if (step == 0) path.moveTo(0f, y.toFloat()) else path.lineTo((w * x).toFloat(), y.toFloat())
            }
            d.drawPath(path, ink.k(0.35 + 0.6 * depth), style = Stroke(max(3.0, side * 0.01).toFloat()))
        }
    }

    /** Route qui défile (Roadtrip). */
    private fun road() {
        val horizon = h * 0.44; val disc = side * 0.2
        disc(glow, w / 2, horizon - disc * 0.15, disc)
        d.drawRect(bottom, at(0.0, horizon), Size(w.toFloat(), (h - horizon).toFloat()))
        fun quad(color: Color, vararg p: Double) {
            path.rewind(); path.moveTo(p[0].toFloat(), p[1].toFloat())
            for (i in 2 until p.size step 2) path.lineTo(p[i].toFloat(), p[i + 1].toFloat())
            path.close(); d.drawPath(path, color)
        }
        quad(Color.Black.k(0.45), w * 0.49, horizon, w * 0.51, horizon, w * 1.02, h, -w * 0.02, h)
        val count = 7
        for (i in 0 until count) {
            val near = (i + t * 1.1) % count / count
            fun y(p: Double) = horizon + (h - horizon) * p * p
            val half = w * 0.022 * near; val a = y(near); val b = y(near + 0.055)
            quad(ink.k(0.35 + 0.65 * near), w / 2 - half * 0.8, a, w / 2 + half * 0.8, a, w / 2 + half, b, w / 2 - half, b)
        }
    }

    /** Braises qui montent (Au coin du feu). */
    private fun embers() {
        val heat = 0.55 + 0.08 * sin(t * 3.1) + 0.05 * sin(t * 7.3)
        d.drawRect(Brush.radialGradient(listOf(glow.k(0.95), ink.k(0.35), Color.Transparent), at(w / 2, h * 0.98), (h * heat * 1.25).toFloat()))
        for (i in 0 until 34) {
            // Une suite fixe par braise : place, vitesse et taille ne changent pas d'une image à l'autre.
            val seed = i * 12.9898
            val place = abs(sin(seed) * 43758.5453) % 1
            val rise = (t * (0.06 + 0.09 * abs(sin(seed * 1.7))) + place * 3) % 1
            disc(ink.k(0.9 * (1 - rise)), w * (0.12 + 0.76 * place) + w * 0.05 * sin(t * 0.9 + seed), h * (1 - rise), side * (0.006 + 0.012 * abs(cos(seed))) * (1 - 0.5 * rise))
        }
    }

    /** Bandes lumineuses des classements : elles glissent sans fin vers la droite pendant qu'une lumière les traverse. */
    private fun stripes() {
        val count = 9; val band = w / count
        val travel = t * 0.16; val slid = floor(travel)
        for (i in -1 until count) {
            val light = 0.5 + 0.5 * sin(t * 0.9 - (i - slid) * 0.62)
            val box = Rect(at(band * (i + travel - slid), 0.0), Size((band + 1).toFloat(), h.toFloat()))
            d.drawRect(Brush.verticalGradient(listOf(ink.k(0.06 + 0.54 * light), glow.k(0.03 + 0.4 * light))), box.topLeft, box.size)
        }
    }
}
