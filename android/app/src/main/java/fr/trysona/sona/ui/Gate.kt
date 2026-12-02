package fr.trysona.sona.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Logout
import androidx.compose.material.icons.filled.Person
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.WifiOff
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import fr.trysona.sona.auth.AuthManager
import fr.trysona.sona.auth.AuthState
import fr.trysona.sona.auth.SupabaseAuth
import fr.trysona.sona.net.Prefs
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** Aiguillage selon le compte, comme `AppGate` : connexion, attente d'un admin, refus, sanction, app. */
@Composable
fun AppGate() {
    val state by AuthManager.state.collectAsState()
    val offline by AuthManager.offline.collectAsState()
    Box(Modifier.fillMaxSize().background(Tone.background)) {
        when (val s = state) {
            AuthState.Checking -> CircularProgressIndicator(Modifier.align(Alignment.Center), color = Color.White)
            AuthState.SignedOut -> LoginScreen()
            is AuthState.Unreachable -> if (offline) MainShell(startOnLibrary = true) else UnreachableScreen(s.message)
            is AuthState.Sanctioned -> SanctionScreen(s)
            is AuthState.Pending -> PendingScreen(s.account.name, rejected = false)
            is AuthState.Rejected -> PendingScreen(s.account.name, rejected = true)
            is AuthState.Approved -> MainShell()
        }
    }
}

@Composable
private fun CenterColumn(content: @Composable () -> Unit) {
    Column(
        Modifier.fillMaxSize().statusBarsPadding().verticalScroll(rememberScrollState()).padding(horizontal = 28.dp),
        verticalArrangement = Arrangement.Center, horizontalAlignment = Alignment.CenterHorizontally,
    ) { content() }
}

@Composable
private fun field(label: String, value: String, onChange: (String) -> Unit, secure: Boolean = false, keyboard: KeyboardType = KeyboardType.Uri) {
    OutlinedTextField(
        value, onChange, Modifier.fillMaxWidth().padding(vertical = 4.dp), singleLine = true, placeholder = { Text(label, color = Tone.tertiary) },
        visualTransformation = if (secure) PasswordVisualTransformation() else androidx.compose.ui.text.input.VisualTransformation.None,
        keyboardOptions = KeyboardOptions(keyboardType = if (secure) KeyboardType.Password else keyboard),
        shape = androidx.compose.foundation.shape.RoundedCornerShape(14.dp),
        colors = OutlinedTextFieldDefaults.colors(
            focusedContainerColor = Tone.surface, unfocusedContainerColor = Tone.surface,
            focusedBorderColor = Tone.surfaceStrong, unfocusedBorderColor = Color.Transparent, cursorColor = Color.White,
        ),
    )
}

@Composable
fun LoginScreen() {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val working by AuthManager.working.collectAsState()
    val error by AuthManager.error.collectAsState()
    val supabase by AuthManager.supabaseEnabled.collectAsState()
    var email by remember { mutableStateOf("") }
    var password by remember { mutableStateOf("") }
    var showServer by remember { mutableStateOf(false) }
    var server by remember { mutableStateOf(Prefs.baseUrl) }
    var showToken by remember { mutableStateOf(false) }
    var token by remember { mutableStateOf("") }
    LaunchedEffect(Unit) { AuthManager.loadSupabaseConfig() }

    CenterColumn {
        Text("Sona", style = Typo.hero, color = Tone.primary)
        Text("Ta musique, tes stats. Sur invitation.", style = Typo.body, color = Tone.secondary, modifier = Modifier.padding(top = 6.dp, bottom = 28.dp))
        if (supabase) {
            field("E-mail", email, { email = it }, keyboard = KeyboardType.Email)
            field("Mot de passe", password, { password = it }, secure = true)
            Spacer(Modifier.height(10.dp))
            PillButton("Se connecter", { scope.launch { AuthManager.signIn(email, password) } }, icon = Icons.Filled.Person,
                loading = working, enabled = email.isNotBlank() && password.isNotEmpty())
            Text("ou", style = Typo.rowSubtitle, color = Tone.tertiary, modifier = Modifier.padding(vertical = 10.dp))
            SupabaseAuth.providers.forEach { (id, name) ->
                PillButton(name, { scope.launch { AuthManager.signIn(id, context) } }, secondary = true, modifier = Modifier.padding(bottom = 8.dp))
            }
        } else {
            CircularProgressIndicator(color = Color.White, modifier = Modifier.padding(16.dp))
            Text("Connexion au serveur…", style = Typo.rowSubtitle, color = Tone.secondary)
        }
        val lastfm by AuthManager.lastfmEnabled.collectAsState()
        if (lastfm) PillButton("Se connecter avec Last.fm", { scope.launch { AuthManager.signInWithLastfm(context) } }, Modifier.padding(top = 8.dp), secondary = true)
        error?.let { Text(it, style = Typo.rowSubtitle, color = Tone.danger, textAlign = TextAlign.Center, modifier = Modifier.padding(top = 10.dp)) }
        if (showServer) {
            field("Adresse du serveur", server, { server = it })
            PillButton("Enregistrer", { Prefs.baseUrl = server; scope.launch { AuthManager.loadSupabaseConfig() } }, secondary = true)
        }
        if (showToken) {
            field("Jeton administrateur", token, { token = it }, secure = true)
            PillButton("Utiliser ce jeton", { scope.launch { AuthManager.useToken(token) } }, secondary = true, loading = working)
        }
        LinkButton(if (showServer) "Masquer le serveur" else "Changer de serveur", { showServer = !showServer })
        LinkButton(if (showToken) "Annuler" else "J'ai un jeton", { showToken = !showToken })
    }
}

