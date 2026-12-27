package fr.trysona.sona.ui

import android.Manifest
import android.bluetooth.BluetoothManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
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
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import fr.trysona.sona.net.SonaApi
import fr.trysona.sona.net.addMoment
import fr.trysona.sona.net.deleteMoment
import fr.trysona.sona.net.listeningPlaces
import fr.trysona.sona.net.moments
import fr.trysona.sona.player.PlayerManager
import fr.trysona.sona.system.CarMode
import kotlinx.coroutines.launch

/** Moments : des réactions (emoji + mot) posées à un instant précis du titre, visibles par les amis. */
@Composable
fun MomentsScreen(nav: Nav) {
    val player by PlayerManager.state.collectAsStateCompat()
    val track = player.current
    var refresh by remember { mutableStateOf(0) }
    val scope = rememberCoroutineScope()
    Column(Modifier.fillMaxSize().statusBarsPadding()) {
        PageTitleBar("Moments", nav)
        if (track == null) { EmptyState("Rien en lecture", "Lance un titre pour voir et poser des moments."); return@Column }
        Text("${track.shownTitle} — ${track.artistLine}", style = Typo.headline, color = Color.White, modifier = Modifier.padding(horizontal = 20.dp))
        Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp), horizontalArrangement = Arrangement.SpaceEvenly) {
            listOf("🔥", "❤️", "😭", "🤯", "👏", "🎉").forEach { e ->
                TextButton({ scope.launch { runCatching { SonaApi.addMoment(track, PlayerManager.positionMs() / 1000.0, e) }; refresh++ } }) { Text(e, style = Typo.title) }
            }
        }
        val state by load(track.id to refresh) { SonaApi.moments(track) }
        Loaded(state) { list ->
            if (list.isEmpty()) EmptyState("Aucun moment", "Touche un emoji pendant que le titre joue : il se pose à cet instant.")
            else LazyColumn(contentPadding = PaddingValues(bottom = 16.dp)) {
                items(list.sortedBy { it.position }, key = { it.id }) { m ->
                    Row(Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                        TextButton({ PlayerManager.seekTo((m.position * 1000).toLong()) }) { Text("%d:%02d".format(m.position.toInt() / 60, m.position.toInt() % 60), color = Tone.secondary) }
                        Text("${m.emoji} ${m.text ?: ""}  — ${m.name}", Modifier.weight(1f), color = Color.White)
                        if (m.isMe) TextButton({ scope.launch { runCatching { SonaApi.deleteMoment(m.id) }; refresh++ } }) { Text("✕", color = Tone.danger) }
                    }
                }
            }
        }
    }
}

/** Carte d'écoute : les lieux où tu écoutes (arrondis à ~1 km), ouverts dans l'appli de cartes. */
@Composable
fun MapScreen(nav: Nav) {
    val state by load(Unit) { SonaApi.listeningPlaces() }
    val context = LocalContext.current
    Column(Modifier.fillMaxSize().statusBarsPadding()) {
        PageTitleBar("Carte d'écoute", nav)
        Loaded(state) { places ->
            if (places.isEmpty()) EmptyState("Aucun lieu", "Autorise la localisation dans Réglages pour placer tes écoutes sur la carte.")
            else LazyColumn(contentPadding = PaddingValues(bottom = 16.dp)) {
                items(places.sortedByDescending { it.plays }, key = { "${it.lat},${it.lon}" }) { p ->
                    CardRow("${nb(p.plays, "écoute")}${p.topArtist?.let { " · $it" } ?: ""}", p.topTracks.take(2).joinToString(" · ") { it.title }, p.coverUrl) {
                        context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("geo:${p.lat},${p.lon}?q=${p.lat},${p.lon}")).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                    }
                }
            }
        }
    }
}

/** Choix du Bluetooth de la voiture : la musique repart dès qu'il se connecte (appli déjà lancée). */
@Composable
fun CarDevicePicker() {
    val context = LocalContext.current
    var name by remember { mutableStateOf(CarMode.deviceName) }
    var list by remember { mutableStateOf<List<String>?>(null) }
    fun load() {
        val bm = context.getSystemService(Context.BLUETOOTH_SERVICE) as BluetoothManager
        @android.annotation.SuppressLint("MissingPermission")
        list = runCatching { bm.adapter?.bondedDevices?.mapNotNull { it.name } ?: emptyList() }.getOrDefault(emptyList())
    }
    val permission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { if (it) load() }
    Column(Modifier.padding(top = 8.dp)) {
        TextButton({ if (ContextCompat.checkSelfPermission(context, Manifest.permission.BLUETOOTH_CONNECT) == PackageManager.PERMISSION_GRANTED) load() else permission.launch(Manifest.permission.BLUETOOTH_CONNECT) }) {
            Text(if (name.isEmpty()) "Choisir le Bluetooth de la voiture" else "Voiture : $name", color = Tone.secondary)
        }
        list?.forEach { n -> TextButton({ CarMode.deviceName = n; name = n; list = null }) { Text(n, color = Color.White) } }
        if (name.isNotEmpty()) TextButton({ CarMode.deviceName = ""; name = "" }) { Text("Ne plus démarrer automatiquement", color = Tone.tertiary) }
    }
}
