package fr.trysona.sona.ui

import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.scale
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.dp
import fr.trysona.sona.R

/**
 * Écran de démarrage animé (comme `LaunchSplashView`) : le logo se pose au milieu d'ondes qui se
 * propagent, le nom et l'accroche montent. Avec [leaving], le logo grossit et se fond pendant que
 * l'appli apparaît dessous.
 */
@Composable
fun SplashScreen(leaving: Boolean) {
    val t = rememberInfiniteTransition(label = "waves")
    val phase by t.animateFloat(0f, 1f, infiniteRepeatable(tween(2600, easing = LinearEasing), RepeatMode.Restart), label = "p")
    val glow by t.animateFloat(0.5f, 1f, infiniteRepeatable(tween(1800, easing = FastOutSlowInEasing), RepeatMode.Reverse), label = "g")
    val exit by androidx.compose.animation.core.animateFloatAsState(if (leaving) 1f else 0f, tween(900), label = "exit")
    Box(Modifier.fillMaxSize().background(Color.Black).alpha(1f - exit), contentAlignment = Alignment.Center) {
        Canvas(Modifier.fillMaxSize()) {
            val c = Offset(size.width / 2, size.height / 2 - 24.dp.toPx())
            drawCircle(Brush.radialGradient(listOf(Color.White.copy(alpha = 0.16f * glow), Color.Transparent), c, 200.dp.toPx()), 200.dp.toPx(), c)
            for (i in 0 until 3) {
                val p = (phase + i / 3f) % 1f
                drawCircle(Color.White.copy(alpha = 0.22f * (1f - p)), 60.dp.toPx() + 190.dp.toPx() * p, c, style = Stroke(1.5.dp.toPx()))
            }
        }
        Column(horizontalAlignment = Alignment.CenterHorizontally, modifier = Modifier.padding(bottom = 24.dp)) {
            Image(painterResource(R.drawable.launch_logo), null, Modifier.size(120.dp).scale(1f + exit * 2.5f))
            Text("Sona", style = Typo.hero, color = Tone.primary, modifier = Modifier.padding(top = 28.dp).alpha(1f - exit))
            Text("Ta musique, tes stats.", style = Typo.body, color = Tone.secondary, modifier = Modifier.padding(top = 6.dp).alpha(1f - exit))
        }
    }
}
