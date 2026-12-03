package fr.trysona.sona.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Code
import androidx.compose.material.icons.filled.Forum
import androidx.compose.material.icons.filled.Key
import androidx.compose.material.icons.filled.Person
import androidx.compose.material.icons.filled.Sensors
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import fr.trysona.sona.auth.AuthManager
import fr.trysona.sona.net.Prefs
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.math.cos
import kotlin.math.sin

/**
 * Fond vivant (équivalent de `LivingBackground`, sans `MeshGradient` sur Android) : des taches de couleur qui dérivent
 * lentement, chacune à sa vitesse, sous un voile sombre.
 */
@Composable
fun LivingBackground(colors: List<Color>, modifier: Modifier = Modifier) {
    val t by elapsedSeconds()
    Canvas(modifier.fillMaxSize().background(colors[1])) {
        val spots = listOf(0.1f to 0.05f, 0.95f to 0.25f, 0.15f to 0.75f, 0.85f to 0.95f, 0.5f to 0.45f)
        spots.forEachIndexed { i, (x, y) ->
            val c = Offset(
                size.width * (x + 0.16f * sin(t * (0.21f + 0.031f * i * 3) + i * 1.7f)),
                size.height * (y + 0.10f * cos(t * (0.17f + 0.027f * i * 3) + i * 2.3f)),
            )
            val color = colors[listOf(0, 3, 2, 0, 3)[i]]
            val r = size.width * 0.95f
            drawCircle(Brush.radialGradient(listOf(color, color.copy(alpha = 0f)), c, r), r, c)
        }
        drawRect(Color.Black.copy(alpha = 0.18f))
    }
}

/** Apparition en cascade, comme `.reveal(n)`. */
@Composable
private fun Modifier.reveal(index: Int): Modifier {
    var shown by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) { delay(minOf(index, 8) * 60L); shown = true }
    val p by animateFloatAsState(if (shown) 1f else 0f, spring(dampingRatio = 0.9f, stiffness = 130f), label = "reveal")
    return this.alpha(p.coerceIn(0f, 1f)).padding(top = (8 * (1f - p)).coerceAtLeast(0f).dp)
}

@Composable
private fun Field(placeholder: String, value: String, onChange: (String) -> Unit, secure: Boolean = false, keyboard: KeyboardType = KeyboardType.Uri) {
    BasicTextField(
        value, onChange, Modifier.fillMaxWidth(), singleLine = true,
        textStyle = TextStyle(color = Color.White, fontSize = 16.sp), cursorBrush = SolidColor(Color.White),
        visualTransformation = if (secure) PasswordVisualTransformation() else VisualTransformation.None,
        keyboardOptions = KeyboardOptions(keyboardType = if (secure) KeyboardType.Password else keyboard, autoCorrectEnabled = false),
        decorationBox = { inner ->
            Box(Modifier.height(50.dp).clip(RoundedCornerShape(14.dp)).background(Tone.surfaceStrong).padding(horizontal = 16.dp), Alignment.CenterStart) {
                if (value.isEmpty()) Text(placeholder, color = Tone.tertiary, fontSize = 16.sp)
                inner()
            }
        },
    )
}

