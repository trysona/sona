package fr.trysona.sona.ui

import android.annotation.SuppressLint
import android.webkit.JavascriptInterface
import android.webkit.WebView
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.SizeTransform
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowForward
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowLeft
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Email
import androidx.compose.material.icons.filled.Error
import androidx.compose.material.icons.filled.Sensors
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalInspectionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.withLink
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.coroutineScope
import fr.trysona.sona.R
import fr.trysona.sona.auth.AuthManager
import fr.trysona.sona.auth.SupabaseAuth
import fr.trysona.sona.net.Prefs
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

/** Étapes de la connexion. L'accueil ne montre que l'essentiel ; les autres s'ouvrent à sa place. */
enum class LoginStep { Welcome, Email, Code, Forgot, ResetCode, NewPassword }

/** Anti-robot Cloudflare Turnstile (exigé pour les connexions par e-mail) ; la page est déclarée à l'adresse du site, seule autorisée. */
@SuppressLint("SetJavaScriptEnabled")
@Composable
private fun Turnstile(round: Int, modifier: Modifier, onAsk: (Boolean) -> Unit, onToken: (String) -> Unit) {
    key(round) {
        AndroidView(
            modifier = modifier,
            factory = { context ->
                WebView(context).apply {
                    setBackgroundColor(0)
                    settings.javaScriptEnabled = true
                    settings.domStorageEnabled = true
                    val view = this
                    addJavascriptInterface(object {
                        // Un jeton expiré ou une erreur arrivent vides : le bouton se re-désactive.
                        @JavascriptInterface fun token(value: String) { view.post { onToken(value) } }
                        // Cloudflare veut une action de la personne : l'écran montre le widget, caché sinon.
                        @JavascriptInterface fun ask(value: Boolean) { view.post { onAsk(value) } }
                    }, "sona")
                    loadDataWithBaseURL(
                        "https://www.trysona.fr",
                        """<!doctype html><meta name="viewport" content="width=device-width,initial-scale=1">
                        <style>html,body{margin:0;background:transparent}</style>
                        <script>function send(t){sona.token(typeof t==="string"?t:"")}function clear(){send("")}
                        function ask(){sona.ask(true)}function done(){sona.ask(false)}
                        function load(){var s=document.createElement("script");s.src="https://challenges.cloudflare.com/turnstile/v0/api.js";s.async=true;
                        s.onerror=function(){s.remove();setTimeout(load,3000)};document.head.appendChild(s)}
                        load()</script>
                        <div class="cf-turnstile" data-sitekey="0x4AAAAAAGUqT48G36H5nVLg" data-theme="dark" data-size="flexible"
                             data-appearance="interaction-only" data-before-interactive-callback="ask" data-after-interactive-callback="done"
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

/**
 * Compte Sona : le même écran que sur iPhone (`LoginView.swift`) et le même parcours que le site (Google / Discord / GitHub, code par
 * e-mail, mot de passe, inscription, mot de passe oublié). Appui long sur le « S » : réglages avancés (autre serveur, jeton).
 */
@Composable
fun LoginScreen(first: LoginStep = LoginStep.Welcome, passwordFirst: Boolean = false, sample: Pair<String, String> = "" to "") {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val density = LocalDensity.current
    val keyboard = LocalFocusManager.current
    val haptic = rememberHaptic()
    val working by AuthManager.working.collectAsState()
    val error by AuthManager.error.collectAsState()
    val supabase by AuthManager.supabaseEnabled.collectAsState()
    val lastfm by AuthManager.lastfmEnabled.collectAsState()
    // Appli fermée pendant qu'on lisait ses mails : on revient à l'étape du code.
    val sent = remember { Prefs.pendingCode }
    var step by rememberSaveable { mutableStateOf(when (sent?.first) { null -> first; "recovery" -> LoginStep.ResetCode; else -> LoginStep.Code }) }
    var usesPassword by rememberSaveable { mutableStateOf(passwordFirst) }
    var signup by rememberSaveable { mutableStateOf(false) }
    var confirming by rememberSaveable { mutableStateOf(sent?.first == "signup") }
    var email by rememberSaveable { mutableStateOf(sent?.second ?: sample.first) }
    var password by remember { mutableStateOf("") }
    var code by remember { mutableStateOf(sample.second) }
    var local by remember { mutableStateOf<String?>(null) }
    var recovery by remember { mutableStateOf<SupabaseAuth.Session?>(null) }
    var advanced by remember { mutableStateOf(false) }
    var slow by remember { mutableStateOf(false) }
    /** Plateforme en cours : elle seule tourne. */
    var busy by remember { mutableStateOf<String?>(null) }
    var shakes by remember { mutableIntStateOf(0) }

    var captcha by remember { mutableStateOf("") }
    var round by remember { mutableIntStateOf(0) }
    var stuck by remember { mutableStateOf(false) }
    var asks by remember { mutableStateOf(false) }
    /** Bouton touché avant la fin de la vérification anti-robot : la demande part dès qu'elle arrive. */
    var waiting by remember { mutableStateOf<(() -> Unit)?>(null) }

    val echo = remember { EchoState() }
    val covered = LocalLaunchCovered.current
    var entered by remember { mutableStateOf(false) }
    LaunchedEffect(covered) { if (!covered) entered = true }
    val near by animateFloatAsState(if (step == LoginStep.Welcome) 0f else 1f, spring(dampingRatio = 0.84f, stiffness = 110f), label = "near")
    val firstField = remember { FocusRequester() }
    val secondField = remember { FocusRequester() }

    // Serveur lent ou réseau coupé : on réessaie tant que l'écran n'a rien à proposer.
    LaunchedEffect(Unit) {
        while (true) {
            AuthManager.loadSupabaseConfig()
            if (AuthManager.supabaseEnabled.value || AuthManager.lastfmEnabled.value) break
            slow = true; delay(4000)
        }
    }
    LaunchedEffect(round, captcha.isEmpty(), step) { stuck = false; if (captcha.isEmpty()) { delay(12_000); stuck = true } }
    LaunchedEffect(captcha) { if (captcha.isNotEmpty()) waiting?.let { waiting = null; it() } }
    // Appli relancée au milieu d'un nouveau mot de passe : la session de récupération n'est plus là.
    LaunchedEffect(Unit) { if (step == LoginStep.NewPassword && recovery == null) step = LoginStep.Welcome }
    LaunchedEffect(error, local) { if (error != null || local != null) { shakes++; haptic() } }
    // Le clavier attend que l'étape soit posée : les deux animations ne se marchent pas dessus.
    LaunchedEffect(step) { if (step != LoginStep.Welcome) { delay(420); runCatching { firstField.requestFocus() } } }

    fun go(next: LoginStep) {
        if (next == LoginStep.Welcome || next == LoginStep.Email) Prefs.forgetCode()
        keyboard.clearFocus()
        step = next; code = ""; local = null; waiting = null; asks = false; AuthManager.error.value = null
        echo.beat(); haptic()
    }
    fun back() = go(if (step == LoginStep.Email) LoginStep.Welcome else LoginStep.Email)
    BackHandler(step != LoginStep.Welcome) { back() }
    val validEmail = Regex("^\\S+@\\S+\\.\\S+$").matches(email.trim())

    /** Lance une demande protégée par l'anti-robot : le jeton ne sert qu'une fois. */
    fun protected(action: suspend (String) -> Unit, then: () -> Unit = {}) {
        if (!validEmail) { if (local != null) shakes++; local = "Cette adresse e-mail n'a pas l'air complète."; return }
        local = null
        if (captcha.isEmpty()) { waiting = { protected(action, then) }; return }
        val used = captcha; captcha = ""
        echo.beat()
        scope.launch { if (AuthManager.account { action(used) }) then(); asks = false; round++ }
    }

    fun submit() {
        val problem = passwordProblem(password, email)
        when {
            !usesPassword -> protected({ SupabaseAuth.sendCode(email, it) }) { confirming = false; go(LoginStep.Code); Prefs.rememberCode("email", email.trim()) }
            password.isEmpty() -> Unit
            signup && problem != null -> { if (local == problem) shakes++; local = problem }
            signup -> {
                var connected = true
                protected({ connected = SupabaseAuth.signUp(email, password, it) }) {
                    if (!connected) { confirming = true; go(LoginStep.Code); Prefs.rememberCode("signup", email.trim()) }
                }
            }
            else -> protected({ SupabaseAuth.signIn(email, password, it) })
        }
    }

    fun verify() {
        if (working || code.length < CODE_LENGTH) return
        val typed = code
        scope.launch {
            val ok = if (step == LoginStep.ResetCode) {
                var s: SupabaseAuth.Session? = null
                AuthManager.account { s = SupabaseAuth.verify("recovery", email, typed); Prefs.forgetCode() }.also { if (it) { recovery = s; password = ""; go(LoginStep.NewPassword) } }
            } else AuthManager.account { SupabaseAuth.adopt(SupabaseAuth.verify(if (confirming) "signup" else "email", email, typed)); Prefs.forgetCode() }
            if (ok) echo.beat(1.4f) else code = ""
        }
    }

    fun platform(id: String) {
        echo.beat(); haptic(); busy = id
        scope.launch { try { AuthManager.signIn(id, context) } finally { busy = null } }
    }

    val top = WindowInsets.statusBars.getTop(density).toFloat()
    Box(Modifier.fillMaxSize().background(loginBackground)) {
        EchoField(echo, { near }, top, entered, Modifier.fillMaxSize())
        BoxWithConstraints(Modifier.fillMaxSize()) {
            // Le grand « S » répond au doigt ; appui long : réglages avancés.
            if (step == LoginStep.Welcome) {
                val place = echoMark(Size(constraints.maxWidth.toFloat(), constraints.maxHeight.toFloat()), top, 0f, density)
                Box(
                    Modifier.offset { IntOffset(place.left.roundToInt(), place.top.roundToInt()) }.size(with(density) { place.width.toDp() })
                        .pressable(scale = 1f, onLongClick = { haptic(); echo.beat(); advanced = true }) { haptic(); echo.beat() }
                        .semantics { contentDescription = "Sona" },
                )
            }
        }
        AnimatedContent(
            step, Modifier.fillMaxSize(), label = "step",
            transitionSpec = {
                // L'ancienne étape monte et s'efface, la suivante arrive d'en dessous.
                (slideInVertically(spring(0.84f, 180f)) { with(density) { 34.dp.roundToPx() } } + fadeIn(tween(320, delayMillis = 90))) togetherWith
                    (slideOutVertically(tween(260)) { with(density) { -34.dp.roundToPx() } } + fadeOut(tween(170))) using SizeTransform(clip = false)
            },
        ) { shown ->
            BoxWithConstraints(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding().imePadding(), if (shown == LoginStep.Welcome) Alignment.BottomCenter else Alignment.TopCenter) {
                val tall = maxHeight
                Column(
                    // L'accueil n'occupe que le bas : au-dessus, le « S » reste touchable.
                    Modifier.widthIn(max = 520.dp).fillMaxWidth().then(if (shown == LoginStep.Welcome) Modifier else Modifier.heightIn(min = tall))
                        .verticalScroll(rememberScrollState()).padding(horizontal = 24.dp),
                    Arrangement.spacedBy(12.dp),
                ) {
                    when (shown) {
                        LoginStep.Welcome -> {
                            Column {
                                LoginTitle("Sona.", 96, entered)
                                Text("Ta musique, tes amis, tes stats.", Modifier.padding(top = 6.dp, bottom = 14.dp).enter(2, entered), style = LoginType.tagline, color = Tone.secondary)
                            }
                            if (supabase) {
                                LoginButton("Continuer avec Google", { platform("google") }, Modifier.enter(3, entered), logo = R.drawable.logo_google, solid = true, loading = busy == "google", enabled = !working)
                                Row(Modifier.enter(4, entered), Arrangement.spacedBy(10.dp)) {
                                    LoginButton("Discord", { platform("discord") }, Modifier.weight(1f), logo = R.drawable.logo_discord, loading = busy == "discord", enabled = !working)
                                    LoginButton("GitHub", { platform("github") }, Modifier.weight(1f), logo = R.drawable.logo_github, loading = busy == "github", enabled = !working)
                                }
                                LoginButton("Continuer avec un e-mail", { go(LoginStep.Email) }, Modifier.enter(5, entered), icon = Icons.Filled.Email, enabled = !working)
                            } else if (lastfm) {
                                LoginButton("Se connecter avec Last.fm", { echo.beat(); scope.launch { AuthManager.signInWithLastfm(context) } }, icon = Icons.Filled.Sensors, solid = true, loading = working)
                            } else Row(Modifier.heightIn(min = 56.dp), verticalAlignment = Alignment.CenterVertically) {
                                CircularProgressIndicator(Modifier.size(18.dp), Color.White, 2.dp)
                                Text(if (slow) "Le serveur met du temps à répondre. Vérifie ta connexion : on réessaie tout seul." else "Connexion au serveur…", Modifier.padding(start = 12.dp), style = LoginType.small, color = Tone.secondary)
                            }
                            Problem(local ?: error)
                            Legal(Modifier.padding(top = 2.dp, bottom = 18.dp).enter(6, entered))
                        }

                        LoginStep.Email -> {
                            Head(
                                if (!usesPassword) "Ton e-mail." else if (signup) "Bienvenue." else "Te revoilà.",
                                if (!usesPassword) "On t'envoie un code. Pas encore de compte ? Il se crée tout seul." else if (signup) "Gratuit, sans pub, ouvert à tout le monde." else "Ton adresse et ton mot de passe.",
                                ::back,
                            )
                            // Un seul bloc : ce qui se déplie porte son propre espace, rien ne saute.
                            Column {
                                Section(usesPassword) { Box(Modifier.padding(bottom = 12.dp)) { LoginTabs(signup) { signup = it; local = null; AuthManager.error.value = null; haptic() } } }
                                LoginField(
                                    "Adresse e-mail", email, { email = it; echo.beat(0.45f) }, KeyboardType.Email, Modifier.shake(shakes), valid = validEmail, focus = firstField,
                                    action = if (usesPassword) ImeAction.Next else ImeAction.Send, onAction = { if (usesPassword) secondField.requestFocus() else submit() },
                                )
                                Section(usesPassword) {
                                    Column(Modifier.padding(top = 12.dp)) {
                                        LoginField("Mot de passe", password, { password = it; echo.beat(0.45f) }, KeyboardType.Password, secret = true, focus = secondField, action = ImeAction.Go, onAction = ::submit)
                                        Section(signup) {
                                            val problem = passwordProblem(password, email)
                                            Text(
                                                if (password.isEmpty()) "10 caractères minimum, avec minuscules, majuscules et chiffres." else problem ?: "Mot de passe accepté.",
                                                Modifier.padding(top = 8.dp),
                                                style = LoginType.small, color = if (password.isNotEmpty() && problem != null) Tone.danger else Tone.secondary,
                                            )
                                        }
                                    }
                                }
                            }
                            Robot(round, asks, stuck && captcha.isEmpty() && !working, { asks = it }, { captcha = it }) { captcha = ""; asks = false; round++ }
                            Column {
                                LoginButton(
                                    if (!usesPassword) "Recevoir un code" else if (signup) "Créer mon compte" else "Se connecter", ::submit,
                                    icon = if (usesPassword) Icons.AutoMirrored.Filled.ArrowForward else Icons.AutoMirrored.Filled.Send, solid = true, loading = working || waiting != null,
                                    enabled = email.isNotBlank() && (!usesPassword || password.isNotEmpty()), dim = email.isBlank() || (usesPassword && password.isEmpty()),
                                )
                                Problem(local ?: error)
                            }
                            Row(Modifier.fillMaxWidth(), if (usesPassword && !signup) Arrangement.SpaceBetween else Arrangement.Center) {
                                QuietLink(if (usesPassword) "Recevoir plutôt un code" else "J'ai un mot de passe") { usesPassword = !usesPassword; signup = false; local = null; AuthManager.error.value = null; haptic() }
                                if (usesPassword && !signup) QuietLink("Mot de passe oublié") { go(LoginStep.Forgot) }
                            }
                        }

                        LoginStep.Code, LoginStep.ResetCode -> {
                            Head("Le code.", "Envoyé à $email. Il est valable une heure : tu peux quitter l'appli pour lire tes mails.", ::back)
                            CodeField(code, { typed ->
                                val full = typed.length >= CODE_LENGTH && code.length < CODE_LENGTH
                                if (typed != code) echo.beat(0.7f)
                                code = typed
                                // Dernier chiffre tapé ou code collé : pas besoin de toucher le bouton.
                                if (full) verify()
                            }, firstField, Modifier.shake(shakes))
                            Column {
                                LoginButton("Continuer", ::verify, icon = Icons.AutoMirrored.Filled.ArrowForward, solid = true, loading = working, enabled = code.length >= CODE_LENGTH, dim = code.length < CODE_LENGTH)
                                Problem(local ?: error)
                            }
                            Text("Rien reçu ? Regarde tes indésirables. Si tu redemandes un code, seul le dernier marche.", style = LoginType.small, color = Tone.tertiary)
                            QuietLink("Changer d'adresse ou renvoyer un code", Modifier.fillMaxWidth(), ::back)
                        }

                        LoginStep.Forgot -> {
                            Head("Oublié ?", "On t'envoie un code pour choisir un nouveau mot de passe.", ::back)
                            val send = { protected({ SupabaseAuth.recover(email, it) }) { go(LoginStep.ResetCode); Prefs.rememberCode("recovery", email.trim()) } }
                            LoginField("Adresse e-mail", email, { email = it; echo.beat(0.45f) }, KeyboardType.Email, Modifier.shake(shakes), valid = validEmail, focus = firstField, action = ImeAction.Send, onAction = send)
                            Robot(round, asks, stuck && captcha.isEmpty() && !working, { asks = it }, { captcha = it }) { captcha = ""; asks = false; round++ }
                            Column {
                                LoginButton("Envoyer", send, icon = Icons.AutoMirrored.Filled.Send, solid = true, loading = working || waiting != null, enabled = email.isNotBlank(), dim = email.isBlank())
                                Problem(local ?: error)
                            }
                        }

                        LoginStep.NewPassword -> {
                            Head("Nouveau départ.", "10 caractères minimum, avec minuscules, majuscules et chiffres.", ::back)
                            val save = {
                                val problem = passwordProblem(password, email)
                                val s = recovery
                                if (problem != null) { if (local == problem) shakes++; local = problem }
                                else if (s != null) { local = null; echo.beat(); scope.launch { AuthManager.account { SupabaseAuth.updatePassword(s, password) } } }
                            }
                            LoginField("Nouveau mot de passe", password, { password = it; echo.beat(0.45f) }, KeyboardType.Password, Modifier.shake(shakes), secret = true, focus = firstField, onAction = save)
                            Column {
                                LoginButton("Enregistrer", save, icon = Icons.Filled.Check, solid = true, loading = working, enabled = password.isNotEmpty(), dim = password.isEmpty())
                                Problem(local ?: error)
                            }
                        }
                    }
                }
            }
        }
    }
    if (advanced) AdvancedSheet { advanced = false }
}

/** Retour, titre qui s'écrit, explication. */
@Composable
private fun Head(title: String, subtitle: String, onBack: () -> Unit) {
    Column(Modifier.padding(top = 12.dp)) {
        Box(Modifier.semantics { contentDescription = "Retour" }.pressable(scale = 0.9f, onClick = onBack).size(44.dp).background(Color.White.copy(alpha = 0.1f), CircleShape), Alignment.Center) {
            Icon(Icons.AutoMirrored.Filled.KeyboardArrowLeft, null, Modifier.size(28.dp), Color.White)
        }
        LoginTitle(title, 50, modifier = Modifier.padding(top = 26.dp))
        Text(subtitle, Modifier.padding(top = 8.dp, bottom = 8.dp), style = LoginType.body, color = Tone.secondary)
    }
}

/** Morceau qui se déplie ou se replie dans le formulaire. */
@Composable
private fun Section(visible: Boolean, content: @Composable () -> Unit) =
    AnimatedVisibility(visible, enter = expandVertically(spring(0.85f, 320f)) + fadeIn(tween(280, delayMillis = 80)), exit = shrinkVertically(tween(240)) + fadeOut(tween(120))) { content() }

/** L'anti-robot, caché tant que Cloudflare n'a besoin de rien (jamais de hauteur nulle : le widget ne se lancerait pas). */
@Composable
private fun Robot(round: Int, asks: Boolean, stuck: Boolean, onAsk: (Boolean) -> Unit, onToken: (String) -> Unit, retry: () -> Unit) {
    val open = asks || stuck
    val height by animateDpAsState(if (open) 72.dp else 1.dp, Motion.smooth(), label = "robot")
    if (!LocalInspectionMode.current) Turnstile(round, Modifier.fillMaxWidth().height(height).alpha(if (open) 1f else 0.02f), onAsk, onToken)
    if (stuck && !asks) QuietLink("La vérification anti-robot tarde : réessayer", Modifier.fillMaxWidth(), retry)
}

@Composable
private fun Problem(message: String?) {
    // Le message reste affiché le temps de se replier.
    var last by remember { mutableStateOf("") }
    if (message != null) last = message
    Section(message != null) {
        Row(Modifier.padding(top = 12.dp), Arrangement.spacedBy(8.dp)) {
            Icon(Icons.Filled.Error, null, Modifier.size(18.dp), Tone.danger)
            Text(last, style = LoginType.small, color = Tone.danger)
        }
    }
}

@Composable
private fun Legal(modifier: Modifier) {
    val link = TextLinkStyles(SpanStyle(color = Color.White.copy(alpha = 0.7f)))
    Text(
        buildAnnotatedString {
            append("En continuant, tu acceptes les ")
            withLink(LinkAnnotation.Url("https://trysona.fr/conditions", link)) { append("conditions") }
            append(" et la ")
            withLink(LinkAnnotation.Url("https://trysona.fr/confidentialite", link)) { append("confidentialité") }
            append(".")
        },
        modifier.fillMaxWidth(), style = LoginType.legal, color = Tone.tertiary, textAlign = TextAlign.Center,
    )
}

/** Réglages avancés : un autre serveur, ou le jeton d'administrateur. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun AdvancedSheet(onClose: () -> Unit) {
    // Pas la portée de la feuille : elle se ferme avant la fin de la demande.
    val scope = LocalLifecycleOwner.current.lifecycle.coroutineScope
    var server by remember { mutableStateOf(Prefs.baseUrl) }
    var token by remember { mutableStateOf("") }
    ModalBottomSheet(onClose, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true), containerColor = Color(0xFF141416)) {
        Column(Modifier.padding(horizontal = 24.dp).padding(bottom = 28.dp), Arrangement.spacedBy(12.dp)) {
            Text("Réglages avancés", style = LoginType.button.copy(fontSize = 22.sp), color = Color.White)
            Text("Pour utiliser ton propre serveur Sona. Au quotidien, tu n'as rien à changer ici.", style = LoginType.small, color = Tone.secondary)
            LoginField("Adresse du serveur", server, { server = it }, KeyboardType.Uri)
            LoginField("Jeton administrateur", token, { token = it }, KeyboardType.Password, secret = true)
            LoginButton(if (token.isBlank()) "Utiliser ce serveur" else "Utiliser ce jeton", {
                Prefs.baseUrl = server
                val typed = token
                scope.launch { if (typed.isBlank()) AuthManager.loadSupabaseConfig() else AuthManager.useToken(typed) }
                onClose()
            }, icon = Icons.Filled.Check, solid = true)
        }
    }
}