@Composable
private fun SignOutButton() {
    val scope = rememberCoroutineScope()
    PillButton("Se déconnecter", { scope.launch { AuthManager.signOut() } }, icon = Icons.Filled.Logout, secondary = true, modifier = Modifier.padding(top = 24.dp))
}

@Composable
fun SanctionScreen(s: AuthState.Sanctioned) {
    val suspended = s.status == "suspended"
    CenterColumn {
        Text(if (suspended) "Compte suspendu" else "Compte banni", style = Typo.largeTitle, color = Tone.primary)
        s.reason?.takeIf { it.isNotBlank() }?.let { Text(it, style = Typo.body, color = Tone.secondary, textAlign = TextAlign.Center, modifier = Modifier.padding(top = 12.dp)) }
        s.until?.let { Text("Jusqu'au ${it.take(16).replace('T', ' ')}", style = Typo.body, color = Tone.secondary, modifier = Modifier.padding(top = 8.dp)) }
        Text("Tu peux contester cette décision depuis le site, en te connectant sur trysona.fr.", style = Typo.rowSubtitle, color = Tone.tertiary,
            textAlign = TextAlign.Center, modifier = Modifier.padding(top = 16.dp))
        SignOutButton()
    }
}

@Composable
fun PendingScreen(name: String, rejected: Boolean) {
    // L'écran se met à jour tout seul : on relit le compte toutes les quelques secondes.
    LaunchedEffect(rejected) { while (true) { delay(5000); AuthManager.refresh() } }
    CenterColumn {
        Text(if (rejected) "Accès refusé" else "Demande envoyée", style = Typo.largeTitle, color = Tone.primary)
        Text(
            if (rejected) "Un administrateur n'a pas accordé l'accès à $name."
            else "Salut $name ! Un administrateur doit accepter ton compte avant que tu puisses entrer. Cet écran se met à jour tout seul.",
            style = Typo.body, color = Tone.secondary, textAlign = TextAlign.Center, modifier = Modifier.padding(top = 12.dp),
        )
        SignOutButton()
    }
}

@Composable
fun UnreachableScreen(message: String) {
    val scope = rememberCoroutineScope()
    var retrying by remember { mutableStateOf(false) }
    CenterColumn {
        Icon(Icons.Filled.WifiOff, null, tint = Tone.secondary, modifier = Modifier.padding(bottom = 12.dp))
        Text("Serveur injoignable", style = Typo.title, color = Tone.primary)
        Text(message, style = Typo.rowSubtitle, color = Tone.secondary, textAlign = TextAlign.Center, modifier = Modifier.padding(top = 8.dp, bottom = 20.dp))
        PillButton("Réessayer", { scope.launch { retrying = true; AuthManager.refresh(); retrying = false } }, icon = Icons.Filled.Refresh, loading = retrying)
        PillButton("Écouter hors ligne", { AuthManager.offline.value = true }, secondary = true, modifier = Modifier.padding(top = 8.dp))
        LinkButton("Se déconnecter", { scope.launch { AuthManager.signOut() } })
    }
}
