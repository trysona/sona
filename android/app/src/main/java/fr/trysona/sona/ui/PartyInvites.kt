package fr.trysona.sona.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Popup
import fr.trysona.sona.net.Friend
import fr.trysona.sona.net.SonaApi
import fr.trysona.sona.net.friends
import fr.trysona.sona.party.PartyInvite
import fr.trysona.sona.party.PartyManager
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** Hôte ou modérateur : choisir les amis à inviter. Ils reçoivent un bandeau dans leur appli. */
@Composable
fun PartyInviteDialog(code: String, close: () -> Unit) {
    var friends by remember { mutableStateOf<List<Friend>?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    val invited = remember { mutableStateListOf<Int>() }
    val scope = rememberCoroutineScope()
    LaunchedEffect(code) {
        try { friends = with(SonaApi) { friends() } } catch (e: Exception) { error = e.message }
    }
    AlertDialog(
        onDismissRequest = close,
        confirmButton = { TextButton(close) { Text("OK") } },
        title = { Text("Inviter") },
        text = {
            Column {
                error?.let { Text(it, color = Tone.danger) }
                if (friends?.isEmpty() == true) Text("Aucun ami pour l'instant.")
                LazyColumn(Modifier.heightIn(max = 360.dp)) {
                    items(friends.orEmpty()) { f ->
                        Row(Modifier.fillMaxWidth().padding(vertical = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                            Artwork(f.avatarUrl, 40.dp, circle = true)
                            Text(f.displayName ?: f.username, Modifier.weight(1f).padding(horizontal = 12.dp))
                            TextButton({
                                scope.launch {
                                    try { PartyManager.invite(code, f.accountId); invited.add(f.accountId); error = null } catch (e: Exception) { error = e.message }
                                }
                            }, enabled = f.accountId !in invited) { Text(if (f.accountId in invited) "Invité ✓" else "Inviter") }
                        }
                    }
                }
            }
        },
    )
}

/** Invitations reçues : un bandeau en haut de l'appli, relu toutes les 5 secondes. */
@Composable
fun PartyInviteBanner(open: () -> Unit) {
    var invite by remember { mutableStateOf<PartyInvite?>(null) }
    val scope = rememberCoroutineScope()
    LaunchedEffect(Unit) {
        while (true) {
            runCatching { PartyManager.invites() }.onSuccess { list -> invite = list.firstOrNull { it.code != PartyManager.state.value?.code } }
            delay(5000)
        }
    }
    val asked = invite ?: return
    Popup(alignment = Alignment.TopCenter) {
        Row(
            Modifier.statusBarsPadding().padding(12.dp).fillMaxWidth().background(Color(0xFF1C1C1E), RoundedCornerShape(20.dp)).padding(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Artwork(asked.avatarUrl, 40.dp, circle = true)
            Column(Modifier.weight(1f).padding(horizontal = 12.dp)) {
                Text(asked.from, style = Typo.rowSubtitle, color = Color.White)
                Text("t'invite à écouter ensemble", style = Typo.rowSubtitle, color = Tone.secondary)
            }
            TextButton({ invite = null; PartyManager.join(asked.code); open() }) { Text("Rejoindre", color = Color.White) }
            IconButton({ invite = null; scope.launch { runCatching { PartyManager.decline(asked.code) } } }) { Icon(Icons.Filled.Close, "Ignorer", tint = Color.White) }
        }
    }
}
