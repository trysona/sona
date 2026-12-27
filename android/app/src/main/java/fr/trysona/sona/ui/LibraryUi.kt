package fr.trysona.sona.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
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
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.Album
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.Bookmarks
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.MicExternalOn
import androidx.compose.material.icons.rounded.MusicNote
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.Alignment
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import fr.trysona.sona.net.LibraryItem
import fr.trysona.sona.net.SonaApi
import fr.trysona.sona.net.UserPlaylist
import fr.trysona.sona.net.playlists
import fr.trysona.sona.player.HomeStore
import fr.trysona.sona.player.Likes
import fr.trysona.sona.player.Pin
import fr.trysona.sona.player.Pins
import kotlinx.coroutines.launch

private class Rubric(val title: String, val icon: ImageVector, val page: String)

private val rubrics = listOf(
    Rubric("Playlists", Icons.AutoMirrored.Rounded.QueueMusic, "list|mine"),
    Rubric("Playlists enregistrées", Icons.Rounded.Bookmarks, "list|playlist"),
    Rubric("Playlists intelligentes", Icons.Rounded.AutoAwesome, "list|smart"),
    Rubric("Artistes", Icons.Rounded.MicExternalOn, "list|artist"),
    Rubric("Albums", Icons.Rounded.Album, "list|album"),
    Rubric("Morceaux", Icons.Rounded.MusicNote, "list|track"),
    Rubric("Téléchargements", Icons.Rounded.Download, "downloads"),
)

private class Added(val pin: Pin, val subtitle: String?, val playlist: UserPlaylist?, val date: String)

private var lastAlbums: List<LibraryItem> = emptyList()
internal fun forgetLibrary() { lastAlbums = emptyList() }

