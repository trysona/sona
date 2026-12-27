package fr.trysona.sona.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.VolumeUp
import androidx.compose.material.icons.rounded.Computer
import androidx.compose.material.icons.rounded.FastForward
import androidx.compose.material.icons.rounded.FastRewind
import androidx.compose.material.icons.rounded.PhoneIphone
import androidx.compose.material.icons.rounded.Tv
import androidx.compose.material.icons.rounded.Vrpano
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import fr.trysona.sona.connect.ConnectDevice
import fr.trysona.sona.connect.ConnectManager
import fr.trysona.sona.connect.TvApi
import fr.trysona.sona.player.PlayerManager
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

private fun icon(kind: String): ImageVector = when (kind) { "tv" -> Icons.Rounded.Tv; "iphone" -> Icons.Rounded.PhoneIphone; "quest" -> Icons.Rounded.Vrpano; else -> Icons.Rounded.Computer }

/** L'appareil que ce téléphone pilote, s'il est toujours connecté. */
@Composable
fun rememberRemote(): ConnectDevice? {
    val target by ConnectManager.remoteTarget.collectAsStateCompat()
    val devices by ConnectManager.devices.collectAsStateCompat()
    return devices.firstOrNull { it.id == target && !it.isMe }
}

/** « Appareils » : Sona Connect (reprendre ici, piloter, envoyer vers) et TV / PS5. */
@Composable
fun DevicesScreen(nav: Nav) {
    val devices by ConnectManager.devices.collectAsStateCompat()
    val session by ConnectManager.session.collectAsStateCompat()
    val player by PlayerManager.state.collectAsStateCompat()
    val remote = rememberRemote()
    var tvRefresh by remember { mutableStateOf(0) }
    val tvs by load(tvRefresh) { runCatching { TvApi.screens() }.getOrDefault(emptyList()) }
    var pairing by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    LaunchedEffect(Unit) { ConnectManager.sync() }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 24.dp)) {
        item { PageTitleBar("Appareils", nav) }
        if (remote != null) item {
            Card {
                Text("Connecté à ${remote.name}", style = Typo.headline, color = Color.White)
                Text("Ce que tu lances ici joue là-bas.", style = Typo.rowSubtitle, color = Tone.secondary)
                RemoteActions(remote)
            }
        } else session?.takeIf { it.deviceId != ConnectManager.deviceId }?.let { s ->
            item {
                Card {
                    Text("Sur ${s.deviceName}", style = Typo.caption, color = Tone.secondary)
                    Text("${s.track.shownTitle} — ${s.track.artistLine}", style = Typo.headline, color = Color.White, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    PillButton("Reprendre ici", { ConnectManager.takeOver(s) }, Modifier.padding(top = 8.dp))
                }
            }
        }
        item { SectionTitle("Appareils Sona") }
        val others = devices.filter { !it.isMe }
        if (others.isEmpty()) item { Text("Aucun autre appareil connecté. Ouvre Sona sur ton ordinateur, ta TV ou un autre téléphone.", style = Typo.rowSubtitle, color = Tone.secondary, modifier = Modifier.padding(horizontal = 20.dp)) }
        items(others, key = { it.id }) { d ->
            Card {
                Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
                    Icon(icon(d.kind), null, Modifier.size(28.dp), tint = if (d.id == remote?.id) Tone.accent else Color.White)
                    Column(Modifier.weight(1f)) {
                        Text(d.name, style = Typo.rowTitle, color = Color.White, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Text(d.track?.let { "${it.shownTitle} — ${it.artistLine}" } ?: "Rien en lecture", style = Typo.rowSubtitle, color = Tone.secondary, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                    if (d.playing) EqualizerBars(true, Modifier.size(18.dp), Tone.accent)
                }
                if (d.id != remote?.id) Row(Modifier.padding(top = 10.dp), Arrangement.spacedBy(8.dp)) {
                    Chip("Piloter", Modifier.weight(1f)) { ConnectManager.setRemote(d.id) }
                    if (player.current != null) Chip("Envoyer ma musique", Modifier.weight(1.4f)) { ConnectManager.sendTo(d) }
                    else if (d.track != null) Chip("Reprendre ici", Modifier.weight(1.4f)) { ConnectManager.listenHere(d) }
                }
            }
        }
        item { SectionTitle("TV / PS5") }
        items((tvs as? Load.Done)?.value.orEmpty(), key = { it.screenId }) { tv ->
            Card {
                Text(tv.name, style = Typo.rowTitle, color = Color.White)
                Row(Modifier.padding(top = 10.dp), Arrangement.spacedBy(8.dp)) {
                    if (player.queue.isNotEmpty()) Chip("Lire dessus", Modifier.weight(1f)) { scope.launch { runCatching { TvApi.play(tv.screenId, player.queue.drop(player.index.coerceAtLeast(0)).take(30)) }.onSuccess { PlayerManager.player.pause() }.onFailure { PlayerManager.say(it.message ?: "La TV ne répond pas") } } }
                    Chip("Lecture/pause", Modifier.weight(1f)) { scope.launch { runCatching { TvApi.control(tv.screenId, "toggle") } } }
                    Chip("Suivant", Modifier.weight(0.8f)) { scope.launch { runCatching { TvApi.control(tv.screenId, "next") } } }
                }
                TextButton({ scope.launch { runCatching { TvApi.unpair(tv.screenId) }; tvRefresh++ } }) { Text("Retirer cette TV", color = Tone.danger) }
            }
        }
        item { PillButton("Associer une TV (code YouTube)", { pairing = true }, Modifier.padding(20.dp), secondary = true) }
    }
    if (pairing) NameDialog("Code affiché sur la TV (YouTube > Associer avec un code)", "", { pairing = false }) { code -> scope.launch { runCatching { TvApi.pair(code.replace(" ", "")) }.onFailure { PlayerManager.say(it.message ?: "Code refusé") }; tvRefresh++ } }
}

@Composable
private fun Card(content: @Composable ColumnScope.() -> Unit) =
    Column(Modifier.padding(horizontal = 20.dp, vertical = 5.dp).fillMaxWidth().background(Tone.surface, RoundedCornerShape(16.dp)).padding(14.dp), content = content)

@Composable
private fun Chip(label: String, modifier: Modifier, onClick: () -> Unit) =
    Box(modifier.height(40.dp).pressable(onClick = onClick).background(Tone.surfaceStrong, CircleShape).padding(horizontal = 10.dp), Alignment.Center) { FitText(label, 14f, FontWeight.SemiBold, min = 0.7f) }

/** « Reprendre ici » et « Se déconnecter » : les deux agissent tout de suite. */
@Composable
private fun RemoteActions(device: ConnectDevice, done: () -> Unit = {}) {
    if (device.track != null) PillButton("Reprendre ici", { done(); ConnectManager.listenHere(device) }, Modifier.padding(top = 12.dp))
    PillButton("Se déconnecter de ${device.name}", { done(); ConnectManager.release() }, Modifier.padding(top = 10.dp), secondary = true)
}

/** Accueil : la musique laissée sur un autre appareil se reprend d'un doigt, si rien ne joue ici. */
@Composable
fun ConnectResume() {
    val session by ConnectManager.session.collectAsStateCompat()
    val player by PlayerManager.state.collectAsStateCompat()
    val s = session ?: return
    if (s.deviceId == ConnectManager.deviceId || s.ageSeconds > 6 * 3600 || player.playing || rememberRemote() != null) return
    Row(
        Modifier.padding(horizontal = Shelf.margin).padding(bottom = 26.dp).fillMaxWidth().background(Tone.surface, RoundedCornerShape(Shelf.posterRadius)).padding(12.dp),
        Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
    ) {
        Artwork(s.track.coverUrl, 48.dp, corner = 6.dp)
        Column(Modifier.weight(1f)) {
            Text(s.track.shownTitle, style = Typo.rowTitle, color = Color.White, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text("Sur ${s.deviceName}", style = Typo.rowSubtitle, color = Tone.secondary, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        Box(Modifier.height(38.dp).pressable { ConnectManager.takeOver(s) }.background(Color.White, CircleShape).padding(horizontal = 14.dp), Alignment.Center) { Text("Reprendre ici", style = Typo.rowSubtitle, fontWeight = FontWeight.SemiBold, color = Color.Black) }
    }
}

/** Un appareil voisin (casque, TV…) demande l'accès au compte : un appui suffit. */
@Composable
fun LoginRequestDialog() {
    val ask by ConnectManager.loginRequest.collectAsStateCompat()
    val r = ask ?: return
    AlertDialog(onDismissRequest = {}, containerColor = Color(0xFF1C1C1E), title = { Text("${r.name.ifBlank { "Un appareil" }} veut se connecter", color = Color.White) },
        text = { Text("Le code affiché sur son écran doit être ${r.userCode}. Si tu ne reconnais pas l'appareil, refuse.", color = Tone.secondary) },
        confirmButton = { TextButton({ ConnectManager.answerLogin(r, true) }) { Text("Autoriser") } },
        dismissButton = { TextButton({ ConnectManager.answerLogin(r, false) }) { Text("Refuser") } })
}

/** Où en est l'autre appareil : sa dernière position connue, avancée ici tant qu'il joue. */
@Composable
private fun remoteSeconds(d: ConnectDevice): Double {
    val base = d.position ?: 0.0
    return produceState(base, d.id, d.track?.id, base, d.playing) {
        val start = System.currentTimeMillis()
        value = base
        while (d.playing) { delay(500); value = base + (System.currentTimeMillis() - start) / 1000.0 }
    }.value
}

/** Mini-télécommande : la musique joue sur un autre appareil (PC, TV…) que ce téléphone pilote ; un toucher l'ouvre en grand. */
@Composable
fun RemoteMiniPlayer(device: ConnectDevice) {
    var open by remember { mutableStateOf(false) }
    val haptic = rememberHaptic()
    Row(
        Modifier.fillMaxWidth().height(68.dp).pressable(scale = 0.98f) { open = true }.clip(RoundedCornerShape(30.dp)).background(Color(0xFF1E1E22)).padding(start = 12.dp, end = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Artwork(device.track?.coverUrl, 46.dp, circle = true)
        Column(Modifier.weight(1f).padding(horizontal = 12.dp)) {
            Text(device.track?.shownTitle ?: "Rien en lecture", style = Typo.rowTitle.copy(fontSize = 15.sp), color = Color.White, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text("Sur ${device.name}", style = Typo.rowSubtitle.copy(fontSize = 13.sp), color = Tone.accent, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        Box(Modifier.size(48.dp).pressable(scale = 0.85f) { haptic(); ConnectManager.command(device.id, if (device.playing) "pause" else "play") }, Alignment.Center) { PlayPauseIcon(device.playing, 32.dp) }
        Box(Modifier.size(48.dp).pressable(scale = 0.85f) { haptic(); ConnectManager.command(device.id, "next") }, Alignment.Center) { Icon(Icons.Rounded.FastForward, "Suivant", Modifier.size(28.dp), tint = Color.White) }
    }
    if (open) RemoteSheet(device) { open = false }
}

/** La télécommande en grand : pochette, avance, commandes, volume, puis « Reprendre ici » et « Se déconnecter ». */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun RemoteSheet(device: ConnectDevice, close: () -> Unit) {
    ModalBottomSheet(close, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true), containerColor = Color(0xFF111113)) {
        Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 26.dp).padding(bottom = 24.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Row(Modifier.background(Tone.accent.copy(alpha = 0.2f), CircleShape).padding(horizontal = 14.dp, vertical = 8.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
                Icon(icon(device.kind), null, Modifier.size(18.dp), tint = Tone.accent)
                Text("Connecté à ${device.name}", style = Typo.rowSubtitle, fontWeight = FontWeight.SemiBold, color = Tone.accent, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            val track = device.track
            Box(Modifier.padding(top = 20.dp).fillMaxWidth(0.82f).aspectRatio(1f).clip(RoundedCornerShape(14.dp)).background(Tone.surfaceStrong)) { FillArt(track?.coverUrl) }
            Column(Modifier.fillMaxWidth().padding(top = 20.dp)) {
                Text(track?.shownTitle ?: "Rien en lecture", style = Typo.title, color = Color.White, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(track?.artistLine.orEmpty(), style = Typo.body.copy(fontSize = 18.sp), color = Tone.secondary, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            val total = track?.durationSeconds?.takeIf { it > 0 }
            val now = remoteSeconds(device)
            if (total != null) {
                var drag by remember(track.id) { mutableStateOf<Float?>(null) }
                // La position demandée tient jusqu'à ce que l'appareil donne la sienne.
                var asked by remember(track.id, device.position) { mutableStateOf<Float?>(null) }
                val at01 = drag ?: asked ?: (now / total).toFloat().coerceIn(0f, 1f)
                Bar(at01, "Position dans le titre", { drag = it }, { asked = it; ConnectManager.command(device.id, "seek", position = it.toDouble() * total) }, Modifier.fillMaxWidth().padding(top = 14.dp))
                Row(Modifier.fillMaxWidth()) {
                    val at = (at01 * total).toInt().coerceIn(0, total)
                    Text("%d:%02d".format(at / 60, at % 60), Modifier.weight(1f), style = Typo.caption, color = Tone.tertiary)
                    Text("-%d:%02d".format((total - at) / 60, (total - at) % 60), style = Typo.caption, color = Tone.tertiary)
                }
            }
            Row(Modifier.fillMaxWidth().padding(vertical = 10.dp), Arrangement.SpaceEvenly, Alignment.CenterVertically) {
                Big(Icons.Rounded.FastRewind, "Précédent") { ConnectManager.command(device.id, "previous") }
                Box(Modifier.size(80.dp).pressable(scale = 0.85f) { ConnectManager.command(device.id, if (device.playing) "pause" else "play") }, Alignment.Center) { PlayPauseIcon(device.playing, 62.dp) }
                Big(Icons.Rounded.FastForward, "Suivant") { ConnectManager.command(device.id, "next") }
            }
            device.volume?.let { v ->
                var asked by remember(v) { mutableStateOf<Float?>(null) }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Icon(Icons.AutoMirrored.Rounded.VolumeUp, null, Modifier.size(20.dp), tint = Tone.tertiary)
                    Bar(asked ?: v.toFloat().coerceIn(0f, 1f), "Volume", {}, { asked = it; ConnectManager.command(device.id, "volume", volume = it.toDouble()) }, Modifier.weight(1f).padding(start = 12.dp))
                }
            }
            RemoteActions(device, close)
        }
    }
}

@Composable
private fun Big(icon: ImageVector, label: String, onClick: () -> Unit) =
    Box(Modifier.size(72.dp).pressable(scale = 0.82f, onClick = onClick), Alignment.Center) { Icon(icon, label, Modifier.size(44.dp), tint = Color.White) }
