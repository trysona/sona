package fr.trysona.sona.ui

import androidx.compose.ui.graphics.lerp
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Check
import androidx.compose.foundation.layout.size
import androidx.compose.ui.draw.shadow
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.Share
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Mic
import androidx.compose.material.icons.filled.Favorite
import androidx.compose.material.icons.filled.FavoriteBorder
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Shuffle
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.TextButton
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import fr.trysona.sona.net.Album
import fr.trysona.sona.net.Artist
import fr.trysona.sona.net.ExclusiveGroups
import fr.trysona.sona.net.ExclusiveRelease
import fr.trysona.sona.net.ExclusiveStore
import fr.trysona.sona.net.LibraryItem
import fr.trysona.sona.net.SearchResponse
import fr.trysona.sona.net.SonaApi
import fr.trysona.sona.net.Track
import fr.trysona.sona.player.Ahead
import fr.trysona.sona.player.Likes
import fr.trysona.sona.player.PlayerManager
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** Actions de navigation fournies par la coquille (une pile par onglet). */
class Nav(
    val album: (source: String, id: String) -> Unit,
    val playlist: (source: String, id: String) -> Unit,
    val artist: (source: String, id: String) -> Unit,
    val exclusive: (key: String) -> Unit,
    val release: (ExclusiveRelease) -> Unit,
    val userPlaylist: (Int) -> Unit,
    val friend: (Int) -> Unit,
    val settings: () -> Unit,
    val party: () -> Unit,
    val open: (String) -> Unit,
    val back: () -> Unit,
) {
    fun artist(t: Track) { t.artistSourceId?.let { artist(t.artistRouteSource, it) } }
    fun album(t: Track) { t.albumSourceId?.takeIf { t.source != "exclusive" }?.let { album(t.source, it) } }
}

/** Un titre lancé depuis une liste joue seul, puis la radio du titre prend le relais (la « file perso » d'iOS). */
fun playFromList(track: Track, list: List<Track>, name: String? = null) = PlayerManager.play(track, list, name)

// MARK: - Rechercher

