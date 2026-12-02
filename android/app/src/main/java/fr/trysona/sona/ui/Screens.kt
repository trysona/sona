package fr.trysona.sona.ui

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
import fr.trysona.sona.net.LibraryItem
import fr.trysona.sona.net.SearchResponse
import fr.trysona.sona.net.SonaApi
import fr.trysona.sona.net.Track
import fr.trysona.sona.player.PlayerManager
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** Actions de navigation fournies par la coquille (une pile par onglet). */
class Nav(
    val album: (source: String, id: String) -> Unit,
    val playlist: (source: String, id: String) -> Unit,
    val artist: (source: String, id: String) -> Unit,
    val userPlaylist: (Int) -> Unit,
    val friend: (Int) -> Unit,
    val settings: () -> Unit,
    val party: () -> Unit,
    val open: (String) -> Unit,
    val back: () -> Unit,
) {
    fun artist(t: Track) { t.artistSourceId?.let { artist(t.artistRouteSource, it) } }
    fun album(t: Track) { t.albumSourceId?.let { album(t.source, it) } }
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
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val radios by load(Unit) { SonaApi.radioGroups() }

    fun run(text: String) {
        val q = text.trim(); if (q.isEmpty()) return
        submitted = q; suggestions = emptyList(); busy = true; error = null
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
                val res = SonaApi.search(q)
                tracks.clear(); tracks += res.tracks; queryId = res.queryId; total = res.total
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
        Row(verticalAlignment = Alignment.CenterVertically) { Box(Modifier.weight(1f)) { ScreenTitle("Rechercher") }; IconButton({ nav.open("recognize") }) { Icon(androidx.compose.material.icons.Icons.Filled.Mic, "Reconnaître un titre", tint = Color.White) } }
        OutlinedTextField(
            query, { query = it; if (it.isBlank()) submitted = "" }, Modifier.fillMaxWidth().padding(horizontal = 16.dp), singleLine = true,
            placeholder = { Text("Titres, artistes, albums, liens", color = Tone.tertiary) },
            leadingIcon = { Icon(Icons.Filled.Search, null, tint = Tone.tertiary) },
            trailingIcon = { if (query.isNotEmpty()) IconButton({ query = ""; submitted = "" }) { Icon(Icons.Filled.Close, "Effacer", tint = Tone.tertiary) } },
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search), keyboardActions = KeyboardActions(onSearch = { run(query) }),
            shape = RoundedCornerShape(14.dp),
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
                LazyColumn(contentPadding = PaddingValues(bottom = 16.dp)) {
                    groups.forEach { g ->
                        item { SectionTitle(g.title) }
                        item {
                            LazyRow(contentPadding = PaddingValues(horizontal = 20.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                                items(g.radios) { r ->
                                    Tile(r.title, null, r.pictureUrl, width = 120.dp) {
                                        scope.launch { runCatching { PlayerManager.playStation(r.title) { SonaApi.radioTracks(r.id) } } }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            else -> Column(Modifier.fillMaxSize()) {
                Row(Modifier.padding(horizontal = 16.dp, vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    listOf("Tout", "Titres", "Artistes", "Albums").forEach { f ->
                        FilterChip(filter == f, { filter = f }, { Text(f) }, colors = FilterChipDefaults.filterChipColors(
                            selectedContainerColor = Color.White, selectedLabelColor = Color.Black, containerColor = Tone.surface, labelColor = Color.White))
                    }
                }
                error?.let { Text(it, color = Tone.danger, modifier = Modifier.padding(16.dp)) }
                if (busy && tracks.isEmpty()) Loaded(Load.Loading) {}
                LazyColumn(contentPadding = PaddingValues(bottom = 16.dp)) {
                    if (filter == "Tout" || filter == "Artistes") {
                        if (artists.isNotEmpty()) item { SectionTitle("Artistes") }
                        items(if (filter == "Tout") artists.take(3) else artists) { a -> CardRow(a.name, null, a.pictureUrl, circle = true) { nav.artist(a.source, a.sourceId) } }
                    }
                    if (filter == "Tout" || filter == "Albums") {
                        if (albums.isNotEmpty()) item { SectionTitle("Albums") }
                        items(if (filter == "Tout") albums.take(4) else albums) { al -> CardRow(al.title, listOfNotNull(al.artist, al.year).joinToString(" · "), al.coverUrl) { nav.album(al.source, al.sourceId) } }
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
        ScreenTitle("Bibliothèque")
        Row(Modifier.padding(horizontal = 16.dp, vertical = 4.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            kinds.forEach { (k, label) ->
                FilterChip(kind == k, { kind = k }, { Text(label) }, colors = FilterChipDefaults.filterChipColors(
                    selectedContainerColor = Color.White, selectedLabelColor = Color.Black, containerColor = Tone.surface, labelColor = Color.White))
            }
        }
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
                        fun remove() { scope.launch { runCatching { SonaApi.removeFromLibrary(it.kind, it.source, it.sourceId) }; refresh++ } }
                        when (it.kind) {
                            "track" -> it.track?.let { t -> TrackRow(t, { playFromList(t, tracks, "Ta bibliothèque") }, onArtist = nav::artist, onAlbum = nav::album, onRemove = ::remove) }
                            "artist" -> CardRow(it.title, null, it.coverUrl, circle = true) { nav.artist(it.source, it.sourceId) }
                            "playlist" -> Box(Modifier.combinedClickable(onClick = { nav.playlist(it.source, it.sourceId) }, onLongClick = ::remove)) { CardRow(it.title, it.subtitle, it.coverUrl) { nav.playlist(it.source, it.sourceId) } }
                            else -> Box(Modifier.combinedClickable(onClick = { nav.album(it.source, it.sourceId) }, onLongClick = ::remove)) { CardRow(it.title, it.subtitle, it.coverUrl) { nav.album(it.source, it.sourceId) } }
                        }
                    }
                }
            }
        }
    }
}

// MARK: - Fiches

@Composable
fun AlbumScreen(source: String, id: String, isPlaylist: Boolean, nav: Nav) {
    val state by load(Triple(source, id, isPlaylist)) { if (isPlaylist) SonaApi.playlist(source, id) else SonaApi.album(source, id) }
    val scope = rememberCoroutineScope()
    val kind = if (isPlaylist) "playlist" else "album"
    var liked by remember { mutableStateOf(false) }
    Loaded(state) { album ->
        val base = rememberCoverColor(album.coverUrl)
        LazyColumn(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(base, Color.Black), endY = 1400f)).statusBarsPadding(), contentPadding = PaddingValues(bottom = 24.dp)) {
            item {
                Column(Modifier.fillMaxWidth().padding(20.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                    Row(Modifier.fillMaxWidth()) { IconButton(nav.back) { Icon(Icons.Filled.Close, "Retour", tint = Color.White) } }
                    Artwork(album.coverUrl, 240.dp, corner = 12.dp)
                    Text(album.title, style = Typo.title, color = Color.White, modifier = Modifier.padding(top = 16.dp))
                    Text(
                        listOfNotNull(album.artist.takeIf { it.isNotBlank() }, album.year).joinToString(" · "), style = Typo.body, color = Tone.secondary,
                        modifier = Modifier.clickable(enabled = album.artistSourceId != null) { nav.artist(album.source, album.artistSourceId!!) },
                    )
                    Row(Modifier.padding(top = 16.dp), horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
                        PillButton("Lecture", { PlayerManager.play(album.tracks, 0, album.title) }, Modifier.weight(1f), icon = Icons.Filled.PlayArrow)
                        PillButton("Aléatoire", { PlayerManager.playShuffled(album.tracks, album.title) }, Modifier.weight(1f), icon = Icons.Filled.Shuffle, secondary = true)
                        val ctx = androidx.compose.ui.platform.LocalContext.current
                        TextButton({ fr.trysona.sona.player.DownloadManager.enqueue(album.tracks) }) { Text("⇩", color = Color.White) }
                        TextButton({ createAndShare(scope, ctx, if (isPlaylist) "playlist" else "album", source, id) }) { Text("⤴", color = Color.White) }
                        IconButton({
                            liked = !liked
                            scope.launch { runCatching { if (liked) SonaApi.addToLibrary(kind, source, id) else SonaApi.removeFromLibrary(kind, source, id) } }
                        }) { Icon(if (liked) Icons.Filled.Favorite else Icons.Filled.FavoriteBorder, "Bibliothèque", tint = Color.White) }
                    }
                }
            }
            itemsIndexed(album.tracks) { i, t ->
                TrackRow(t, { PlayerManager.play(album.tracks, i, album.title) }, number = i + 1, showCover = isPlaylist, onArtist = nav::artist, onAlbum = nav::album)
            }
        }
    }
}

@Composable
fun ArtistScreen(source: String, id: String, nav: Nav) {
    val artist by load(source to id) { SonaApi.artist(source, id) }
    val top by load(source to id) { runCatching { SonaApi.artistTopTracks(source, id) }.getOrDefault(emptyList()) }
    val albums by load(source to id) { runCatching { SonaApi.artistAlbums(source, id) }.getOrNull() }
    val related by load(source to id) { runCatching { SonaApi.relatedArtists(source, id) }.getOrDefault(emptyList()) }
    val scope = rememberCoroutineScope()
    var following by remember { mutableStateOf(false) }
    Loaded(artist) { a ->
        LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 24.dp)) {
            item {
                Box(Modifier.fillMaxWidth().height(320.dp)) {
                    Artwork(a.pictureUrl, 320.dp, Modifier.fillMaxWidth(), corner = 0.dp)
                    Box(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(Color.Transparent, Color.Black), startY = 300f)))
                    IconButton(nav.back, Modifier.statusBarsPadding()) { Icon(Icons.Filled.Close, "Retour", tint = Color.White) }
                    Text(a.name, style = Typo.hero, color = Color.White, modifier = Modifier.align(Alignment.BottomStart).padding(20.dp))
                }
                Row(Modifier.padding(horizontal = 20.dp, vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    PillButton("Radio", { scope.launch { runCatching { PlayerManager.playStation("Radio · ${a.name}") { SonaApi.artistRadio(source, id) } } } }, Modifier.weight(1f), icon = Icons.Filled.PlayArrow)
                    PillButton(if (following) "Suivi" else "Suivre", {
                        following = !following
                        scope.launch { runCatching { if (following) SonaApi.addToLibrary("artist", source, id) else SonaApi.removeFromLibrary("artist", source, id) } }
                    }, Modifier.weight(1f), secondary = true)
                }
            }
            (top as? Load.Done)?.value?.takeIf { it.isNotEmpty() }?.let { tracks ->
                item { SectionTitle("Populaires") }
                itemsIndexed(tracks.take(5)) { i, t -> TrackRow(t, { PlayerManager.play(tracks, i, a.name) }, number = i + 1, onAlbum = nav::album) }
            }
            (albums as? Load.Done)?.value?.let { al ->
                fun row(title: String, list: List<Album>) {
                    if (list.isEmpty()) return
                    item { SectionTitle(title) }
                    item { LazyRow(contentPadding = PaddingValues(horizontal = 20.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        items(list) { x -> Tile(x.title, x.year, x.coverUrl) { nav.album(x.source, x.sourceId) } }
                    } }
                }
                row("Albums", al.albums); row("Singles et EP", al.singles)
            }
            (related as? Load.Done)?.value?.takeIf { it.isNotEmpty() }?.let { list ->
                item { SectionTitle("Artistes similaires") }
                item { LazyRow(contentPadding = PaddingValues(horizontal = 20.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    items(list) { x -> Tile(x.name, null, x.pictureUrl, circle = true, width = 110.dp) { nav.artist(x.source, x.sourceId) } }
                } }
            }
        }
    }
}
