package fr.trysona.sona.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import fr.trysona.sona.party.PartyManager
import fr.trysona.sona.player.PlayerManager

/** « Écoute ensemble » : lancer ou rejoindre, puis la salle (code, membres, titre en cours, réactions, propositions et votes). */
@Composable
fun PartyScreen(nav: Nav) {
    val state by PartyManager.state.collectAsState()
    val error by PartyManager.error.collectAsState()
    val player by PlayerManager.state.collectAsState()
    var code by remember { mutableStateOf("") }
    var inviting by remember { mutableStateOf(false) }
    state?.code?.let { if (inviting) PartyInviteDialog(it) { inviting = false } }
    val active by load(state == null) { runCatching { PartyManager.active() }.getOrDefault(emptyList()) }
    LazyColumn(Modifier.fillMaxSize().statusBarsPadding(), contentPadding = PaddingValues(bottom = 24.dp)) {
        item {
            Row(verticalAlignment = Alignment.CenterVertically) {
                IconButton(nav.back) { Icon(Icons.Filled.Close, "Fermer", tint = Color.White) }
                Text("Écoute ensemble", style = Typo.largeTitle, color = Color.White)
            }
        }
        error?.let { item { Text(it, color = Tone.danger, modifier = Modifier.padding(20.dp)) } }
        val s = state
        if (s == null) {
            item { PillButton("Lancer une session", { PartyManager.create() }, Modifier.padding(horizontal = 20.dp, vertical = 8.dp)) }
            item {
                Row(Modifier.padding(horizontal = 20.dp), verticalAlignment = Alignment.CenterVertically) {
                    OutlinedTextField(code, { code = it.uppercase() }, Modifier.weight(1f), singleLine = true, label = { Text("Code") })
                    TextButton({ PartyManager.join(code) }, enabled = code.length >= 4) { Text("Rejoindre") }
                }
            }
            (active as? Load.Done)?.value?.takeIf { it.isNotEmpty() }?.let { list ->
                item { SectionTitle("Sessions en cours") }
                items(list) { p -> CardRow("Session de ${p.hostName ?: "?"}", nb(p.members, "personne") + (p.track?.let { " · ${it.shownTitle}" } ?: ""), p.hostAvatarUrl, circle = true) { PartyManager.join(p.code) } }
            }
        } else {
            item {
                Column(Modifier.padding(20.dp)) {
                    Text("Code : ${s.code}", style = Typo.title, color = Color.White)
                    Text(if (s.isHost) "Tu es l'hôte : les autres écoutent ce que tu joues." else "Tu écoutes avec ${s.hostName ?: "l'hôte"}.", style = Typo.rowSubtitle, color = Tone.secondary)
                    Text(s.members.joinToString(", ") { it.name }, style = Typo.rowSubtitle, color = Tone.tertiary, modifier = Modifier.padding(top = 4.dp))
                }
            }
            if (s.isHost || s.role == "moderator") item { PillButton("Inviter un ami", { inviting = true }, Modifier.padding(horizontal = 20.dp, vertical = 8.dp)) }
            s.track?.let { t -> item { SectionTitle("En cours"); TrackRow(t, {}, onArtist = nav::artist, onAlbum = nav::album) } }
            item {
                Row(Modifier.fillMaxWidth().padding(horizontal = 20.dp), horizontalArrangement = Arrangement.SpaceEvenly) {
                    listOf("🔥", "❤️", "👏", "😍", "🎉").forEach { e -> TextButton({ PartyManager.react(e) }) { Text(e, style = Typo.title) } }
                }
                Text(s.reactions.takeLast(8).joinToString("  ") { it.emoji }, Modifier.padding(horizontal = 20.dp), style = Typo.title)
            }
            player.current?.let { cur ->
                if (!s.isHost) item { PillButton("Proposer « ${cur.shownTitle} »", { PartyManager.propose(cur) }, Modifier.padding(20.dp), secondary = true) }
            }
            if (s.queue.isNotEmpty()) {
                item { SectionTitle("Propositions") }
                items(s.queue) { q ->
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Column(Modifier.weight(1f)) { TrackRow(q.track, {}, onArtist = nav::artist, onAlbum = nav::album) }
                        TextButton({ PartyManager.vote(q.id) }) { Text((if (q.voted == true) "▲ " else "△ ") + (q.votes ?: 0), color = Color.White) }
                    }
                }
            }
            item { PillButton("Quitter la session", { PartyManager.leave() }, Modifier.padding(20.dp), secondary = true) }
        }
    }
}
