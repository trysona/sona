package fr.sona.tv

import android.content.Context
import android.graphics.Bitmap
import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.ColorMatrix
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.core.graphics.drawable.toBitmap
import coil.imageLoader
import coil.request.ImageRequest
import coil.request.SuccessResult
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

private const val SIDE = 48

/**
 * Le fond immersif du lecteur : la pochette, très floue, qui dérive lentement. Le flou est calculé une fois sur
 * une miniature (il marche ainsi sur toutes les versions d'Android et ne coûte presque rien à l'affichage).
 * GTA VI garde son coucher de soleil, Archive passe la pochette presque en noir et blanc.
 */
@Composable
fun Backdrop(coverUrl: String?, tint: Color, modifier: Modifier = Modifier) {
    val look = LocalLook.current
    val context = LocalContext.current
    // La pochette précédente reste à l'écran le temps de préparer la suivante, puis fondu.
    val art by produceState<ImageBitmap?>(null, coverUrl) {
        value = coverUrl?.let { url -> withContext(Dispatchers.IO) { runCatching { blurred(context, url) }.getOrNull() } }
    }
    Box(modifier.background(look.background)) {
        if (look.id == ThemeId.Gta && look.backgroundBrush != null) {
            Box(Modifier.fillMaxSize().background(look.backgroundBrush))
        } else {
            Box(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(tint, look.background))))
            val drift = rememberInfiniteTransition(label = "drift")
            val slow by drift.animateFloat(0f, 1f, infiniteRepeatable(tween(26_000, easing = LinearEasing), RepeatMode.Reverse), label = "slow")
            val other by drift.animateFloat(1f, 0f, infiniteRepeatable(tween(37_000, easing = LinearEasing), RepeatMode.Reverse), label = "other")
            val filter = ColorFilter.colorMatrix(ColorMatrix().apply { setToSaturation(if (look.id == ThemeId.Archive) 0.15f else 1.5f) })
            Crossfade(art, animationSpec = tween(900), label = "art") { bitmap ->
                if (bitmap != null) {
                    Box(Modifier.fillMaxSize()) {
                        Image(
                            bitmap, null, Modifier.fillMaxSize().graphicsLayer {
                                scaleX = 1.3f + 0.15f * slow
                                scaleY = scaleX
                                rotationZ = -6f + 12f * slow
                                translationX = size.width * 0.04f * (slow - 0.5f)
                            },
                            contentScale = ContentScale.Crop, colorFilter = filter, filterQuality = FilterQuality.Low,
                        )
                        // Un second calque à l'envers : les couleurs se mêlent et bougent sans se répéter.
                        Image(
                            bitmap, null, Modifier.fillMaxSize().graphicsLayer {
                                scaleX = -(1.5f + 0.2f * other)
                                scaleY = -scaleX
                                translationY = size.height * 0.08f * (other - 0.5f)
                                alpha = 0.45f
                            },
                            contentScale = ContentScale.Crop, colorFilter = filter, filterQuality = FilterQuality.Low,
                        )
                    }
                }
            }
        }
        // Voile : le texte reste lisible quelle que soit la pochette.
        val veil = when (look.id) {
            ThemeId.Gta -> 0.35f
            ThemeId.Archive -> 0.68f
            ThemeId.Sona -> 0.52f
        }
        Box(
            Modifier.fillMaxSize().background(
                Brush.verticalGradient(0f to Color.Black.copy(alpha = veil), 0.55f to Color.Black.copy(alpha = veil + 0.06f), 1f to Color.Black.copy(alpha = 0.86f)),
            ),
        )
    }
}

private suspend fun blurred(context: Context, url: String): ImageBitmap? {
    val request = ImageRequest.Builder(context).data(url).allowHardware(false).size(SIDE).build()
    val source = (context.imageLoader.execute(request) as? SuccessResult)?.drawable?.toBitmap() ?: return null
    val small = Bitmap.createScaledBitmap(source, SIDE, SIDE, true)
    val pixels = IntArray(SIDE * SIDE)
    small.getPixels(pixels, 0, SIDE, 0, 0, SIDE, SIDE)
    // Trois passes de flou en boîte, à l'horizontale puis à la verticale.
    repeat(3) {
        blurLines(pixels, step = 1, stride = SIDE)
        blurLines(pixels, step = SIDE, stride = 1)
    }
    return Bitmap.createBitmap(pixels, SIDE, SIDE, Bitmap.Config.ARGB_8888).asImageBitmap()
}

private fun blurLines(pixels: IntArray, step: Int, stride: Int, radius: Int = 4) {
    val line = IntArray(SIDE)
    for (row in 0 until SIDE) {
        val origin = row * stride
        for (i in 0 until SIDE) line[i] = pixels[origin + i * step]
        for (i in 0 until SIDE) {
            var r = 0
            var g = 0
            var b = 0
            for (k in -radius..radius) {
                val c = line[(i + k).coerceIn(0, SIDE - 1)]
                r += (c shr 16) and 0xFF
                g += (c shr 8) and 0xFF
                b += c and 0xFF
            }
            val n = radius * 2 + 1
            pixels[origin + i * step] = (0xFF shl 24) or ((r / n) shl 16) or ((g / n) shl 8) or (b / n)
        }
    }
}
