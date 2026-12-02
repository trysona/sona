package fr.trysona.sona.ui

import android.Manifest
import android.annotation.SuppressLint
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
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
import androidx.compose.material.icons.filled.Mic
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedTextField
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
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import fr.trysona.sona.net.AppAccount
import fr.trysona.sona.net.SonaApi
import fr.trysona.sona.net.adminAccounts
import fr.trysona.sona.net.adminDecide
import fr.trysona.sona.net.createPublicLink
import fr.trysona.sona.net.createShare
import fr.trysona.sona.net.deletePublicLink
import fr.trysona.sona.net.exclusives
import fr.trysona.sona.net.publicLink
import fr.trysona.sona.net.publicPageUrl
import fr.trysona.sona.net.recognize
import fr.trysona.sona.net.revokeShare
import fr.trysona.sona.net.shares
import fr.trysona.sona.net.streamingSelftest
import fr.trysona.sona.net.streamingStatus
import fr.trysona.sona.player.PlayerManager
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder

@Composable
private fun PageHeader(title: String, nav: Nav) = Row(verticalAlignment = Alignment.CenterVertically) {
    IconButton(nav.back) { Icon(Icons.Filled.Close, "Fermer", tint = Color.White) }
    Text(title, style = Typo.largeTitle, color = Color.White)
}

/** Ouvre la feuille de partage d'Android avec un lien (équivalent de `ShareLink`). */
fun shareText(context: Context, text: String, subject: String? = null) {
    val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text)
    subject?.let { send.putExtra(Intent.EXTRA_SUBJECT, it) }
    context.startActivity(Intent.createChooser(send, null).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
}

// MARK: - Exclus

@Composable
fun ExclusivesScreen(nav: Nav) {
    val state by load(Unit) { SonaApi.exclusives() }
    var query by remember { mutableStateOf("") }
    var sortByCount by remember { mutableStateOf(false) }
    var artist by remember { mutableStateOf<String?>(null) }
    Column(Modifier.fillMaxSize().statusBarsPadding()) {
        PageHeader(if (artist == null) "Exclus" else artist!!, nav)
        Loaded(state) { all ->
            if (all.isEmpty()) { EmptyState("Aucun exclu", "Les titres inédits ajoutés à la main apparaissent ici."); return@Loaded }
            val tracks = all.filter { query.isBlank() || it.title.contains(query, true) || it.artist.contains(query, true) }
            val shown = artist?.let { a -> tracks.filter { it.artist == a } }
            OutlinedTextField(query, { query = it }, Modifier.fillMaxWidth().padding(horizontal = 16.dp), singleLine = true, placeholder = { Text("Rechercher", color = Tone.tertiary) })
            if (shown != null) {
                LazyColumn { items(shown.size) { i -> TrackRow(shown[i], { PlayerManager.play(shown, i, artist) }, onArtist = nav::artist, onAlbum = nav::album) } }
            } else {
                val groups = tracks.groupBy { it.artist }.toList().let { g -> if (sortByCount) g.sortedByDescending { it.second.size } else g.sortedBy { it.first.lowercase() } }
                Row { TextButton({ sortByCount = false }) { Text("A–Z", color = if (!sortByCount) Color.White else Tone.tertiary) }; TextButton({ sortByCount = true }) { Text("Plus d'exclus", color = if (sortByCount) Color.White else Tone.tertiary) } }
                LazyColumn { items(groups) { (name, list) -> CardRow(name, "${list.size} titres", list.firstOrNull()?.coverUrl) { artist = name } } }
            }
        }
    }
}

// MARK: - Liens de partage et page publique

@Composable
fun SharesScreen(nav: Nav) {
    var refresh by remember { mutableStateOf(0) }
    val state by load(refresh) { SonaApi.shares() }
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    Column(Modifier.fillMaxSize().statusBarsPadding()) {
        PageHeader("Liens de partage", nav)
        Loaded(state) { list ->
            if (list.isEmpty()) EmptyState("Aucun lien", "Partage un titre, un album ou une playlist depuis son menu.")
            else LazyColumn(contentPadding = PaddingValues(bottom = 16.dp)) {
                items(list, key = { it.token }) { s ->
                    Column {
                        CardRow(s.title, "${s.kindLabel} · ${s.views} vues" + (if (!s.active) " · révoqué" else ""), s.coverUrl) { if (s.active) shareText(context, s.url, s.title) }
                        if (s.active) TextButton({ scope.launch { runCatching { SonaApi.revokeShare(s.token) }; refresh++ } }, Modifier.padding(start = 12.dp)) { Text("Révoquer", color = Tone.danger) }
                    }
                }
            }
        }
    }
}

