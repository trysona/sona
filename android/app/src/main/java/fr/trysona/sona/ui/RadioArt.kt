package fr.trysona.sona.ui

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.ColorMatrix
import androidx.compose.ui.graphics.Shadow
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.em
import coil3.compose.AsyncImage
import fr.trysona.sona.net.Prefs
import fr.trysona.sona.net.RadioStation
import kotlin.math.PI
import kotlin.math.cos

internal class RadioPixel(val x: Int, val y: Int, val opacity: Float)

/** Le motif d'une radio, en trois calques : même suite que `radioPixels` sur le site, chaque cover garde le sien. */
internal fun radioPixels(id: String): List<List<RadioPixel>> {
    var seed = id.fold(7u) { n, c -> n * 31u + c.code.toUInt() }.let { if (it == 0u) 1u else it }
    fun random(): Double {
        seed = seed xor (seed shl 13); seed = seed xor (seed shr 17); seed = seed xor (seed shl 5)
        return seed.toDouble() / 4294967296.0
    }
    val layers = List(3) { mutableListOf<RadioPixel>() }
    for (y in 0 until 5) for (x in 0 until 5) {
        if (random() < 0.3) continue
        layers[(random() * 3).toInt()] += RadioPixel(x, y, (0.05 + random() * random() * 0.5).toFloat())
    }
    return layers
}

private val mono = ColorFilter.colorMatrix(ColorMatrix().apply { setToSaturation(0f) })

/**
 * La cover d'une radio, la même que sur le site (`radioArt`) : un artiste de la station détouré en noir et blanc, le nom en
 * très grand, un motif de gros pixels qui respire, et le logo. Sans portrait (serveur sans modèle), le reste suffit.
 */
@Composable
fun RadioArt(radio: RadioStation, modifier: Modifier = Modifier) {
    val layers = remember(radio.id) { radioPixels(radio.id) }
    val words = remember(radio.title) { radio.title.split(Regex("\\s+")).filter { it.isNotBlank() } }
    val time by rememberInfiniteTransition(label = "pixels").animateFloat(0f, 1f, infiniteRepeatable(tween(4800, easing = LinearEasing), RepeatMode.Restart), label = "pixels")
    BoxWithConstraints(modifier.background(Color(0xFF0C0C0E)).clipToBounds()) {
        val side = maxWidth
        // La taille suit le mot le plus long pour qu'aucun ne déborde ; elle ignore le réglage de taille du téléphone (c'est une image).
        val font = with(LocalDensity.current) { (side * minOf(0.21f, 1.12f / (words.maxOfOrNull { it.length } ?: 1))).toSp() }
        Text(
            words.joinToString("\n") { it.uppercase() }, Modifier.padding(start = side * 0.07f, top = side * 0.07f), softWrap = false,
            style = TextStyle(color = Color.White, fontSize = font, lineHeight = 0.92.em, letterSpacing = (-0.04).em, fontWeight = FontWeight.Black, shadow = Shadow(Color.Black.copy(alpha = 0.55f), Offset(0f, 4f), 24f)),
        )
        // Le portrait passe devant le titre et derrière les carrés.
        AsyncImage(
            "${Prefs.baseUrl}/radios/${android.net.Uri.encode(radio.id)}/cover", null,
            Modifier.align(Alignment.BottomCenter).fillMaxWidth(0.84f).fillMaxHeight(0.66f), alignment = Alignment.BottomCenter,
            contentScale = ContentScale.Fit, colorFilter = mono,
        )
        Canvas(Modifier.fillMaxSize()) {
            val cell = size.width / 5
            layers.forEachIndexed { i, layer ->
                val breath = 0.45f - 0.25f * cos(2 * PI.toFloat() * (time + i / 3f))
                layer.forEach { p -> drawRoundRect(Color.White, Offset((p.x + 0.04f) * cell, (p.y + 0.04f) * cell), Size(0.92f * cell, 0.92f * cell), CornerRadius(0.07f * cell), alpha = p.opacity * breath) }
            }
        }
        Canvas(Modifier.align(Alignment.BottomStart).padding(side * 0.07f).size(side * 0.13f)) { drawPath(sonaMarkPath(size.width), Color.White) }
    }
}
