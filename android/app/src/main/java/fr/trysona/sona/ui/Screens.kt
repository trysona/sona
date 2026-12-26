package fr.trysona.sona.ui

import kotlinx.coroutines.async
import fr.trysona.sona.net.words
import androidx.compose.ui.text.style.TextOverflow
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
                // Les trois à la fois ; l'affichage attend titres et artistes, dont dépend le meilleur résultat.
                val foundArtists = async { runCatching { SonaApi.searchArtists(q) }.getOrDefault(emptyList()) }
                val foundAlbums = async { runCatching { SonaApi.searchAlbums(q) }.getOrDefault(emptyList()) }
                val res = SonaApi.search(q)
                val people = foundArtists.await()
                if (submitted != q) return@launch
                // Aucun titre ni artiste de ce nom : c'est peut-être un album, on l'attend pour ne pas changer la carte sous le doigt.
                val early = if (bestArtist(q, people, res.tracks.firstOrNull()) == null && res.tracks.firstOrNull()?.let { named(q, it.title) } != true) foundAlbums.await() else emptyList()
                if (submitted != q) return@launch
                tracks.clear(); tracks += res.tracks; queryId = res.queryId; total = res.total; artists = people; albums = early
                Ahead.announce(res.tracks.take(2))
                val records = foundAlbums.await()
                if (submitted == q) albums = records
            } catch (e: Exception) { if (submitted == q) error = e.message } finally { if (submitted == q) busy = false }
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
                val all = filter == "Tout"
                val top = remember(submitted, artists, tracks.firstOrNull()) { bestArtist(submitted, artists, tracks.firstOrNull()) }
                val disc = remember(submitted, top, albums, tracks.firstOrNull()) { if (top == null) bestAlbum(submitted, albums, tracks.firstOrNull()) else null }
                // Joue seul, puis la radio du titre prend le relais.
                fun alone(t: Track) { scope.launch { runCatching { PlayerManager.playStation(null) { played -> if (played.isEmpty()) listOf(t) else SonaApi.djRadio(t, played) } } } }
                if (!busy && error == null && tracks.isEmpty() && artists.isEmpty() && albums.isEmpty() && exclusives.isEmpty()) EmptyState("Aucun résultat", "Rien pour « $submitted ». Vérifie l'orthographe ou essaie avec moins de mots.")
                LazyColumn(contentPadding = PaddingValues(bottom = 16.dp)) {
                    if (all) {
                        // Comme Musique : le meilleur résultat en grand, les titres juste dessous, puis le reste.
                        if (top != null) item { BestResult(top.name, "Artiste", top.pictureUrl, true) { nav.artist(top.source, top.sourceId) } }
                        else if (disc != null) item { BestResult(disc.title, "Album · ${disc.artist}", disc.coverUrl, false) { nav.album(disc.source, disc.sourceId) } }
                        else tracks.firstOrNull()?.let { t -> item { BestResult(t.title, "Titre · ${t.artistLine}", t.coverUrl, false) { alone(t) } } }
                        val first = tracks.drop(if (top == null && disc == null) 1 else 0).take(5)
                        if (first.isNotEmpty()) item { SectionTitle("Titres") }
                        items(first) { t -> TrackRow(t, onClick = { alone(t) }, onArtist = nav::artist, onAlbum = nav::album) }
                        if (tracks.size > first.size + 1) item { LinkButton("Tous les titres", { filter = "Titres" }, Modifier.padding(horizontal = 8.dp)) }
                    }
                    if ((all || filter == "Titres") && exclusives.isNotEmpty()) {
                        item { SectionTitle("Exclus") }
                        itemsIndexed(if (all) exclusives.take(5) else exclusives) { i, t -> TrackRow(t, { PlayerManager.play(exclusives, i, "Exclus") }, onArtist = nav::artist) }
                    }
                    if (all) {
                        val others = artists.filter { it != top }
                        if (others.isNotEmpty()) { item { SectionTitle("Artistes") }; item { Carousel { items(others) { a -> Tile(a.name, null, a.pictureUrl, circle = true, width = 104.dp, zoomKey = "artist:${a.source}:${a.sourceId}") { nav.artist(a.source, a.sourceId) } } } } }
                        if (albums.isNotEmpty()) { item { SectionTitle("Albums") }; item { Carousel { items(albums) { al -> Tile(al.title, listOfNotNull(al.artist, al.year).joinToString(" · "), al.coverUrl, width = 150.dp, zoomKey = "album:${al.source}:${al.sourceId}") { nav.album(al.source, al.sourceId) } } } } }
                    }
                    if (filter == "Artistes") items(artists) { a -> CardRow(a.name, null, a.pictureUrl, circle = true, zoomKey = "artist:${a.source}:${a.sourceId}") { nav.artist(a.source, a.sourceId) } }
                    if (filter == "Albums") items(albums) { al -> CardRow(al.title, listOfNotNull(al.artist, al.year).joinToString(" · "), al.coverUrl, zoomKey = "album:${al.source}:${al.sourceId}") { nav.album(al.source, al.sourceId) } }
                    if (filter == "Titres") {
                        if (tracks.isNotEmpty() && exclusives.isNotEmpty()) item { SectionTitle("Titres") }
                        itemsIndexed(tracks) { i, t ->
                            TrackRow(t, onClick = { alone(t) }, onArtist = nav::artist, onAlbum = nav::album)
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

/** L'artiste en meilleur résultat seulement si la saisie est son nom, ou le début de son nom quand le premier titre est de lui (même règle que l'iPhone et le site). */
internal fun bestArtist(query: String, artists: List<Artist>, first: Track?): Artist? {
    val artist = artists.firstOrNull() ?: return null
    fun fold(text: String) = words(text).replace(" ", "")
    val name = fold(artist.name); val wanted = fold(query)
    val ofFirst = first == null || fold(first.artist.substringBefore(',')) == name
    return artist.takeIf { (name == wanted && ((it.fans ?: 0) >= 20_000 || ofFirst)) || (ofFirst && wanted.length <= name.length) }
}

/** Le titre commence par la saisie. */
private fun named(query: String, title: String): Boolean {
    val wanted = words(query).replace(" ", "")
    return wanted.length >= 4 && words(title).replace(" ", "").startsWith(wanted)
}

/** L'album cherché par son nom, quand aucun titre ne le porte aussi (« la melo est gangx »). */
internal fun bestAlbum(query: String, albums: List<Album>, first: Track?): Album? =
    albums.firstOrNull()?.takeIf { named(query, it.title) && (first == null || !named(query, first.title)) }

/** « Meilleur résultat » : une grande carte, comme dans Musique. */
@Composable
private fun BestResult(title: String, detail: String, image: String?, circle: Boolean, onClick: () -> Unit) {
    SectionTitle("Meilleur résultat")
    Row(Modifier.padding(horizontal = 20.dp).fillMaxWidth().pressable(onClick = onClick).clip(RoundedCornerShape(16.dp)).background(Tone.surface).padding(14.dp), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
        Artwork(image, 84.dp, corner = 10.dp, circle = circle)
        Column(Modifier.weight(1f)) {
            Text(title, style = Typo.title, color = Tone.primary, maxLines = 2, overflow = TextOverflow.Ellipsis)
            Text(detail, style = Typo.rowSubtitle, color = Tone.secondary, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 4.dp))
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
        PinnedRow(nav)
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