/** Premier écran, porté de `LoginView` : compte Sona (e-mail, Google, Discord, GitHub) ou Last.fm. */
@Composable
fun LoginScreen() {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val working by AuthManager.working.collectAsState()
    val error by AuthManager.error.collectAsState()
    val supabase by AuthManager.supabaseEnabled.collectAsState()
    val lastfm by AuthManager.lastfmEnabled.collectAsState()
    var email by remember { mutableStateOf("") }
    var password by remember { mutableStateOf("") }
    var showServer by remember { mutableStateOf(false) }
    var server by remember { mutableStateOf(Prefs.baseUrl) }
    var showToken by remember { mutableStateOf(false) }
    var token by remember { mutableStateOf("") }
    LaunchedEffect(Unit) { AuthManager.loadSupabaseConfig() }

    Box(Modifier.fillMaxSize()) {
        LivingBackground(listOf(Color(0xFF3A0D14), Color(0xFF14090C), Color(0xFF0B0B10), Color(0xFF24090F)))
        BoxWithConstraints(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding().imePadding()) {
            // Contenu calé en bas comme sur iOS ; défile quand le clavier ou un petit écran manque de place.
            Column(
                Modifier.verticalScroll(rememberScrollState()).heightIn(min = maxHeight).padding(horizontal = 28.dp).padding(top = 24.dp, bottom = 24.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp, Alignment.Bottom),
            ) {
                SonaLogo(72.dp, Modifier.reveal(0))
                Text("Sona", style = TextStyle(fontSize = 64.sp, fontWeight = FontWeight.Bold, letterSpacing = (-1.5).sp), color = Tone.primary, modifier = Modifier.reveal(1))
                Text("Ta musique, tes stats. Sur invitation.", style = TextStyle(fontSize = 20.sp, fontWeight = FontWeight.Medium), color = Tone.secondary, modifier = Modifier.reveal(2))
                Spacer(Modifier.height(12.dp))

                AnimatedVisibility(showServer) {
                    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                        Field("Adresse du serveur (https://…)", server, { server = it })
                        PillButton("Enregistrer", { Prefs.baseUrl = server; scope.launch { AuthManager.loadSupabaseConfig() } }, secondary = true)
                    }
                }
                if (supabase) {
                    Column(Modifier.reveal(3), verticalArrangement = Arrangement.spacedBy(10.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                        Field("Adresse e-mail", email, { email = it }, keyboard = KeyboardType.Email)
                        Field("Mot de passe", password, { password = it }, secure = true)
                        PillButton("Se connecter", { scope.launch { AuthManager.signIn(email, password) } }, icon = Icons.Filled.Person,
                            loading = working, enabled = email.isNotBlank() && password.isNotEmpty())
                        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            Provider("Google", Modifier.weight(1f), !working, { GoogleMark() }) { scope.launch { AuthManager.signIn("google", context) } }
                            Provider("Discord", Modifier.weight(1f), !working, { Icon(Icons.Filled.Forum, null, Modifier.size(18.dp), Color.White) }) { scope.launch { AuthManager.signIn("discord", context) } }
                            Provider("GitHub", Modifier.weight(1f), !working, { Icon(Icons.Filled.Code, null, Modifier.size(18.dp), Color.White) }) { scope.launch { AuthManager.signIn("github", context) } }
                        }
                        if (lastfm) Text("ou", style = Typo.rowSubtitle, color = Tone.tertiary)
                    }
                }
                if (lastfm) {
                    Row(
                        Modifier.reveal(4).fillMaxWidth().height(54.dp).clip(RoundedCornerShape(16.dp)).background(Color(0xFFD51007))
                            .clickable(enabled = !working) { scope.launch { AuthManager.signInWithLastfm(context) } },
                        Arrangement.Center, Alignment.CenterVertically,
                    ) {
                        if (working) CircularProgressIndicator(Modifier.size(20.dp), Color.White, 2.dp) else Icon(Icons.Filled.Sensors, null, tint = Color.White)
                        Spacer(Modifier.width(10.dp))
                        Text("Se connecter avec Last.fm", style = Typo.headline, color = Color.White)
                    }
                }
                if (!supabase && !lastfm) Row(verticalAlignment = Alignment.CenterVertically) {
                    CircularProgressIndicator(Modifier.size(18.dp), Color.White, 2.dp)
                    Text("Connexion au serveur…", Modifier.padding(start = 10.dp), style = Typo.rowSubtitle, color = Tone.secondary)
                }
                error?.let { Text(it, style = Typo.rowSubtitle, color = Tone.danger) }
                AnimatedVisibility(showToken) {
                    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                        Field("Jeton administrateur (API_TOKEN)", token, { token = it }, secure = true)
                        PillButton("Utiliser ce jeton", { scope.launch { AuthManager.useToken(token) } }, icon = Icons.Filled.Key, secondary = true, loading = working, enabled = token.isNotBlank())
                    }
                }
                Row(Modifier.fillMaxWidth().padding(top = 6.dp), Arrangement.SpaceBetween) {
                    Text(if (showServer) "Masquer le serveur" else "Changer de serveur", style = Typo.rowSubtitle, color = Tone.tertiary, modifier = Modifier.clickable { showServer = !showServer }.padding(vertical = 8.dp))
                    Text(if (showToken) "Annuler" else "J'ai un jeton", style = Typo.rowSubtitle, color = Tone.tertiary, modifier = Modifier.clickable { showToken = !showToken }.padding(vertical = 8.dp))
                }
            }
        }
    }
}

@Composable
private fun GoogleMark() = Box(Modifier.size(18.dp).border(1.5.dp, Color.White, CircleShape), Alignment.Center) {
    Text("G", color = Color.White, fontSize = 11.sp, fontWeight = FontWeight.Bold, lineHeight = 11.sp)
}

@Composable
private fun Provider(name: String, modifier: Modifier, enabled: Boolean, icon: @Composable () -> Unit, onClick: () -> Unit) {
    Row(
        modifier.height(52.dp).clip(CircleShape).background(Tone.surfaceStrong).clickable(enabled = enabled, onClick = onClick),
        Arrangement.Center, Alignment.CenterVertically,
    ) {
        icon()
        Text(name, Modifier.padding(start = 6.dp), style = Typo.rowSubtitle.copy(fontWeight = FontWeight.SemiBold), color = Color.White, maxLines = 1)
    }
}
