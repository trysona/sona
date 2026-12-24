package fr.trysona.sona.ui

import androidx.compose.foundation.layout.padding
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import fr.trysona.sona.system.UpdateState
import fr.trysona.sona.system.Updater

/** Nouvelle version : proposée une fois par ouverture, sauf si elle va s'installer toute seule en quittant l'appli. */
@Composable
fun UpdateDialog() {
    val state by Updater.state.collectAsState()
    var dismissed by rememberSaveable { mutableStateOf("") }
    val release = when (val s = state) {
        is UpdateState.Ready -> if (Updater.installsSilently()) return else s.release
        is UpdateState.Available -> s.release
        else -> return
    }
    if (dismissed == release.versionName) return
    AlertDialog(
        onDismissRequest = { dismissed = release.versionName },
        containerColor = Color(0xFF1C1C22), titleContentColor = Color.White, textContentColor = Tone.secondary,
        title = { Text("Nouvelle version de Sona") },
        text = { Text("La version ${release.versionName} est disponible. Tes téléchargements et ton compte restent en place.") },
        confirmButton = { TextButton({ Updater.install() }) { Text("Installer", color = Color.White) } },
        dismissButton = { TextButton({ dismissed = release.versionName }) { Text("Plus tard", color = Tone.secondary) } },
    )
}

/** Réglages : où en est la mise à jour, et le bouton qui va avec. */
@Composable
fun UpdateRow() {
    val state by Updater.state.collectAsState()
    val (label, busy) = when (val s = state) {
        UpdateState.Idle -> "Chercher une mise à jour" to false
        UpdateState.Checking -> "Recherche…" to true
        UpdateState.UpToDate -> "Sona est à jour" to false
        is UpdateState.Available -> "Installer la version ${s.release.versionName}" to false
        is UpdateState.Ready -> "Installer la version ${s.release.versionName}" to false
        is UpdateState.Downloading -> "Téléchargement… ${s.percent} %" to true
        is UpdateState.Failed -> s.message to false
    }
    PillButton(
        label, { if (state is UpdateState.Ready || state is UpdateState.Available) Updater.install() else Updater.checkNow() },
        Modifier.padding(horizontal = 20.dp, vertical = 12.dp), secondary = true, enabled = !busy,
    )
}
