package fr.trysona.sona.ui

import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** Direction artistique d'iOS : noir profond, blanc, gris par transparence ; la couleur vient des pochettes. */
object Tone {
    val background = Color.Black
    val surface = Color.White.copy(alpha = 0.07f)
    val surfaceStrong = Color.White.copy(alpha = 0.12f)
    val separator = Color.White.copy(alpha = 0.08f)
    val primary = Color.White
    val secondary = Color.White.copy(alpha = 0.6f)
    val tertiary = Color.White.copy(alpha = 0.45f)
    val danger = Color(0xFFFF6B6B)
    /** Le bleu de Sona : onglet choisi, liens. */
    val accent = Color(0xFF3B9BFF)
}

object Typo {
    val hero = TextStyle(fontSize = 40.sp, fontWeight = FontWeight.Bold, letterSpacing = (-0.8).sp)
    val largeTitle = TextStyle(fontSize = 32.sp, fontWeight = FontWeight.Bold, letterSpacing = (-0.6).sp)
    /** Grand titre d'un onglet. */
    val page = TextStyle(fontSize = 34.sp, fontWeight = FontWeight.Bold, letterSpacing = (-0.8).sp)
    val tileTitle = TextStyle(fontSize = 14.sp, fontWeight = FontWeight.Medium)
    val tileSubtitle = TextStyle(fontSize = 14.sp)
    val title = TextStyle(fontSize = 22.sp, fontWeight = FontWeight.Bold)
    val headline = TextStyle(fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
    val body = TextStyle(fontSize = 16.sp)
    val rowTitle = TextStyle(fontSize = 16.sp, fontWeight = FontWeight.Medium)
    val rowSubtitle = TextStyle(fontSize = 14.sp)
    val caption = TextStyle(fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
}

private val scheme: ColorScheme = darkColorScheme(
    primary = Color.White, onPrimary = Color.Black, background = Color.Black, onBackground = Color.White,
    surface = Color.Black, onSurface = Color.White, surfaceVariant = Color(0xFF161616), onSurfaceVariant = Color.White.copy(alpha = 0.6f),
    error = Tone.danger,
)

@Composable
fun SonaTheme(content: @Composable () -> Unit) = MaterialTheme(colorScheme = scheme, content = content)

/** Bouton « pilule » (principal : blanc plein ; secondaire : gris translucide), comme `PillButton`. */
@Composable
fun PillButton(
    title: String, onClick: () -> Unit, modifier: Modifier = Modifier,
    icon: ImageVector? = null, secondary: Boolean = false, loading: Boolean = false, enabled: Boolean = true,
) {
    androidx.compose.material3.Button(
        onClick = onClick, enabled = enabled && !loading, shape = CircleShape,
        modifier = modifier.fillMaxWidth().height(52.dp),
        colors = ButtonDefaults.buttonColors(
            containerColor = if (secondary) Tone.surfaceStrong else Color.White,
            contentColor = if (secondary) Color.White else Color.Black,
            disabledContainerColor = Tone.surface, disabledContentColor = Tone.tertiary,
        ),
    ) {
        if (loading) CircularProgressIndicator(Modifier.height(20.dp).width(20.dp), strokeWidth = 2.dp, color = if (secondary) Color.White else Color.Black)
        else Row(verticalAlignment = Alignment.CenterVertically) {
            if (icon != null) { Icon(icon, null, Modifier.height(20.dp)); Spacer(Modifier.width(8.dp)) }
            androidx.compose.animation.AnimatedContent(title, label = "title", transitionSpec = {
                (androidx.compose.animation.slideInVertically { it } + androidx.compose.animation.fadeIn()) togetherWith (androidx.compose.animation.slideOutVertically { -it } + androidx.compose.animation.fadeOut())
            }) { Text(it, style = Typo.headline) }
        }
    }
}

@Composable
fun LinkButton(title: String, onClick: () -> Unit, modifier: Modifier = Modifier) =
    TextButton(onClick, modifier.padding(top = 4.dp)) { Text(title, color = Tone.secondary, style = Typo.rowSubtitle) }
