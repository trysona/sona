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
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material3.LinearProgressIndicator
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
import androidx.compose.ui.unit.dp
import fr.trysona.sona.net.SonaApi
import fr.trysona.sona.net.challenges
import fr.trysona.sona.net.fixImportItem
import fr.trysona.sona.net.importReport
import fr.trysona.sona.net.lovedImportStatus
import fr.trysona.sona.net.memories
import fr.trysona.sona.net.mood
import fr.trysona.sona.net.releases
import fr.trysona.sona.net.smartPlaylist
import fr.trysona.sona.net.smartPlaylists
import fr.trysona.sona.net.startLovedImport
import fr.trysona.sona.net.upcomingReleases
import fr.trysona.sona.player.PlayerManager
import kotlinx.coroutines.launch

/** Playlists intelligentes (en boucle, oubliés, découvertes…) : liste puis lecture. */
@Composable
fun SmartList(nav: Nav) {
    val state by load(Unit) { SonaApi.smartPlaylists() }
    val scope = rememberCoroutineScope()
    var open by remember { mutableStateOf<fr.trysona.sona.net.SmartPlaylist?>(null) }
    val current = open
    if (current != null) {
        val tracks by load(current.id) { SonaApi.smartPlaylist(current.id) }
        Column {
            TextButton({ open = null }) { Text("‹ Retour", color = Color.White) }
            Text(current.title, style = Typo.title, color = Color.White, modifier = Modifier.padding(horizontal = 20.dp))
            Loaded(tracks) { list ->
                LazyColumn {
                    item { PillButton("Lecture", { PlayerManager.play(list, 0, current.title) }, Modifier.padding(20.dp)) }
                    itemsIndexed(list) { i, t -> TrackRow(t, { PlayerManager.play(list, i, current.title) }, onArtist = nav::artist, onAlbum = nav::album) }
                }
            }
        }
        return
    }
    Loaded(state) { list -> LazyColumn { items(list, key = { it.id }) { p -> CardRow(p.title, "${p.subtitle} · ${p.count} titres", p.covers.firstOrNull()) { open = p } } } }
}

/** Nouveautés de tes artistes, sorties annoncées, souvenirs et humeur du moment. */
@Composable
fun DiscoverScreen(nav: Nav) {
    val releases by load(Unit) { runCatching { SonaApi.releases() }.getOrDefault(emptyList()) }
    val upcoming by load(Unit) { runCatching { SonaApi.upcomingReleases() }.getOrDefault(emptyList()) }
    val memories by load(Unit) { runCatching { SonaApi.memories() }.getOrDefault(emptyList()) }
    val mood by load(Unit) { runCatching { SonaApi.mood() }.getOrNull() }
    Column(Modifier.fillMaxSize().statusBarsPadding()) {
        PageTitleBar("Découvrir", nav)
        LazyColumn(contentPadding = PaddingValues(bottom = 24.dp)) {
            (mood as? Load.Done)?.value?.takeIf { it.tracks.isNotEmpty() }?.let { m ->
                item { CardRow("${m.emoji} ${m.title}", m.subtitle, m.tracks.firstOrNull()?.coverUrl) { PlayerManager.play(m.tracks, 0, m.title) } }
            }
            (releases as? Load.Done)?.value?.takeIf { it.isNotEmpty() }?.let { list ->
                item { SectionTitle("Nouvelles sorties") }
                item { LazyRow(contentPadding = PaddingValues(horizontal = 20.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) { items(list) { r -> Tile(r.title, "${r.artist} · ${r.ageLabel}", r.coverUrl) { nav.album(r.source, r.sourceId) } } } }
            }
            (upcoming as? Load.Done)?.value?.takeIf { it.isNotEmpty() }?.let { list ->
                item { SectionTitle("À venir") }
                items(list) { a -> CardRow(a.title, "${a.artist} · ${a.releaseDate ?: ""}", a.coverUrl) { nav.album(a.source, a.sourceId) } }
            }
            (memories as? Load.Done)?.value?.takeIf { it.isNotEmpty() }?.let { list ->
                item { SectionTitle("Souvenirs") }
                items(list, key = { it.yearsAgo }) { m -> CardRow("🕰️ ${m.label}", "${m.dateLabel} · ${m.plays} écoutes", m.tracks.firstOrNull()?.coverUrl) { PlayerManager.play(m.tracks, 0, m.label) } }
            }
        }
    }
}

/** Défis de la semaine, badges et classements entre amis. */
@Composable
fun ChallengesScreen(nav: Nav) {
    val state by load(Unit) { SonaApi.challenges() }
    Column(Modifier.fillMaxSize().statusBarsPadding()) {
        PageTitleBar("Défis", nav)
        Loaded(state) { c ->
            LazyColumn(contentPadding = PaddingValues(bottom = 24.dp)) {
                item { Text("${c.weekLabel} · encore ${c.endsInDays} j", style = Typo.rowSubtitle, color = Tone.secondary, modifier = Modifier.padding(horizontal = 20.dp)) }
                items(c.challenges, key = { it.id }) { ch ->
                    Column(Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 8.dp)) {
                        Text("${ch.icon} ${ch.title}" + if (ch.done) " ✓" else "", style = Typo.rowTitle, color = Color.White)
                        LinearProgressIndicator({ (ch.value.toFloat() / ch.goal.coerceAtLeast(1)).coerceIn(0f, 1f) }, Modifier.fillMaxWidth().padding(vertical = 4.dp), color = Color.White, trackColor = Tone.surfaceStrong)
                        Text("${ch.value}/${ch.goal} ${ch.unit}", style = Typo.caption, color = Tone.secondary)
                    }
                }
                item { SectionTitle("Badges") }
                items(c.badges, key = { it.id }) { b -> Text("${b.icon} ${b.title} — ${b.description}" + if (b.earned) "  ✓" else "", color = if (b.earned) Color.White else Tone.tertiary, style = Typo.rowSubtitle, modifier = Modifier.padding(horizontal = 20.dp, vertical = 4.dp)) }
                c.friends?.boards?.forEach { board ->
                    item { SectionTitle("${board.icon} ${board.title}") }
                    itemsIndexed(board.ranking) { i, e -> Text("${i + 1}. ${e.name} — ${e.value} ${board.unit}" + if (e.me) " (toi)" else "", color = if (e.me) Color.White else Tone.secondary, modifier = Modifier.padding(horizontal = 20.dp, vertical = 3.dp)) }
                }
            }
        }
    }
}

