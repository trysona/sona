package fr.trysona.sona.ui

import android.annotation.SuppressLint
import android.content.Intent
import android.net.Uri
import android.webkit.JavascriptInterface
import android.webkit.WebView
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.SizeTransform
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.width
import androidx.compose.ui.res.painterResource
import fr.trysona.sona.R
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Sensors
import androidx.compose.material.icons.filled.Visibility
import androidx.compose.material.icons.filled.VisibilityOff
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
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
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import fr.trysona.sona.auth.AuthManager
import fr.trysona.sona.auth.SupabaseAuth
import fr.trysona.sona.net.Prefs
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.math.cos
import kotlin.math.sin

/** Fond vivant : des taches de couleur qui dérivent lentement, chacune à sa vitesse. */
@Composable
fun LivingBackground(colors: List<Color>, modifier: Modifier = Modifier) {
    val t = elapsedSeconds()
    Canvas(modifier.fillMaxSize().background(colors[1])) {
        val spots = listOf(0.1f to 0.0f, 0.95f to 0.2f, 0.1f to 0.8f, 0.9f to 0.95f)
        spots.forEachIndexed { i, (x, y) ->
            val c = Offset(
                size.width * (x + 0.18f * sin(t.value * (0.21f + 0.09f * i) + i * 1.7f)),
                size.height * (y + 0.08f * cos(t.value * (0.17f + 0.08f * i) + i * 2.3f)),
            )
            val color = colors[listOf(0, 3, 2, 3)[i]]
            val r = size.width * 0.9f
            drawCircle(Brush.radialGradient(listOf(color, color.copy(alpha = 0f)), c, r), r, c)
        }
    }
}

private enum class Step { Form, Code, Forgot, ResetCode, NewPassword }

/** Anti-robot Cloudflare Turnstile (exigé pour les connexions par e-mail) ; la page est déclarée à l'adresse du site, seule autorisée. */
@SuppressLint("SetJavaScriptEnabled")
@Composable
private fun Turnstile(round: Int, onToken: (String) -> Unit) {
    key(round) {
        AndroidView(
            modifier = Modifier.fillMaxWidth().height(72.dp),
            factory = { context ->
                WebView(context).apply {
                    setBackgroundColor(0)
                    settings.javaScriptEnabled = true
                    settings.domStorageEnabled = true
                    val view = this
                    addJavascriptInterface(object {
                        // Un jeton expiré ou une erreur arrivent vides : le bouton se re-désactive.
                        @JavascriptInterface fun token(value: String) { view.post { onToken(value) } }
                    }, "sona")
                    loadDataWithBaseURL(
                        "https://www.trysona.fr",
                        """<!doctype html><meta name="viewport" content="width=device-width,initial-scale=1">
                        <style>html,body{margin:0;background:transparent}</style>
                        <script>function send(t){sona.token(typeof t==="string"?t:"")}function clear(){send("")}
                        function load(){var s=document.createElement("script");s.src="https://challenges.cloudflare.com/turnstile/v0/api.js";s.async=true;
                        s.onerror=function(){s.remove();setTimeout(load,3000)};document.head.appendChild(s)}
                        load()</script>
                        <div class="cf-turnstile" data-sitekey="0x4AAAAAAGUqT48G36H5nVLg" data-theme="dark" data-size="flexible"
                             data-callback="send" data-expired-callback="clear" data-error-callback="clear"></div>""",
                        "text/html", "utf-8", null,
                    )
                }
            },
            onRelease = { it.destroy() },
        )
    }
}

private fun passwordProblem(password: String, email: String): String? {
    val local = email.substringBefore('@').lowercase()
    return when {
        password.length < 10 -> "10 caractères minimum."
        password.none { it.isLowerCase() } || password.none { it.isUpperCase() } || password.none { it.isDigit() } -> "Il faut des minuscules, des majuscules et des chiffres."
        local.length >= 4 && local in password.lowercase() -> "Ne reprends pas ton adresse e-mail."
        else -> null
    }
}