/** Crée un lien de partage (valable 7 jours) puis ouvre la feuille de partage. */
fun createAndShare(scope: kotlinx.coroutines.CoroutineScope, context: Context, kind: String, source: String, id: String) {
    scope.launch {
        runCatching { SonaApi.createShare(kind, source, id, 24 * 7) }.getOrNull()?.let { shareText(context, it.url, it.title) }
    }
}

@Composable
fun PublicLinkScreen(nav: Nav) {
    var token by remember { mutableStateOf<String?>(null) }
    var loaded by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    androidx.compose.runtime.LaunchedEffect(Unit) { token = runCatching { SonaApi.publicLink().token }.getOrNull(); loaded = true }
    Column(Modifier.fillMaxSize().statusBarsPadding()) {
        PageHeader("Page « J'écoute »", nav)
        Column(Modifier.padding(20.dp)) {
            Text("Une page publique qui montre ce que tu écoutes en direct, à partager avec n'importe qui.", style = Typo.body, color = Tone.secondary)
            if (!loaded) CircularProgressIndicator(color = Color.White, modifier = Modifier.padding(20.dp))
            else if (token == null) PillButton("Créer ma page", { scope.launch { token = runCatching { SonaApi.createPublicLink().token }.getOrNull() } }, Modifier.padding(top = 20.dp))
            else {
                val url = SonaApi.publicPageUrl(token!!)
                Text(url, style = Typo.rowSubtitle, color = Color.White, modifier = Modifier.padding(vertical = 16.dp))
                PillButton("Partager le lien", { shareText(context, url, "J'écoute sur Sona") })
                PillButton("Désactiver la page", { scope.launch { runCatching { SonaApi.deletePublicLink() }; token = null } }, Modifier.padding(top = 8.dp), secondary = true)
            }
        }
    }
}

// MARK: - Administration

@Composable
fun AdminScreen(nav: Nav, streaming: Boolean) {
    val scope = rememberCoroutineScope()
    var refresh by remember { mutableStateOf(0) }
    Column(Modifier.fillMaxSize().statusBarsPadding()) {
        PageHeader(if (streaming) "Santé de la lecture" else "Accès à l'app", nav)
        if (streaming) {
            val state by load(refresh) { SonaApi.streamingStatus() }
            var result by remember { mutableStateOf<String?>(null) }
            Loaded(state) { s ->
                Column(Modifier.padding(20.dp)) {
                    Text("État : ${s.health.state}", style = Typo.headline, color = Color.White)
                    s.health.causeLabel?.let { Text(it, style = Typo.body, color = Tone.secondary) }
                    s.health.advice?.let { Text(it, style = Typo.rowSubtitle, color = Tone.secondary, modifier = Modifier.padding(top = 6.dp)) }
                    Text("${s.health.recentOk} réussites · ${s.health.recentFailures} échecs récents", style = Typo.rowSubtitle, color = Tone.tertiary, modifier = Modifier.padding(top = 6.dp))
                    Text("yt-dlp ${s.ytdlp.version ?: "?"} · cookies YouTube ${if (s.cookies.present) (if (s.cookies.loggedIn == true) "connectés" else "présents, non connectés") else "absents"}", style = Typo.rowSubtitle, color = Tone.tertiary)
                    PillButton("Lancer un autotest", { scope.launch { result = runCatching { SonaApi.streamingSelftest().message }.getOrElse { it.message }; refresh++ } }, Modifier.padding(top = 16.dp), secondary = true)
                    result?.let { Text(it, style = Typo.rowSubtitle, color = Color.White, modifier = Modifier.padding(top = 8.dp)) }
                }
            }
        } else {
            val state by load(refresh) { SonaApi.adminAccounts() }
            Loaded(state) { list ->
                LazyColumn(contentPadding = PaddingValues(bottom = 16.dp)) {
                    items(list, key = { it.id ?: it.username.hashCode() }) { a -> AccountRow(a) { action -> a.id?.let { id -> scope.launch { runCatching { SonaApi.adminDecide(id, action) }; refresh++ } } } }
                }
            }
        }
    }
}