@Composable
fun SearchScreen(nav: Nav) {
    val scope = rememberCoroutineScope()
    var query by rememberSaveable { mutableStateOf("") }
    var submitted by rememberSaveable { mutableStateOf("") }
    var filter by rememberSaveable { mutableStateOf("Tout") }
    var suggestions by remember { mutableStateOf(emptyList<fr.trysona.sona.net.SearchSuggestion>()) }
    val tracks = remember { mutableStateListOf<Track>() }
    var queryId by remember { mutableStateOf<String?>(null) }
    var total by remember { mutableStateOf(0) }
    var artists by remember { mutableStateOf(emptyList<Artist>()) }
    var albums by remember { mutableStateOf(emptyList<Album>()) }
    var exclusives by remember { mutableStateOf(emptyList<Track>()) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val radios by load(Unit) { SonaApi.radioGroups() }

    fun run(text: String) {
        val q = text.trim(); if (q.isEmpty()) return
        submitted = q; suggestions = emptyList(); busy = true; error = null; exclusives = emptyList()
        scope.launch {
            try {
                // Lien Deezer / Spotify / Apple Music / YouTube collé : on l'ouvre directement.
                if (q.startsWith("http")) {
                    val r = SonaApi.resolve(q)
                    when (r.kind) {
                        "track" -> r.track?.let { playFromList(it, listOf(it)) }
                        "album" -> r.album?.let { nav.album(it.source, it.sourceId) }
                        "playlist" -> r.album?.let { nav.playlist(it.source, it.sourceId) }
                        "artist" -> r.artist?.let { nav.artist(it.source, it.sourceId) }
                    }
                    busy = false; return@launch
                }
                // Les exclus ne sont sur aucune plateforme : on les cherche à part, sans faire attendre le reste.
                scope.launch { runCatching { ExclusiveGroups.search(ExclusiveStore.all(), q) }.getOrNull()?.let { if (submitted == q) exclusives = it } }
                val res = SonaApi.search(q)
                tracks.clear(); tracks += res.tracks; queryId = res.queryId; total = res.total
                Ahead.announce(res.tracks.take(2))
                artists = runCatching { SonaApi.searchArtists(q) }.getOrDefault(emptyList())
                albums = runCatching { SonaApi.searchAlbums(q) }.getOrDefault(emptyList())
            } catch (e: Exception) { error = e.message } finally { busy = false }
        }
    }
    LaunchedEffect(query) {
        if (query.isBlank()) { suggestions = emptyList(); return@LaunchedEffect }
        delay(250)
        suggestions = runCatching { SonaApi.suggest(query.trim()) }.getOrDefault(emptyList())
    }

    Column(Modifier.fillMaxSize().statusBarsPadding()) {
        ScreenHeader("Rechercher") { CircleButton(Icons.Filled.Mic, "Reconnaître un titre", { nav.open("recognize") }) }
        OutlinedTextField(
            query, { query = it; if (it.isBlank()) submitted = "" }, Modifier.fillMaxWidth().padding(horizontal = 20.dp), singleLine = true,
            placeholder = { Text("Titres, artistes, albums, liens", color = Tone.tertiary) },
            leadingIcon = { Icon(Icons.Filled.Search, null, tint = Tone.tertiary) },
            trailingIcon = { if (query.isNotEmpty()) IconButton({ query = ""; submitted = "" }) { Icon(Icons.Filled.Close, "Effacer", tint = Tone.tertiary) } },
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search), keyboardActions = KeyboardActions(onSearch = { run(query) }),
            shape = CircleShape,
            colors = OutlinedTextFieldDefaults.colors(focusedContainerColor = Tone.surface, unfocusedContainerColor = Tone.surface,
                focusedBorderColor = Tone.surfaceStrong, unfocusedBorderColor = Color.Transparent, cursorColor = Color.White),
        )
        when {
            submitted.isEmpty() && suggestions.isNotEmpty() -> LazyColumn {
                items(suggestions) { sg ->
                    CardRow(sg.text, sg.subtitle, sg.pictureUrl, circle = sg.kind == "artist") {
                        when (sg.kind) {
                            "artist" -> nav.artist(sg.source, sg.sourceId)
                            "album" -> nav.album(sg.source, sg.sourceId)
                            else -> { query = sg.text; run(sg.text) }
                        }
                    }
                }
            }
            submitted.isEmpty() -> Loaded(radios) { groups ->
                // Champ vide : radios thématiques par genre.
                LazyColumn(contentPadding = PaddingValues(bottom = 32.dp)) {
                    groups.forEach { g ->
                        item { SectionTitle(g.title) }
                        items(g.radios.chunked(2)) { pair ->
                            Row(Modifier.padding(horizontal = 20.dp, vertical = 6.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                                pair.forEach { r -> RadioCard(r, Modifier.weight(1f)) { scope.launch { runCatching { PlayerManager.playStation(r.title) { SonaApi.radioTracks(r.id) } } } } }
                                if (pair.size == 1) Spacer(Modifier.weight(1f))
                            }
                        }
                    }
                }
            }
            else -> Column(Modifier.fillMaxSize()) {
                Pills(listOf("Tout", "Titres", "Artistes", "Albums").map { it to it }, filter, Modifier.padding(top = 6.dp)) { filter = it }
                error?.let { Text(it, color = Tone.danger, modifier = Modifier.padding(16.dp)) }
                if (busy && tracks.isEmpty()) Loaded(Load.Loading) {}
                LazyColumn(contentPadding = PaddingValues(bottom = 16.dp)) {
                    if (filter == "Tout" || filter == "Artistes") {
                        if (artists.isNotEmpty()) item { SectionTitle("Artistes") }
                        items(if (filter == "Tout") artists.take(3) else artists) { a -> CardRow(a.name, null, a.pictureUrl, circle = true, zoomKey = "artist:${a.source}:${a.sourceId}") { nav.artist(a.source, a.sourceId) } }
                    }
                    if (filter == "Tout" || filter == "Albums") {
                        if (albums.isNotEmpty()) item { SectionTitle("Albums") }
                        items(if (filter == "Tout") albums.take(4) else albums) { al -> CardRow(al.title, listOfNotNull(al.artist, al.year).joinToString(" · "), al.coverUrl, zoomKey = "album:${al.source}:${al.sourceId}") { nav.album(al.source, al.sourceId) } }
                    }
                    if ((filter == "Tout" || filter == "Titres") && exclusives.isNotEmpty()) {
                        item { SectionTitle("Exclus") }
                        itemsIndexed(if (filter == "Tout") exclusives.take(5) else exclusives) { i, t -> TrackRow(t, { PlayerManager.play(exclusives, i, "Exclus") }, onArtist = nav::artist) }
                    }
                    if (filter == "Tout" || filter == "Titres") {
                        if (tracks.isNotEmpty()) item { SectionTitle("Titres") }
                        itemsIndexed(tracks) { i, t ->
                            TrackRow(t, onClick = {
                                // Joue seul, puis la radio du titre prend le relais.
                                scope.launch { runCatching { PlayerManager.playStation(null) { played -> if (played.isEmpty()) listOf(t) else SonaApi.djRadio(t, played) } } }
                            }, onArtist = nav::artist, onAlbum = nav::album)
                            // Suite des résultats au défilement.
                            if (i == tracks.lastIndex && tracks.size < total && !busy) {
                                LaunchedEffect(tracks.size) {
                                    busy = true
                                    runCatching { SonaApi.search(null, queryId, tracks.size) }.getOrNull()?.let { tracks += it.tracks.filter { n -> tracks.none { o -> o.id == n.id } } }
                                    busy = false
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

// MARK: - Bibliothèque

@OptIn(ExperimentalFoundationApi::class)
@Composable
fun LibraryScreen(nav: Nav) {
    var kind by rememberSaveable { mutableStateOf("track") }
    val kinds = listOf("track" to "Titres", "album" to "Albums", "artist" to "Artistes", "playlist" to "Playlists", "mine" to "Mes playlists", "smart" to "Intelligentes", "dl" to "Téléchargés")
    var refresh by remember { mutableStateOf(0) }
    val scope = rememberCoroutineScope()
    val page by load(kind to refresh) { if (kind == "mine") fr.trysona.sona.net.LibraryPage() else SonaApi.library(kind, 0, 200) }
    Column(Modifier.fillMaxSize().statusBarsPadding()) {
        ScreenHeader("Bibliothèque")
        Pills(kinds, kind) { kind = it }
        if (kind == "mine") { MyPlaylistsList(nav); return@Column }
        if (kind == "dl") { DownloadsList(nav); return@Column }
        if (kind == "smart") { SmartList(nav); return@Column }
        Loaded(page) { p ->
            if (p.items.isEmpty()) EmptyState("Rien ici pour l'instant", "Ajoute des titres, albums et artistes depuis leur menu.")
            else {
                val tracks = p.items.mapNotNull { it.track }
                LazyColumn(contentPadding = PaddingValues(bottom = 16.dp)) {
                    if (kind == "track" && tracks.isNotEmpty()) item {
                        Row(Modifier.padding(horizontal = 20.dp, vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            PillButton("Lecture", { PlayerManager.play(tracks, 0, "Ta bibliothèque") }, Modifier.weight(1f), icon = Icons.Filled.PlayArrow)
                            PillButton("Aléatoire", { PlayerManager.playShuffled(tracks, "Ta bibliothèque") }, Modifier.weight(1f), icon = Icons.Filled.Shuffle, secondary = true)
                        }
                    }
                    items(p.items, key = { it.id }) { it ->
                        Box(Modifier.animateItem().reveal(p.items.indexOf(it))) {
                        fun remove() { scope.launch { runCatching { SonaApi.removeFromLibrary(it.kind, it.source, it.sourceId) }.onSuccess { _ -> if (it.kind == "track") Likes.removed("${it.source}:${it.sourceId}") }; refresh++ } }
                        when (it.kind) {
                            "track" -> it.track?.let { t -> TrackRow(t, { playFromList(t, tracks, "Ta bibliothèque") }, onArtist = nav::artist, onAlbum = nav::album, onRemove = ::remove) }
                            "artist" -> CardRow(it.title, null, it.coverUrl, circle = true, zoomKey = "artist:${it.source}:${it.sourceId}") { nav.artist(it.source, it.sourceId) }
                            "playlist" -> Box(Modifier.combinedClickable(onClick = { nav.playlist(it.source, it.sourceId) }, onLongClick = ::remove)) { CardRow(it.title, it.subtitle, it.coverUrl, zoomKey = "playlist:${it.source}:${it.sourceId}") { nav.playlist(it.source, it.sourceId) } }
                            else -> Box(Modifier.combinedClickable(onClick = { nav.album(it.source, it.sourceId) }, onLongClick = ::remove)) { CardRow(it.title, it.subtitle, it.coverUrl, zoomKey = "album:${it.source}:${it.sourceId}") { nav.album(it.source, it.sourceId) } }
                        }
                        }
                    }
                }
            }
        }
    }
}