/** Compte Sona : le même parcours que le site (connexion, inscription, code par e-mail, mot de passe oublié, Google / Discord / GitHub). */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun LoginScreen() {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val working by AuthManager.working.collectAsState()
    val error by AuthManager.error.collectAsState()
    val supabase by AuthManager.supabaseEnabled.collectAsState()
    val lastfm by AuthManager.lastfmEnabled.collectAsState()
    // Appli fermée pendant qu'on lisait ses mails : on revient à l'étape du code.
    val sent = remember { Prefs.pendingCode }
    var step by rememberSaveable { mutableStateOf(when (sent?.first) { null -> Step.Form; "recovery" -> Step.ResetCode; else -> Step.Code }) }
    var signup by rememberSaveable { mutableStateOf(false) }
    var confirming by rememberSaveable { mutableStateOf(sent?.first == "signup") }
    var email by rememberSaveable { mutableStateOf(sent?.second ?: "") }
    var password by remember { mutableStateOf("") }
    var code by remember { mutableStateOf("") }
    var captcha by remember { mutableStateOf("") }
    var round by remember { mutableStateOf(0) }
    var notice by remember { mutableStateOf<String?>(null) }
    var local by remember { mutableStateOf<String?>(null) }
    var recovery by remember { mutableStateOf<SupabaseAuth.Session?>(null) }
    var advanced by remember { mutableStateOf(false) }
    var server by remember { mutableStateOf(Prefs.baseUrl) }
    var token by remember { mutableStateOf("") }
    var slow by remember { mutableStateOf(false) }
    var stuck by remember { mutableStateOf(false) }
    // Serveur lent ou réseau coupé : on réessaie tant que l'écran n'a rien à proposer.
    LaunchedEffect(Unit) {
        while (true) {
            AuthManager.loadSupabaseConfig()
            if (AuthManager.supabaseEnabled.value || AuthManager.lastfmEnabled.value) break
            slow = true; delay(4000)
        }
    }
    LaunchedEffect(round, captcha.isEmpty(), step) { stuck = false; if (captcha.isEmpty()) { delay(12_000); stuck = true } }
    // Appli relancée au milieu d'un nouveau mot de passe : la session de récupération n'est plus là.
    LaunchedEffect(Unit) { if (step == Step.NewPassword && recovery == null) step = Step.Form }

    fun go(next: Step) { if (next == Step.Form) Prefs.forgetCode(); step = next; code = ""; notice = null; local = null; AuthManager.error.value = null }
    BackHandler(step != Step.Form) { go(Step.Form) }
    val validEmail = Regex("^\\S+@\\S+\\.\\S+$").matches(email.trim())

    /** Lance une demande protégée par l'anti-robot : le jeton ne sert qu'une fois. */
    fun protected(action: suspend (String) -> Unit, then: () -> Unit = {}) {
        if (!validEmail) { local = "Entre une adresse e-mail valide."; return }
        local = null; notice = null
        val used = captcha; captcha = ""
        scope.launch { if (AuthManager.account { action(used) }) then(); round++ }
    }

    Box(Modifier.fillMaxSize()) {
        LivingBackground(listOf(Color(0xFF26233A), Color(0xFF08080B), Color(0xFF15202B), Color(0xFF1D1826)))
        BoxWithConstraints(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding().imePadding()) {
            Column(
                Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).heightIn(min = maxHeight).padding(horizontal = 20.dp, vertical = 24.dp),
                Arrangement.Center, Alignment.CenterHorizontally,
            ) {
                // Appui long sur le logo : réglages avancés (autre serveur, jeton), inutiles au quotidien.
                SonaLogo(56.dp, Modifier.combinedClickable(onClick = {}, onLongClick = { advanced = !advanced }))
                Text("Sona", fontSize = 22.sp, fontWeight = FontWeight.Bold, color = Color.White, modifier = Modifier.padding(top = 8.dp, bottom = 20.dp))
                Column(
                    Modifier.widthIn(max = 460.dp).fillMaxWidth().clip(RoundedCornerShape(28.dp)).background(Color.White.copy(alpha = 0.05f))
                        .border(1.dp, Color.White.copy(alpha = 0.09f), RoundedCornerShape(28.dp)).padding(20.dp).animateContentSize(),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    if (!supabase) {
                        if (lastfm) LastfmButton(working) { scope.launch { AuthManager.signInWithLastfm(context) } }
                        else Row(verticalAlignment = Alignment.CenterVertically) {
                            CircularProgressIndicator(Modifier.size(18.dp), Color.White, 2.dp)
                            Text(if (slow) "Le serveur met du temps à répondre. Vérifie ta connexion : on réessaie tout seul." else "Connexion au serveur…", Modifier.padding(start = 10.dp), style = Typo.rowSubtitle, color = Tone.secondary)
                        }
                    } else when (step) {
                        Step.Form -> {
                            // Le titre glisse dans le sens de l'onglet choisi.
                            AnimatedContent(
                                signup, label = "head",
                                transitionSpec = {
                                    val dir = if (targetState) 1 else -1
                                    (slideInHorizontally(tween(380, easing = FastOutSlowInEasing)) { dir * it / 3 } + fadeIn(tween(300, delayMillis = 80))) togetherWith
                                        (slideOutHorizontally(tween(300)) { -dir * it / 3 } + fadeOut(tween(150))) using SizeTransform(clip = false)
                                },
                            ) { up -> Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(12.dp)) { Head(if (up) "Crée ton compte" else "Content de te revoir", if (up) "Gratuit, sans pub, ouvert à tout le monde." else "Connecte-toi pour retrouver ta musique.") } }
                            Provider("Continuer avec Google", Modifier.fillMaxWidth(), !working, { BrandLogo(R.drawable.logo_google) }, solid = true) { scope.launch { AuthManager.signIn("google", context) } }
                            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                                Provider("Discord", Modifier.weight(1f), !working, { BrandLogo(R.drawable.logo_discord) }, fill = Color(0xFF5865F2)) { scope.launch { AuthManager.signIn("discord", context) } }
                                Provider("GitHub", Modifier.weight(1f), !working, { BrandLogo(R.drawable.logo_github) }) { scope.launch { AuthManager.signIn("github", context) } }
                            }
                            Text("ou avec ton e-mail", Modifier.fillMaxWidth(), style = Typo.caption, color = Tone.tertiary, textAlign = TextAlign.Center)
                            Tabs(signup) { signup = it; local = null; AuthManager.error.value = null }
                            Field("Adresse e-mail", email, { email = it }, KeyboardType.Email)
                            Field("Mot de passe", password, { password = it }, KeyboardType.Password, secret = true)
                            AnimatedVisibility(signup, enter = expandVertically(spring(dampingRatio = 0.8f, stiffness = 320f)) + fadeIn(tween(300, delayMillis = 100)), exit = shrinkVertically(tween(260)) + fadeOut(tween(120))) {
                                Text(
                                    if (password.isEmpty()) "10 caractères minimum, avec minuscules, majuscules et chiffres." else passwordProblem(password, email) ?: "Mot de passe accepté.",
                                    style = Typo.caption, color = if (password.isNotEmpty() && passwordProblem(password, email) != null) Tone.danger else Tone.secondary,
                                )
                            }
                            Turnstile(round) { captcha = it }
                            if (stuck && !working) Link("La vérification anti-robot tarde : réessayer") { round++ }
                            PillButton(if (signup) "Créer mon compte" else "Se connecter", {
                                if (signup && passwordProblem(password, email) != null) local = passwordProblem(password, email)
                                else if (signup) {
                                    var connected = true
                                    protected({ connected = SupabaseAuth.signUp(email, password, it) }) { if (!connected) { Prefs.rememberCode("signup", email.trim()); confirming = true; go(Step.Code) } }
                                } else protected({ SupabaseAuth.signIn(email, password, it) })
                            }, loading = working, enabled = captcha.isNotEmpty() && email.isNotBlank() && password.isNotEmpty())
                            Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween) {
                                Link("Recevoir un code", captcha.isNotEmpty()) { protected({ SupabaseAuth.sendCode(email, it) }) { Prefs.rememberCode("email", email.trim()); confirming = false; go(Step.Code) } }
                                AnimatedVisibility(!signup, enter = fadeIn(tween(300)) + slideInHorizontally { it / 2 }, exit = fadeOut(tween(150)) + slideOutHorizontally { it / 2 }) { Link("Mot de passe oublié") { go(Step.Forgot) } }
                            }
                        }
                        Step.Code, Step.ResetCode -> {
                            Head("Entre le code reçu", "Un code a été envoyé à $email. Il est valable une heure : tu peux fermer l'appli pour lire tes mails.")
                            Field("Code reçu par e-mail", code, { code = it.take(8) }, KeyboardType.NumberPassword)
                            PillButton("Continuer", {
                                scope.launch {
                                    if (step == Step.ResetCode) {
                                        var s: SupabaseAuth.Session? = null
                                        if (AuthManager.account { s = SupabaseAuth.verify("recovery", email, code); Prefs.forgetCode() }) { recovery = s; password = ""; go(Step.NewPassword) }
                                    } else AuthManager.account { SupabaseAuth.adopt(SupabaseAuth.verify(if (confirming) "signup" else "email", email, code)); Prefs.forgetCode() }
                                }
                            }, loading = working, enabled = code.length >= 6)
                            Text("Rien reçu après une minute ? Regarde dans les indésirables. Si tu redemandes un code, seul le dernier marche.", style = Typo.caption, color = Tone.tertiary)
                            Link("Changer d'adresse ou renvoyer un code") { go(Step.Form) }
                        }
                        Step.Forgot -> {
                            Head("Mot de passe oublié", "Entre ton adresse : on t'envoie un code pour choisir un nouveau mot de passe.")
                            Field("Adresse e-mail", email, { email = it }, KeyboardType.Email)
                            Turnstile(round) { captcha = it }
                            if (stuck && !working) Link("La vérification anti-robot tarde : réessayer") { round++ }
                            PillButton("Envoyer", { protected({ SupabaseAuth.recover(email, it) }) { Prefs.rememberCode("recovery", email.trim()); go(Step.ResetCode) } }, loading = working, enabled = captcha.isNotEmpty() && email.isNotBlank())
                            Link("Retour") { go(Step.Form) }
                        }
                        Step.NewPassword -> {
                            Head("Nouveau mot de passe", "10 caractères minimum, avec minuscules, majuscules et chiffres.")
                            Field("Nouveau mot de passe", password, { password = it }, KeyboardType.Password, secret = true)
                            PillButton("Enregistrer", {
                                val problem = passwordProblem(password, email)
                                val s = recovery
                                if (problem != null) local = problem else if (s != null) scope.launch { AuthManager.account { SupabaseAuth.updatePassword(s, password) } }
                            }, loading = working, enabled = password.isNotEmpty())
                        }
                    }
                    notice?.let { Text(it, style = Typo.rowSubtitle, color = Tone.secondary) }
                    (local ?: error)?.let { Text(it, style = Typo.rowSubtitle, color = Tone.danger) }
                    if (advanced) {
                        Field("Adresse du serveur", server, { server = it }, KeyboardType.Uri)
                        PillButton("Enregistrer le serveur", { Prefs.baseUrl = server; scope.launch { AuthManager.loadSupabaseConfig() } }, secondary = true)
                        Field("Jeton administrateur", token, { token = it }, KeyboardType.Password, secret = true)
                        PillButton("Utiliser ce jeton", { scope.launch { AuthManager.useToken(token) } }, secondary = true, enabled = token.isNotBlank())
                    }
                }
                Row(Modifier.padding(top = 16.dp)) {
                    Text("En continuant, tu acceptes les ", style = Typo.caption, color = Tone.tertiary)
                    Text("conditions", style = Typo.caption, color = Tone.secondary, modifier = Modifier.clickable { context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("https://trysona.fr/conditions"))) })
                    Text(" et la ", style = Typo.caption, color = Tone.tertiary)
                    Text("confidentialité", style = Typo.caption, color = Tone.secondary, modifier = Modifier.clickable { context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("https://trysona.fr/confidentialite"))) })
                }
            }
        }
    }
}