@Composable
private fun AccountRow(a: AppAccount, act: (String) -> Unit) {
    Column(Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 8.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Artwork(a.avatarUrl, 40.dp, circle = true)
            Column(Modifier.weight(1f).padding(start = 12.dp)) {
                Text(a.name + if (a.isAdmin) "  · ADMIN" else "", style = Typo.rowTitle, color = Color.White)
                Text("${a.username} · ${a.status}", style = Typo.rowSubtitle, color = Tone.secondary)
            }
        }
        Row {
            if (a.status != "approved") TextButton({ act("approve") }) { Text("Accepter") }
            if (a.status != "rejected") TextButton({ act("reject") }) { Text(if (a.status == "approved") "Révoquer" else "Refuser", color = Tone.danger) }
            TextButton({ act(if (a.isAdmin) "demote" else "promote") }) { Text(if (a.isAdmin) "Retirer admin" else "Nommer admin") }
        }
    }
}

// MARK: - Reconnaître un titre

@Composable
fun RecognizeScreen(nav: Nav) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var phase by remember { mutableStateOf("idle") } // idle | listening | searching | done
    var message by remember { mutableStateOf<String?>(null) }
    var found by remember { mutableStateOf<fr.trysona.sona.net.RecognizeResult?>(null) }
    fun start() {
        scope.launch {
            phase = "listening"; message = null; found = null
            try {
                val wav = record(8)
                phase = "searching"
                val r = SonaApi.recognize(wav)
                found = r; phase = "done"
                if (r.found == null && r.track == null) message = "Titre non reconnu. Rapproche le téléphone de la source et réessaie."
            } catch (e: Exception) { message = e.message; phase = "idle" }
        }
    }
    val permission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { ok -> if (ok) start() else message = "Autorise le micro pour reconnaître un titre." }
    Column(Modifier.fillMaxSize().statusBarsPadding()) {
        PageHeader("Reconnaître un titre", nav)
        Column(Modifier.fillMaxSize().padding(24.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Icon(Icons.Filled.Mic, null, tint = Color.White, modifier = Modifier.padding(top = 40.dp, bottom = 16.dp))
            Text(when (phase) { "listening" -> "J'écoute…"; "searching" -> "Recherche…"; else -> "Touche pour écouter" }, style = Typo.title, color = Color.White)
            if (phase == "listening" || phase == "searching") CircularProgressIndicator(color = Color.White, modifier = Modifier.padding(24.dp))
            message?.let { Text(it, style = Typo.rowSubtitle, color = Tone.secondary, textAlign = TextAlign.Center, modifier = Modifier.padding(16.dp)) }
            found?.let { r ->
                val t = r.track
                if (t != null) { TrackRow(t, { PlayerManager.play(listOf(t), 0) }, onArtist = nav::artist, onAlbum = nav::album) }
                else r.found?.let { Text("${it.title} — ${it.artist}", style = Typo.headline, color = Color.White, modifier = Modifier.padding(16.dp)) }
            }
            if (phase == "idle" || phase == "done") PillButton("Écouter", {
                if (ContextCompat.checkSelfPermission(context, Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED) start() else permission.launch(Manifest.permission.RECORD_AUDIO)
            }, Modifier.padding(top = 24.dp))
        }
    }
}

/** Enregistre [seconds] s de son (PCM 16 bits, 16 kHz, mono) et l'emballe dans un en-tête WAV. */
@SuppressLint("MissingPermission")
private suspend fun record(seconds: Int): ByteArray = withContext(Dispatchers.IO) {
    val rate = 16000
    val min = AudioRecord.getMinBufferSize(rate, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT)
    val rec = AudioRecord(MediaRecorder.AudioSource.MIC, rate, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT, maxOf(min, 8192))
    val pcm = ByteArrayOutputStream()
    val buf = ByteArray(4096)
    rec.startRecording()
    try {
        val end = System.currentTimeMillis() + seconds * 1000L
        while (System.currentTimeMillis() < end) { val n = rec.read(buf, 0, buf.size); if (n > 0) pcm.write(buf, 0, n) }
    } finally { rec.stop(); rec.release() }
    val data = pcm.toByteArray()
    val h = ByteBuffer.allocate(44).order(ByteOrder.LITTLE_ENDIAN)
    h.put("RIFF".toByteArray()).putInt(36 + data.size).put("WAVE".toByteArray()).put("fmt ".toByteArray())
        .putInt(16).putShort(1).putShort(1).putInt(rate).putInt(rate * 2).putShort(2).putShort(16).put("data".toByteArray()).putInt(data.size)
    h.array() + data
}