/** Rapport d'import d'une playlist : titres trouvés, incertains, manquants ; accepter ou retirer un titre incertain. */
@Composable
fun ImportReportScreen(playlistId: Int, nav: Nav) {
    var refresh by remember { mutableStateOf(0) }
    val state by load(playlistId to refresh) { SonaApi.importReport(playlistId) }
    val scope = rememberCoroutineScope()
    Column(Modifier.fillMaxSize().statusBarsPadding()) {
        PageTitleBar("Rapport d'import", nav)
        Loaded(state) { r ->
            LazyColumn(contentPadding = PaddingValues(bottom = 24.dp)) {
                item { Text(r.counts.entries.joinToString(" · ") { "${it.key} : ${it.value}" }, style = Typo.rowSubtitle, color = Tone.secondary, modifier = Modifier.padding(horizontal = 20.dp, vertical = 8.dp)) }
                items(r.items, key = { it.id }) { item ->
                    Column(Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 8.dp)) {
                        Text("${item.original.title} — ${item.original.artist}", style = Typo.rowTitle, color = Color.White)
                        Text(when (item.status) { "found" -> "Trouvé"; "uncertain" -> "Incertain : ${item.matched?.title ?: ""} — ${item.matched?.artist ?: ""}"; else -> "Introuvable" } + (item.reason?.let { " ($it)" } ?: ""), style = Typo.rowSubtitle, color = Tone.secondary)
                        if (item.status == "uncertain" && !item.fixed) Row {
                            TextButton({ scope.launch { runCatching { SonaApi.fixImportItem(playlistId, item.id, "accept") }; refresh++ } }) { Text("Garder") }
                            TextButton({ scope.launch { runCatching { SonaApi.fixImportItem(playlistId, item.id, "remove") }; refresh++ } }) { Text("Retirer", color = Tone.danger) }
                        }
                    }
                }
            }
        }
    }
}

/** Import des titres aimés Last.fm dans la bibliothèque, avec sa progression. */
@Composable
fun LovedImportRow() {
    val scope = rememberCoroutineScope()
    var status by remember { mutableStateOf<fr.trysona.sona.net.LovedImportStatus?>(null) }
    androidx.compose.runtime.LaunchedEffect(Unit) {
        while (true) { status = runCatching { SonaApi.lovedImportStatus() }.getOrNull(); kotlinx.coroutines.delay(if (status?.running == true) 2000 else 15000) }
    }
    Column(Modifier.padding(horizontal = 20.dp, vertical = 8.dp)) {
        TextButton({ scope.launch { status = runCatching { SonaApi.startLovedImport() }.getOrNull() } }, enabled = status?.running != true) { Text("Importer mes titres aimés Last.fm") }
        status?.let { s ->
            when {
                s.error != null -> Text(s.error, color = Tone.danger, style = Typo.rowSubtitle)
                s.running -> Text("Import en cours… ${s.done} / ${s.total}", color = Tone.secondary, style = Typo.rowSubtitle)
                s.total > 0 -> Text("${s.added} ajoutés, ${s.missing} introuvables", color = Tone.secondary, style = Typo.rowSubtitle)
            }
        }
    }
}