/** Bibliothèque : épinglés, rubriques, ajouts récents (`LibraryView.swift`). */
@Composable
fun LibraryScreen(nav: Nav) {
    val home by HomeStore.state.collectAsStateCompat()
    var albums by remember { mutableStateOf(lastAlbums) }
    suspend fun reload() {
        runCatching { SonaApi.library("album", 0, 30).items }.getOrNull()?.let { albums = it; lastAlbums = it }
        runCatching { SonaApi.playlists() }.getOrNull()?.let { l -> HomeStore.keep { it.copy(playlists = l.filter { p -> !p.importing }) } }
        Pins.sync()
    }
    LaunchedEffect(Unit) { reload() }
    // Dates ISO du serveur : l'ordre alphabétique est l'ordre chronologique.
    val recent = remember(albums, home.playlists) {
        (home.playlists.map { Added(Pin.mine(it.id, it.name, it.coverUrl ?: it.covers.firstOrNull()), nb(it.trackCount, "titre"), it, it.updatedAt.orEmpty()) } +
            albums.map { Added(Pin.album(it.source, it.sourceId, it.title, it.subtitle.orEmpty(), it.coverUrl), it.subtitle, null, it.addedAt) }).sortedByDescending { it.date }.take(12)
    }
    RootPage("Bibliothèque", refresh = ::reload) {
        item("epingles") { PinnedGrid(nav) }
        item("rubriques") {
            Column(Modifier.padding(start = 20.dp, end = 20.dp, bottom = Shelf.spacing)) {
                rubrics.forEachIndexed { i, r ->
                    Row(Modifier.fillMaxWidth().pressable(scale = 0.98f) { nav.open(r.page) }.padding(vertical = 14.dp), Arrangement.spacedBy(16.dp), Alignment.CenterVertically) {
                        Icon(r.icon, null, Modifier.size(28.dp), tint = Tone.accent)
                        Text(r.title, Modifier.weight(1f), fontSize = 20.sp, color = Color.White, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Icon(Icons.Rounded.ChevronRight, null, tint = Tone.tertiary)
                    }
                    if (i < rubrics.lastIndex) Box(Modifier.padding(start = 44.dp).fillMaxWidth().height(0.5.dp).background(Color.White.copy(alpha = 0.14f)))
                }
            }
        }
        if (recent.isNotEmpty()) {
            item("ajouts") { ShelfHeader("Ajouts récents") }
            items(recent.chunked(2), key = { "ajout-${it[0].pin.key}" }) { pair ->
                Row(Modifier.padding(horizontal = 20.dp).padding(bottom = 22.dp), Arrangement.spacedBy(16.dp)) {
                    pair.forEach { AddedTile(it, nav, Modifier.weight(1f)) }
                    if (pair.size == 1) Spacer(Modifier.weight(1f))
                }
            }
        }
    }
}

@Composable
private fun AddedTile(added: Added, nav: Nav, modifier: Modifier) {
    var menu by remember { mutableStateOf(false) }
    Column(modifier.pressable(onLongClick = { menu = true }) { nav.open(added.pin) }) {
        val key = added.pin.place.let { p -> if (p.firstOrNull() == "playlist") "mine:${p[1]}" else "album:${p.getOrNull(1)}:${p.getOrNull(2)}" }
        Box(Modifier.fillMaxWidth().aspectRatio(1f).zoom(key, 10.dp).clip(RoundedCornerShape(10.dp)).background(Tone.surfaceStrong)) { if (added.playlist != null) PlaylistArt(added.playlist) else FillArt(added.pin.cover) }
        Text(added.pin.title, Modifier.padding(top = 8.dp), style = Typo.rowTitle, color = Color.White, maxLines = 1, overflow = TextOverflow.Ellipsis)
        if (!added.subtitle.isNullOrBlank()) Text(added.subtitle, style = Typo.rowSubtitle, color = Tone.secondary, maxLines = 1, overflow = TextOverflow.Ellipsis)
        PinMenu(added.pin, menu) { menu = false }
    }
}

@Composable
private fun PinMenu(pin: Pin, open: Boolean, close: () -> Unit) {
    val on = rememberPinned(pin)
    DropdownMenu(open, close) { DropdownMenuItem({ Text(if (on) "Désépingler" else "Épingler") }, { close(); Pins.toggle(pin) }) }
}

/** La pochette d'une playlist : la sienne, sinon une mosaïque de ses titres. */
@Composable
fun PlaylistArt(p: UserPlaylist, modifier: Modifier = Modifier) {
    Box(modifier.fillMaxSize(), Alignment.Center) {
        when {
            p.coverUrl != null || p.covers.size in 1..3 -> FillArt(p.coverUrl ?: p.covers[0])
            p.covers.size >= 4 -> Column { p.covers.take(4).chunked(2).forEach { two -> Row(Modifier.weight(1f)) { two.forEach { Box(Modifier.weight(1f)) { FillArt(it) } } } } }
            else -> Icon(Icons.Rounded.MusicNote, null, Modifier.size(40.dp), tint = Tone.tertiary)
        }
    }
}

/** Les épinglés, trois par ligne, en haut de la bibliothèque ; appui long pour en retirer un. */
@Composable
private fun PinnedGrid(nav: Nav) {
    val all by Pins.all.collectAsStateCompat()
    val pins = remember(all) { Pins.shown(all) }
    if (pins.isEmpty()) return
    Column(Modifier.padding(start = 20.dp, end = 20.dp, bottom = 22.dp), Arrangement.spacedBy(18.dp)) {
        pins.chunked(3).forEach { line ->
            Row(horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                line.forEach { pin ->
                    var menu by remember(pin.key) { mutableStateOf(false) }
                    Column(Modifier.weight(1f).pressable(onLongClick = { menu = true }) { nav.open(pin) }, horizontalAlignment = Alignment.CenterHorizontally) {
                        Box(Modifier.fillMaxWidth().aspectRatio(1f).clip(if (pin.isArtist) CircleShape else RoundedCornerShape(10.dp)).background(Tone.surfaceStrong), Alignment.Center) {
                            if (pin.cover.isNullOrBlank()) Icon(Icons.Rounded.MusicNote, null, Modifier.size(32.dp), tint = Tone.tertiary) else FillArt(pin.cover)
                        }
                        Text(pin.title, Modifier.padding(top = 8.dp), style = Typo.tileTitle, color = Color.White, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        PinMenu(pin, menu) { menu = false }
                    }
                }
                repeat(3 - line.size) { Spacer(Modifier.weight(1f)) }
            }
        }
    }
}

private val names = mapOf("track" to "Morceaux", "album" to "Albums", "artist" to "Artistes", "playlist" to "Playlists enregistrées", "mine" to "Playlists", "smart" to "Playlists intelligentes")

/** Une rubrique de la bibliothèque, en liste. */
@Composable
fun LibraryListScreen(kind: String, nav: Nav) = Column(Modifier.fillMaxSize()) {
    PageTitleBar(names[kind] ?: "Bibliothèque", nav)
    when (kind) { "mine" -> MyPlaylistsList(nav); "smart" -> SmartList(nav); else -> LibraryItems(kind, nav) }
}

@Composable
private fun LibraryItems(kind: String, nav: Nav) {
    var refresh by remember { mutableStateOf(0) }
    val scope = rememberCoroutineScope()
    val page by loadKeeping(kind, refresh) { SonaApi.library(kind, 0, 200) }
    Loaded(page) { p ->
        if (p.items.isEmpty()) { EmptyState("Rien ici pour l'instant", "Ajoute des titres, albums et artistes depuis leur menu."); return@Loaded }
        val tracks = p.items.mapNotNull { it.track }
        LazyColumn(contentPadding = PaddingValues(bottom = 16.dp)) {
            if (kind == "track" && tracks.isNotEmpty()) item { PlayButtons(tracks, "Ta bibliothèque") }
            items(p.items, key = { it.id }) { it ->
                Box(Modifier.animateItem()) {
                    fun remove() { scope.launch { runCatching { SonaApi.removeFromLibrary(it.kind, it.source, it.sourceId) }.onSuccess { _ -> if (it.kind == "track") Likes.removed("${it.source}:${it.sourceId}") }; refresh++ } }
                    when (it.kind) {
                        "track" -> it.track?.let { t -> TrackRow(t, { playFromList(t, tracks, "Ta bibliothèque") }, onArtist = nav::artist, onAlbum = nav::album, onRemove = ::remove) }
                        "artist" -> CardRow(it.title, null, it.coverUrl, circle = true, zoomKey = "artist:${it.source}:${it.sourceId}") { nav.artist(it.source, it.sourceId) }
                        else -> {
                            var menu by remember { mutableStateOf(false) }
                            val open = { if (it.kind == "playlist") nav.playlist(it.source, it.sourceId) else nav.album(it.source, it.sourceId) }
                            CardRow(it.title, it.subtitle, it.coverUrl, zoomKey = "${it.kind}:${it.source}:${it.sourceId}", onLongClick = { menu = true }, onClick = open)
                            DropdownMenu(menu, { menu = false }) { DropdownMenuItem({ Text("Retirer de ma bibliothèque", color = Tone.danger) }, { menu = false; remove() }) }
                        }
                    }
                }
            }
        }
    }
}
