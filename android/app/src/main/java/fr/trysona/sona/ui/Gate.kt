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
        UpdateDialog()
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