@Composable
private fun ColumnScope.Head(title: String, subtitle: String) {
    Text(title, fontSize = 26.sp, fontWeight = FontWeight.Bold, letterSpacing = (-0.5).sp, color = Color.White)
    Text(subtitle, style = Typo.rowSubtitle, color = Tone.secondary, modifier = Modifier.padding(bottom = 4.dp))
}

@Composable
private fun Field(label: String, value: String, onChange: (String) -> Unit, keyboard: KeyboardType, secret: Boolean = false) {
    var visible by remember { mutableStateOf(false) }
    BasicTextField(
        value, onChange, Modifier.fillMaxWidth(), singleLine = true,
        textStyle = TextStyle(color = Color.White, fontSize = 16.sp), cursorBrush = SolidColor(Color.White),
        visualTransformation = if (secret && !visible) PasswordVisualTransformation() else VisualTransformation.None,
        keyboardOptions = KeyboardOptions(keyboardType = keyboard, autoCorrectEnabled = false),
        decorationBox = { inner ->
            Row(
                Modifier.height(54.dp).clip(RoundedCornerShape(16.dp)).background(Tone.surface).border(1.dp, Tone.surfaceStrong, RoundedCornerShape(16.dp)).padding(start = 16.dp, end = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Box(Modifier.weight(1f)) {
                    if (value.isEmpty()) Text(label, color = Tone.tertiary, fontSize = 16.sp)
                    inner()
                }
                if (secret) Box(Modifier.size(46.dp).clip(CircleShape).clickable { visible = !visible }, Alignment.Center) {
                    Icon(if (visible) Icons.Filled.VisibilityOff else Icons.Filled.Visibility, if (visible) "Masquer le mot de passe" else "Afficher le mot de passe", Modifier.size(20.dp), Tone.secondary)
                }
            }
        },
    )
}

/** Onglets « Connexion / Créer un compte » : une pastille blanche glisse (avec un léger rebond) vers l'onglet choisi. */
@Composable
private fun Tabs(signup: Boolean, onSelect: (Boolean) -> Unit) {
    BoxWithConstraints(Modifier.fillMaxWidth().height(46.dp).clip(CircleShape).background(Tone.surface).padding(4.dp)) {
        val half = maxWidth / 2
        val x by animateDpAsState(if (signup) half else 0.dp, spring(dampingRatio = 0.72f, stiffness = 340f), label = "pill")
        Box(Modifier.offset(x = x).width(half).fillMaxHeight().clip(CircleShape).background(Color.White))
        Row(Modifier.fillMaxSize()) {
            listOf(false to "Connexion", true to "Créer un compte").forEach { (value, label) ->
                val color by animateColorAsState(if (signup == value) Color.Black else Tone.secondary, tween(250), label = "tab")
                Box(Modifier.weight(1f).fillMaxHeight().clip(CircleShape).clickable { onSelect(value) }, Alignment.Center) {
                    Text(label, style = Typo.rowSubtitle.copy(fontWeight = FontWeight.SemiBold), color = color)
                }
            }
        }
    }
}

@Composable
private fun BrandLogo(id: Int) = Image(painterResource(id), null, Modifier.size(20.dp))

@Composable
private fun Link(label: String, enabled: Boolean = true, onClick: () -> Unit) =
    Text(label, style = Typo.rowSubtitle, color = if (enabled) Tone.secondary else Tone.tertiary, modifier = Modifier.clickable(enabled = enabled, onClick = onClick).padding(vertical = 8.dp))

@Composable
private fun LastfmButton(working: Boolean, onClick: () -> Unit) {
    Row(Modifier.fillMaxWidth().height(54.dp).clip(RoundedCornerShape(16.dp)).background(Color(0xFFD51007)).clickable(enabled = !working, onClick = onClick), Arrangement.Center, Alignment.CenterVertically) {
        Icon(Icons.Filled.Sensors, null, tint = Color.White)
        Text("Se connecter avec Last.fm", Modifier.padding(start = 10.dp), style = Typo.headline, color = Color.White)
    }
}

@Composable
private fun Provider(name: String, modifier: Modifier, enabled: Boolean, icon: @Composable () -> Unit, solid: Boolean = false, fill: Color? = null, onClick: () -> Unit) {
    Row(
        modifier.height(52.dp).clip(CircleShape).background(fill ?: if (solid) Color.White else Tone.surfaceStrong).clickable(enabled = enabled, onClick = onClick),
        Arrangement.Center, Alignment.CenterVertically,
    ) {
        icon()
        Text(name, Modifier.padding(start = 8.dp), style = Typo.rowSubtitle.copy(fontWeight = FontWeight.SemiBold), color = if (solid) Color.Black else Color.White, maxLines = 1)
    }
}
