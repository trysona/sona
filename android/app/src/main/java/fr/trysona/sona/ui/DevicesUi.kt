package fr.trysona.sona.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import fr.trysona.sona.connect.ConnectManager
import fr.trysona.sona.connect.TvApi
import fr.trysona.sona.player.PlayerManager
import kotlinx.coroutines.launch

/** « Appareils » : Sona Connect (reprendre ici, envoyer vers, piloter) et TV / PS5. */
@Composable
fun DevicesScreen(nav: Nav) {
    val devices by ConnectManager.devices.collectAsState()
    val session by ConnectManager.session.collectAsState()
    val message by ConnectManager.message.collectAsState()
    val player by PlayerManager.state.collectAsState()
    var tvRefresh by remember { mutableStateOf(0) }
    val tvs by load(tvRefresh) { runCatching { TvApi.screens() }.getOrDefault(emptyList()) }
    var pairing by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    LaunchedEffectSync()
    LazyColumn(Modifier.fillMaxSize().statusBarsPadding(), contentPadding = PaddingValues(bottom = 24.dp)) {
        item { PageTitleBar("Appareils", nav) }
        message?.let { item { Text(it, color = Tone.secondary, modifier = Modifier.padding(horizontal = 20.dp)) } }
        session?.takeIf { it.deviceId != ConnectManager.deviceId }?.let { s ->
            item {
                Column(Modifier.padding(20.dp)) {
                    Text("Sur ${s.deviceName}", style = Typo.caption, color = Tone.secondary)
                    Text("${s.track.title} — ${s.track.artist}", style = Typo.headline, color = Color.White)
                    PillButton("Reprendre ici", { ConnectManager.takeOver(s) }, Modifier.padding(top = 8.dp))
                }
            }
        }
        item { SectionTitle("Appareils Sona") }
        if (devices.isEmpty()) item { Text("Aucun autre appareil connecté.", color = Tone.secondary, modifier = Modifier.padding(horizontal = 20.dp)) }
        items(devices.filter { !it.isMe }, key = { it.id }) { d ->
            Column(Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 8.dp)) {
                Text(d.name + if (d.playing) "  ▶" else "", style = Typo.rowTitle, color = Color.White)
                d.track?.let { Text("${it.title} — ${it.artist}", style = Typo.rowSubtitle, color = Tone.secondary) }
                Row {
                    TextButton({ ConnectManager.setRemote(d.id) }) { Text("Piloter") }
                    TextButton({ ConnectManager.command(d.id, if (d.playing) "pause" else "play") }) { Text(if (d.playing) "Pause" else "Lecture") }
                    TextButton({ ConnectManager.command(d.id, "previous") }) { Text("⏮") }
                    TextButton({ ConnectManager.command(d.id, "next") }) { Text("⏭") }
                    if (player.current != null) TextButton({ ConnectManager.sendTo(d) }) { Text("Envoyer ici") }
                }
            }
        }
        item { SectionTitle("TV / PS5") }
        (tvs as? Load.Done)?.value?.let { list ->
            items(list, key = { it.screenId }) { tv ->
                Column(Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 8.dp)) {
                    Text(tv.name, style = Typo.rowTitle, color = Color.White)
                    Row {
                        if (player.queue.isNotEmpty()) TextButton({ scope.launch { runCatching { TvApi.play(tv.screenId, player.queue.drop(player.index.coerceAtLeast(0)).take(30)) }; PlayerManager.player.pause() } }) { Text("Écouter ici") }
                        TextButton({ scope.launch { runCatching { TvApi.control(tv.screenId, "toggle") } } }) { Text("Lecture/pause") }
                        TextButton({ scope.launch { runCatching { TvApi.control(tv.screenId, "next") } } }) { Text("⏭") }
                        TextButton({ scope.launch { runCatching { TvApi.unpair(tv.screenId) }; tvRefresh++ } }) { Text("Retirer", color = Tone.danger) }
                    }
                }
            }
        }
        item { PillButton("Associer une TV (code YouTube)", { pairing = true }, Modifier.padding(20.dp), secondary = true) }
    }
    if (pairing) NameDialog("Code affiché sur la TV (YouTube > Associer avec un code)", "", { pairing = false }) { code -> scope.launch { runCatching { TvApi.pair(code.replace(" ", "")) }; tvRefresh++ } }
}

@Composable
private fun LaunchedEffectSync() = androidx.compose.runtime.LaunchedEffect(Unit) { ConnectManager.sync() }

/** Un appareil voisin (casque, TV…) demande l'accès au compte : un appui suffit. */
@Composable
fun LoginRequestDialog() {
    val ask by ConnectManager.loginRequest.collectAsState()
    val r = ask ?: return
    AlertDialog(onDismissRequest = {}, containerColor = Color(0xFF1C1C1E), title = { Text("${r.name.ifBlank { "Un appareil" }} veut se connecter", color = Color.White) },
        text = { Text("Le code affiché sur son écran doit être ${r.userCode}. Si tu ne reconnais pas l'appareil, refuse.", color = Tone.secondary) },
        confirmButton = { TextButton({ ConnectManager.answerLogin(r, true) }) { Text("Autoriser") } },
        dismissButton = { TextButton({ ConnectManager.answerLogin(r, false) }) { Text("Refuser") } })
}

/** Mini-télécommande : la musique joue sur un autre appareil (PC, casque…) que ce téléphone pilote. */
@Composable
fun RemoteMiniPlayer() {
    val target by ConnectManager.remoteTarget.collectAsState()
    val devices by ConnectManager.devices.collectAsState()
    val device = devices.firstOrNull { it.id == target } ?: return
    androidx.compose.foundation.layout.Row(
        Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 4.dp).background(Color(0xFF1C1C1E), androidx.compose.foundation.shape.RoundedCornerShape(16.dp)).padding(8.dp),
        verticalAlignment = androidx.compose.ui.Alignment.CenterVertically,
    ) {
        Artwork(device.track?.coverUrl, 44.dp, corner = 6.dp)
        Column(Modifier.weight(1f).padding(horizontal = 12.dp)) {
            Text(device.track?.title ?: "Rien en lecture", style = Typo.rowTitle, color = Color.White, maxLines = 1)
            Text("Sur ${device.name}", style = Typo.rowSubtitle, color = Tone.secondary, maxLines = 1)
        }
        TextButton({ ConnectManager.command(device.id, if (device.playing) "pause" else "play") }) { Text(if (device.playing) "⏸" else "▶", color = Color.White) }
        TextButton({ ConnectManager.command(device.id, "next") }) { Text("⏭", color = Color.White) }
        TextButton({ ConnectManager.setRemote(null) }) { Text("✕", color = Tone.tertiary) }
    }
}
