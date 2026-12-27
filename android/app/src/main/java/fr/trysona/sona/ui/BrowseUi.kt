package fr.trysona.sona.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.PlaylistAdd
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Shuffle
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import fr.trysona.sona.net.RecentPlay
import fr.trysona.sona.net.SonaApi
import fr.trysona.sona.net.Track
import fr.trysona.sona.net.createPlaylist
import fr.trysona.sona.net.mixes
import fr.trysona.sona.net.recentPlays
import fr.trysona.sona.net.smartPlaylist
import fr.trysona.sona.player.DownloadManager
import fr.trysona.sona.player.HomeStore
import fr.trysona.sona.player.PlayerManager
import kotlinx.coroutines.launch
import java.time.Instant
import java.time.LocalDate
import java.time.OffsetDateTime
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale

/** « Lecture » et « Aléatoire », en tête d'une liste. */
@Composable
fun PlayButtons(tracks: List<Track>, name: String, modifier: Modifier = Modifier) {
    Row(modifier.padding(horizontal = 20.dp, vertical = 14.dp), Arrangement.spacedBy(12.dp)) {
        PillButton("Lecture", { PlayerManager.play(tracks, 0, name) }, Modifier.weight(1f), icon = Icons.Filled.PlayArrow, enabled = tracks.isNotEmpty())
        PillButton("Aléatoire", { PlayerManager.playShuffled(tracks, name) }, Modifier.weight(1f), icon = Icons.Filled.Shuffle, secondary = true, enabled = tracks.isNotEmpty())
    }
}

/** Une playlist sur mesure : son dégradé plein cadre qui ondule, son nom en grand, puis ses titres. */
@Composable
fun MixScreen(id: String, nav: Nav) {
    val home by HomeStore.state.collectAsStateCompat()
    var missing by remember { mutableStateOf(false) }
    val mix = home.mixes.firstOrNull { it.id == id }
    LaunchedEffect(id) {
        if (mix == null) runCatching { SonaApi.mixes() }.getOrNull()?.let { l -> HomeStore.keep { it.copy(mixes = l) }; missing = l.none { it.id == id } } ?: run { missing = true }
    }
    if (mix == null) { if (missing) EmptyState("Cette playlist a changé", "Reviens à l'accueil : les nouvelles y sont.") else Skeleton(Modifier.padding(top = 80.dp)); return }
    val scope = rememberCoroutineScope()
    val list = rememberLazyListState()
    AnnounceTop(mix.tracks)
    val tint = lerp(hex(mix.hexes[7]), Color.Black, 0.45f)
    Box(Modifier.fillMaxSize().background(Brush.verticalGradient(0f to tint, 0.7f to Color.Black))) {
        LazyColumn(Modifier.fillMaxSize(), list, PaddingValues(bottom = 28.dp)) {
            item {
                Poster(list, Modifier.aspectRatio(1f / 1.22f), 0.6f, { LivingMesh(mix.hexes, Modifier.fillMaxSize()) }) {
                    Column(Modifier.align(Alignment.BottomCenter).fillMaxWidth().padding(horizontal = 24.dp, vertical = 8.dp).reveal(0), horizontalAlignment = Alignment.CenterHorizontally) {
                        FitText(mix.title, 54f, FontWeight.ExtraBold, tracking = -1.8f, align = TextAlign.Center, maxLines = 2, min = 0.5f)
                        Text("Sona", Modifier.padding(top = 6.dp), style = Typo.headline, color = Color.White.copy(alpha = 0.85f))
                        if (mix.subtitle.isNotBlank()) Text(mix.subtitle, Modifier.padding(top = 4.dp), style = Typo.rowSubtitle, color = Color.White.copy(alpha = 0.7f), textAlign = TextAlign.Center, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    }
                }
            }
            item { PlayButtons(mix.tracks, mix.title, Modifier.reveal(1)) }
            itemsIndexed(mix.tracks) { i, t -> TrackRow(t, { PlayerManager.play(mix.tracks, i, mix.title) }, onArtist = nav::artist, onAlbum = nav::album) }
        }
        TopBar(mix.title, list, 320.dp, nav.back) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                CircleButton(Icons.AutoMirrored.Rounded.PlaylistAdd, "Enregistrer comme playlist", {
                    val name = "${mix.title} — ${LocalDate.now().format(DateTimeFormatter.ofPattern("d MMMM", Locale.FRANCE))}"
                    scope.launch { runCatching { SonaApi.createPlaylist(name, mix.tracks) }.onSuccess { PlayerManager.say("Playlist « $name » créée") }.onFailure { PlayerManager.say(it.message ?: "Impossible pour le moment.") } }
                })
                CircleButton(Icons.Rounded.Download, "Télécharger", { DownloadManager.enqueue(mix.tracks); PlayerManager.say("Téléchargement lancé") })
            }
        }
    }
}

/** Les écoutes récentes, jour par jour. */
@Composable
fun RecentsScreen(nav: Nav) {
    val state by load(Unit) { SonaApi.recentPlays(200) }
    Column(Modifier.fillMaxSize()) {
        PageTitleBar("Écoutes récentes", nav)
        Loaded(state) { plays ->
            val days = remember(plays) { plays.filter { it.track != null }.groupBy { day(it) } }
            if (days.isEmpty()) EmptyState("Rien pour l'instant", "Ce que tu écoutes apparaîtra ici.")
            else LazyColumn(contentPadding = PaddingValues(bottom = 24.dp)) {
                days.forEach { (day, list) ->
                    val tracks = list.mapNotNull { it.track }
                    item(key = "jour-$day") { SectionTitle(day) }
                    itemsIndexed(tracks) { _, t -> TrackRow(t, { PlayerManager.play(t, tracks, "Écoutes récentes") }, onArtist = nav::artist, onAlbum = nav::album) }
                }
            }
        }
    }
}

private fun day(p: RecentPlay): String {
    val date = (runCatching { OffsetDateTime.parse(p.playedAt).toInstant() }.getOrNull() ?: runCatching { Instant.parse(p.playedAt + "Z") }.getOrNull())?.atZone(ZoneId.systemDefault())?.toLocalDate() ?: return "Avant"
    return when (date) {
        LocalDate.now() -> "Aujourd'hui"
        LocalDate.now().minusDays(1) -> "Hier"
        else -> date.format(DateTimeFormatter.ofPattern("EEEE d MMMM", Locale.FRANCE)).replaceFirstChar { it.uppercase() }
    }
}

/** Une playlist intelligente (titres oubliés, les plus écoutés…). */
@Composable
fun SmartScreen(id: String, title: String, nav: Nav) {
    val state by load(id) { SonaApi.smartPlaylist(id) }
    Column(Modifier.fillMaxSize()) {
        PageTitleBar(title, nav)
        Loaded(state) { tracks ->
            if (tracks.isEmpty()) EmptyState("Rien ici pour l'instant", "Écoute encore un peu : elle se remplit toute seule.")
            else LazyColumn(contentPadding = PaddingValues(bottom = 24.dp)) {
                item { AnnounceTop(tracks); PlayButtons(tracks, title) }
                itemsIndexed(tracks) { i, t -> TrackRow(t, { PlayerManager.play(tracks, i, title) }, onArtist = nav::artist, onAlbum = nav::album) }
            }
        }
    }
}
