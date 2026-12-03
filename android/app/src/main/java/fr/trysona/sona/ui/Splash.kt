package fr.trysona.sona.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.LinearOutSlowInEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.BlurredEdgeTreatment
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.blur
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.scale
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.math.sin

private val easeInOut = CubicBezierEasing(0.42f, 0f, 0.58f, 1f)

/** Ressort décrit comme sur iOS (`response`, `dampingFraction`). */
private fun iosSpring(response: Float, damping: Float) = spring<Float>(dampingRatio = damping, stiffness = (6.2832f / response).let { it * it })

/**
 * Écran de démarrage, porté de `LaunchSplashView` : le « S » prend le relais de l'écran de lancement système (même fond noir,
 * même taille), grossit au milieu d'ondes qui se propagent, puis le nom et l'accroche montent. Avec [leaving], tout grandit,
 * se floute et se fond pendant que l'appli apparaît dessous.
 */
@Composable
fun SplashScreen(leaving: Boolean) {
    val t by elapsedSeconds()
    val swell = remember { Animatable(0f) }
    val title = remember { Animatable(0f) }
    val tagline = remember { Animatable(0f) }
    LaunchedEffect(Unit) {
        launch { delay(350); swell.animateTo(1f, iosSpring(1.1f, 0.78f)) }
        launch { delay(900); title.animateTo(1f, iosSpring(0.8f, 0.82f)) }
        launch { delay(1300); tagline.animateTo(1f, tween(700, easing = LinearOutSlowInEasing)) }
    }
    val exit by animateFloatAsState(if (leaving) 1f else 0f, tween(900, easing = easeInOut), label = "exit")

    Box(
        Modifier.fillMaxSize().scale(1f + 0.35f * exit).blur((14 * exit).dp, BlurredEdgeTreatment.Unbounded).alpha(1f - exit).background(Color.Black),
        contentAlignment = Alignment.Center,
    ) {
        Canvas(Modifier.fillMaxSize()) {
            // Lueur douce qui respire derrière le logo.
            val breathe = 0.5f + 0.5f * sin(t * 1.6f)
            drawCircle(Brush.radialGradient(listOf(Color.White.copy(alpha = 0.10f + 0.05f * breathe), Color.Transparent), center, 280.dp.toPx()), 280.dp.toPx(), center)
            // Ondes concentriques, comme une onde sonore.
            val appear = ((t - 0.3f) / 0.8f).coerceIn(0f, 1f)
            for (i in 0 until 4) {
                val phase = (t * 0.5f + i * 0.25f) % 1f
                drawCircle(Color.White.copy(alpha = (1f - phase) * 0.2f * appear), (110 + 380 * phase).dp.toPx() / 2, center, style = Stroke(1.2.dp.toPx()))
            }
        }
        SonaLogo(72.dp, Modifier.scale(1f + 0.6f * swell.value), live = true, drawIn = 0f)
        Column(Modifier.offset(y = 150.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Text(
                "Sona", style = TextStyle(fontSize = 46.sp, fontWeight = FontWeight.Bold, letterSpacing = (-1).sp), color = Tone.primary,
                modifier = Modifier.offset(y = (14 * (1f - title.value)).dp).blur((6 * (1f - title.value)).coerceAtLeast(0f).dp, BlurredEdgeTreatment.Unbounded)
                    .alpha(title.value.coerceIn(0f, 1f)),
            )
            Text(
                "Ta musique, tes amis, tes stats.", style = TextStyle(fontSize = 16.sp, fontWeight = FontWeight.Medium), color = Tone.secondary,
                modifier = Modifier.padding(top = 10.dp).offset(y = (10 * (1f - tagline.value)).dp).alpha(tagline.value),
            )
        }
        LoadingBar(Modifier.align(Alignment.BottomCenter).padding(bottom = 70.dp).alpha(if (leaving) 0f else tagline.value))
    }
}

/** Barre fine dont un reflet va et vient : « ça charge », sans chiffre. */
@Composable
private fun LoadingBar(modifier: Modifier) {
    val x by rememberInfiniteTransition(label = "bar").animateFloat(0f, 1f, infiniteRepeatable(tween(900, easing = easeInOut), RepeatMode.Reverse), label = "x")
    Box(modifier.width(120.dp).height(3.dp).clip(CircleShape).background(Color.White.copy(alpha = 0.12f))) {
        Box(Modifier.offset(x = (120 * 0.65f * x).dp).width((120 * 0.35f).dp).fillMaxHeight().clip(CircleShape).background(Color.White.copy(alpha = 0.85f)))
    }
}
