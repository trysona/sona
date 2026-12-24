package fr.sona.tv

import androidx.compose.foundation.background
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.gestures.LocalBringIntoViewSpec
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
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.itemsIndexed
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Cast
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Shuffle
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.Person
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.util.Calendar

/** Lancer une lecture ouvre le lecteur : on voit tout de suite ce qui joue (« Retour » revient où on était). */
fun play(tracks: List<Track>, index: Int = 0, name: String = "") {
    if (tracks.isEmpty()) return
    Hub.playQueue(tracks, index, name)
    Nav.openPlayer()
}

fun isCurrent(t: Track): Boolean {
    val c = Hub.current ?: return false
    return c.source == t.source && c.sourceId == t.sourceId
}

fun LibraryItem.asTrack() = track ?: Track(
    source = source, sourceId = sourceId, title = title, artist = subtitle.orEmpty(), coverUrl = coverUrl,
)

private val PagePadding = PaddingValues(start = 20.dp, end = 28.dp, top = 22.dp, bottom = 80.dp)

/** Une rangée titrée de cartes ; la rangée garde l'élément choisi près de son bord gauche. */
fun <T> LazyListScope.shelf(
    name: String,
    title: String,
    items: List<T>,
    id: (T) -> String,
    card: @Composable (T, Modifier) -> Unit,
) {
    if (items.isEmpty()) return
    val list = items.distinctBy(id)
    item(key = "h:$name") { SectionHeader(title) }
    item(key = "s:$name") {
        HorizontalShelf(list, key = id) { i, item -> card(item, Modifier.focusKey("$name:${id(item)}", default = i == 0)) }
    }
}

// ── Accueil ──────────────────────────────────────────────────────────────────────────────

private fun greeting(): String {
    val h = Calendar.getInstance().get(Calendar.HOUR_OF_DAY)
    return if (h in 5..17) "Bonjour" else "Bonsoir"
}

private class Tile(val id: String, val title: String, val cover: String?, val liked: Boolean, val open: () -> Unit)

@Composable
fun HomeScreen() {
    val mixes by load("mixes") { Hub.api.mixes() }
    val radios by load("radios") { Hub.api.radios() }
    val recent by load("recent") { Hub.api.history(30) }
    val albums by load("lib-album") { Hub.api.library("album") }
    val playlists by load("lib-playlists") { Hub.api.playlists() }
    val exclusives by load("exclusives") { Hub.api.exclusives() }
    val session by Hub.session.collectAsState()
    val update by Updater.state.collectAsState()
    val me = Hub.settings.deviceId
    val scope = rememberCoroutineScope()

    val mixList = (mixes as? Load.Done)?.value.orEmpty()
    val recentTracks = (recent as? Load.Done)?.value?.items.orEmpty()
        .map { Track(source = it.source, sourceId = it.sourceId, title = it.title, artist = it.subtitle.orEmpty(), coverUrl = it.coverUrl) }
        .distinctBy { "${it.source}:${it.sourceId}" }
    // Accès rapide, en haut comme sur Spotify : les titres aimés, les playlists, puis des mix pour compléter.
    val tiles = buildList {
        add(Tile("liked", "Titres aimés", null, true) { Nav.go(Route.Liked) })
        (playlists as? Load.Done)?.value.orEmpty().take(5).forEach { p ->
            add(Tile("p${p.id}", p.name, p.coverUrl ?: p.covers.firstOrNull(), false) { Nav.go(Route.PlaylistPage(p.id, p.name)) })
        }
        mixList.forEach { m -> if (size < 6) add(Tile(m.id, m.title, m.covers.firstOrNull(), false) { Nav.go(Route.MixPage(m)) }) }
    }

    LazyColumn(Modifier.fillMaxSize(), contentPadding = PagePadding) {
        item(key = "title") { SonaText(greeting(), 32.sp, FontWeight.Bold, title = true, modifier = Modifier.padding(bottom = 14.dp)) }

        (update as? UpdateState.Ready)?.let { u ->
            item(key = "update") {
                Banner("Sona ${u.versionName} est prête", "L'application se ferme le temps de l'installation.", null) {
                    PillButton("Installer", { Updater.install() }, Modifier.focusKey("update", default = true))
                }
            }
        }

        val s = session
        if (s != null && s.deviceId != me && s.track != null) {
            item(key = "resume") {
                Banner(s.track.title, "${s.track.artist} · en cours sur ${s.deviceName}", s.track.coverUrl) {
                    PillButton("Écouter ici", { Hub.remote(me, "transfer") }, Modifier.focusKey("resume", default = true), icon = Icons.Filled.Cast)
                }
            }
        }

        tiles.chunked(3).forEachIndexed { row, group ->
            item(key = "tiles$row") {
                Row(Modifier.fillMaxWidth().padding(vertical = 5.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    group.forEachIndexed { i, tile ->
                        QuickTile(tile.title, tile.cover, tile.liked, tile.open, Modifier.weight(1f).focusKey("tile:${tile.id}", default = row == 0 && i == 0))
                    }
                    repeat(3 - group.size) { Spacer(Modifier.weight(1f)) }
                }
            }
        }

        shelf("recent", "Écoutés récemment", recentTracks, { "${it.source}:${it.sourceId}" }) { t, m ->
            CoverCard(t.coverUrl, t.title, t.artist, { play(recentTracks, recentTracks.indexOf(t), "Écoutés récemment") }, m, size = 140.dp)
        }
        shelf("mix", "Tes mix", mixList, { it.id }) { mix, m ->
            CoverCard(mix.covers.firstOrNull(), mix.title, mix.subtitle, { Nav.go(Route.MixPage(mix)) }, m, size = 140.dp)
        }
        shelf("exclusives", "Exclus", (exclusives as? Load.Done)?.value.orEmpty().let(ExclusiveGroups::of), { it.key }) { g, m ->
            CoverCard(g.cover, g.label, "${g.tracks.size} exclu${if (g.tracks.size > 1) "s" else ""}", { Nav.go(g.route) }, m, size = 140.dp, round = !g.archive)
        }
        shelf("albums", "Tes albums", (albums as? Load.Done)?.value?.items.orEmpty(), { "${it.source}:${it.sourceId}" }) { a, m ->
            CoverCard(a.coverUrl, a.title, a.subtitle, { Nav.go(Route.AlbumPage(a.source, a.sourceId, a.title, a.coverUrl)) }, m, size = 140.dp)
        }
        shelf("radio", "Radios", (radios as? Load.Done)?.value.orEmpty().flatMap { it.radios }.take(24), { it.id }) { radio, m ->
            CoverCard(radio.pictureUrl, radio.title, "Radio", {
                scope.launch {
                    runCatching { withContext(Dispatchers.IO) { Hub.api.radioTracks(radio.id) } }
                        .onSuccess { play(it, 0, "Radio ${radio.title}") }
                        .onFailure { Hub.message.value = it.message ?: "Radio indisponible" }
                }
            }, m, size = 130.dp, round = true)
        }

        // Rien d'arrivé encore, ou le serveur ne répond pas : on le dit.
        if (mixList.isEmpty()) item(key = "loading") { Loaded(mixes) { } }
    }
}

@Composable
private fun Banner(title: String, text: String, cover: String?, action: @Composable () -> Unit) {
    Row(
        Modifier.padding(bottom = 10.dp).fillMaxWidth().glass(strong = true).padding(14.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        if (cover != null) Cover(cover, Modifier.size(64.dp))
        Column(Modifier.weight(1f)) {
            SonaText(title, 20.sp, FontWeight.Bold, maxLines = 1)
            SonaText(text, 15.sp, tone = 1, maxLines = 1)
        }
        action()
    }
}

/** Tuile d'accès rapide : petite pochette et nom. */
@Composable
private fun QuickTile(title: String, cover: String?, liked: Boolean, onClick: () -> Unit, modifier: Modifier) {
    val look = LocalLook.current
    val shape = RoundedCornerShape(if (look.corner < 6.dp) look.corner else 10.dp)
    Row(
        modifier.pressable(shape, focusScale = 1.04f, onClick = onClick).height(60.dp).clip(shape).background(look.surfaceStrong),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Cover(cover, Modifier.size(60.dp), fallback = if (liked) Icons.Rounded.Favorite else Icons.Rounded.LibraryMusic)
        SonaText(title, 16.sp, FontWeight.SemiBold, maxLines = 2, modifier = Modifier.padding(horizontal = 12.dp))
    }
}

// ── Bibliothèque ─────────────────────────────────────────────────────────────────────────

private enum class LibTab(val label: String) { Titres("Titres aimés"), Albums("Albums"), Artistes("Artistes"), Playlists("Playlists") }

@Composable
fun LibraryScreen() {
    var tab by rememberSaveable { mutableStateOf(LibTab.Titres) }
    Column(Modifier.fillMaxSize().padding(start = 20.dp, end = 20.dp, top = 22.dp)) {
        SonaText("Bibliothèque", 32.sp, FontWeight.Bold, title = true)
        // En remontant sur les filtres, on tombe sur celui qui est choisi (pas sur le plus proche à l'écran).
        val selected = remember { FocusRequester() }
        Row(
            Modifier
                .padding(top = 12.dp, bottom = 6.dp)
                .focusProperties { enter = { if (it == FocusDirection.Up || it == FocusDirection.Down) selected else FocusRequester.Default } }
                .focusGroup(),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            LibTab.entries.forEach { t ->
                Chip(t.label, t == tab, { tab = t }, (if (t == tab) Modifier.focusRequester(selected) else Modifier).focusKey("tab:${t.name}"))
            }
        }
        Box(Modifier.weight(1f)) {
            when (tab) {
                LibTab.Titres -> {
                    val s by load("lib-track") { Hub.api.library("track") }
                    Loaded(s) { r ->
                        if (r.items.isEmpty()) EmptyState("Aucun titre aimé", "Ajoute-en avec le cœur du lecteur.")
                        else TrackList(r.items.map { it.asTrack() }, "Titres aimés")
                    }
                }
                LibTab.Albums -> {
                    val s by load("lib-album") { Hub.api.library("album") }
                    Loaded(s) { r ->
                        if (r.items.isEmpty()) EmptyState("Aucun album", "Ouvre un album et choisis le cœur pour le garder ici.")
                        else Grid(r.items, { "${it.source}:${it.sourceId}" }) { a, m ->
                            CoverCard(a.coverUrl, a.title, a.subtitle, { Nav.go(Route.AlbumPage(a.source, a.sourceId, a.title, a.coverUrl)) }, m, size = 140.dp)
                        }
                    }
                }
                LibTab.Artistes -> {
                    val s by load("lib-artist") { Hub.api.library("artist") }
                    Loaded(s) { r ->
                        if (r.items.isEmpty()) EmptyState("Aucun artiste", "Ouvre un artiste et choisis le cœur pour le garder ici.")
                        else Grid(r.items, { "${it.source}:${it.sourceId}" }) { a, m ->
                            CoverCard(a.coverUrl, a.title, null, { Nav.go(Route.ArtistPage(a.source, a.sourceId, a.title, a.coverUrl)) }, m, size = 130.dp, round = true)
                        }
                    }
                }
                LibTab.Playlists -> {
                    val s by load("lib-playlists") { Hub.api.playlists() }
                    Loaded(s) { list ->
                        if (list.isEmpty()) EmptyState("Aucune playlist", "Crée-en une sur ton téléphone ou sur le site.")
                        else Grid(list, { "${it.id}" }) { p, m ->
                            CoverCard(p.coverUrl ?: p.covers.firstOrNull(), p.name, "${p.trackCount} titres", { Nav.go(Route.PlaylistPage(p.id, p.name)) }, m, size = 140.dp)
                        }
                    }
                }
            }
        }
    }
}

@Composable
internal fun <T> Grid(items: List<T>, id: (T) -> String, size: Dp = 156.dp, card: @Composable (T, Modifier) -> Unit) {
    val list = remember(items) { items.distinctBy(id) }
    LazyVerticalGrid(
        GridCells.Adaptive(size), Modifier.fillMaxSize(),
        verticalArrangement = Arrangement.spacedBy(6.dp), horizontalArrangement = Arrangement.spacedBy(6.dp),
        contentPadding = PaddingValues(top = 14.dp, bottom = 120.dp, start = 4.dp, end = 4.dp),
    ) {
        itemsIndexed(list, key = { _, item -> id(item) }) { i, item -> card(item, Modifier.focusKey("grid:${id(item)}", default = i == 0)) }
    }
}

@Composable
private fun TrackList(tracks: List<Track>, name: String) {
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(top = 10.dp, bottom = 100.dp, start = 4.dp, end = 4.dp)) {
        item(key = "actions") {
            Row(Modifier.padding(bottom = 8.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                PillButton("Lecture", { play(tracks, 0, name) }, Modifier.focusKey("play", default = true), icon = Icons.Filled.PlayArrow)
                PillButton("Aléatoire", { play(tracks.shuffled(), 0, name) }, Modifier.focusKey("shuffle"), primary = false, icon = Icons.Filled.Shuffle)
            }
        }
        itemsIndexed(tracks) { i, t -> TrackItem(t, { play(tracks, i, name) }, Modifier.focusKey("t:$i"), current = isCurrent(t)) }
    }
}

// ── Fiches : album, playlist, artiste, mix, titres aimés ─────────────────────────────────

@Composable
internal fun PageHeader(
    title: String,
    sub: String?,
    cover: String?,
    kind: String,
    round: Boolean = false,
    fallback: androidx.compose.ui.graphics.vector.ImageVector = Icons.Rounded.LibraryMusic,
    buttons: @Composable () -> Unit,
) {
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(24.dp), verticalAlignment = Alignment.Bottom) {
        Cover(cover, Modifier.size(176.dp), round, fallback)
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            SonaText(kind.uppercase(), 13.sp, FontWeight.Bold, tone = 2)
            SonaText(title, 34.sp, FontWeight.ExtraBold, maxLines = 2, title = true)
            if (!sub.isNullOrBlank()) SonaText(sub, 16.sp, tone = 1, maxLines = 2)
            Spacer(Modifier.height(8.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) { buttons() }
        }
    }
}

@Composable
internal fun PlayButtons(tracks: List<Track>, name: String, focusFirst: Boolean = true) {
    // Le haut de la page est le plus probable : son adresse se cherche déjà.
    LaunchedEffect(tracks.firstOrNull()?.key) {
        kotlinx.coroutines.delay(700)
        Ahead.announce(tracks.take(2))
    }
    PillButton("Lecture", { play(tracks, 0, name) }, Modifier.focusKey("play", default = focusFirst), icon = Icons.Filled.PlayArrow)
    PillButton("Aléatoire", { play(tracks.shuffled(), 0, name) }, Modifier.focusKey("shuffle"), primary = false, icon = Icons.Filled.Shuffle)
}

/** Garder un album ou un artiste dans la bibliothèque. */
@Composable
internal fun KeepButton(kind: String, source: String, id: String) {
    val scope = rememberCoroutineScope()
    var kept by remember { mutableStateOf<Boolean?>(null) }
    LaunchedEffect(kind, source, id) {
        kept = withContext(Dispatchers.IO) {
            runCatching { Hub.api.library(kind, 500).items.any { it.source == source && it.sourceId == id } }.getOrNull()
        }
    }
    val on = kept ?: return
    TvIconButton(
        if (on) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
        if (on) "Retirer de la bibliothèque" else "Ajouter à la bibliothèque",
        {
            kept = !on
            scope.launch {
                runCatching {
                    withContext(Dispatchers.IO) { if (on) Hub.api.libraryRemove(kind, source, id) else Hub.api.libraryAdd(kind, source, id) }
                }.onSuccess {
                    Hub.message.value = if (on) "Retiré de ta bibliothèque" else "Ajouté à ta bibliothèque"
                }.onFailure {
                    kept = on
                    Hub.message.value = it.message ?: "Impossible pour le moment"
                }
            }
        },
        Modifier.focusKey("keep"), size = 54.dp, iconSize = 26.dp,
    )
}

internal fun LazyListScope.trackRows(tracks: List<Track>, name: String, showCover: Boolean) {
    itemsIndexed(tracks) { i, t ->
        TrackItem(t, { play(tracks, i, name) }, Modifier.focusKey("t:$i"), number = i + 1, current = isCurrent(t), showCover = showCover)
    }
}

@Composable
internal fun PageList(content: LazyListScope.() -> Unit) {
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PagePadding, content = content)
}

@Composable
fun CollectionPage(title: String, sub: String?, cover: String?, tracks: List<Track>, kind: String, extra: @Composable () -> Unit = {}) {
    PageList {
        item(key = "head") {
            PageHeader(title, sub, cover, kind) {
                PlayButtons(tracks, title)
                extra()
            }
            Spacer(Modifier.height(16.dp))
        }
        trackRows(tracks, title, showCover = kind == "Playlist" || kind == "Mix")
    }
}

@Composable
fun LikedPageScreen() {
    val s by load("lib-track") { Hub.api.library("track") }
    PageLoaded(s) { r ->
        val tracks = r.items.map { it.asTrack() }
        PageList {
            item(key = "head") {
                PageHeader("Titres aimés", "${tracks.size} titres", null, "Bibliothèque", fallback = Icons.Rounded.Favorite) {
                    if (tracks.isNotEmpty()) PlayButtons(tracks, "Titres aimés")
                }
                Spacer(Modifier.height(16.dp))
            }
            trackRows(tracks, "Titres aimés", showCover = true)
        }
    }
}

/** Une fiche entière en chargement ou en erreur. */
@Composable
internal fun <T> PageLoaded(state: Load<T>, content: @Composable (T) -> Unit) {
    if (state is Load.Done) content(state.value)
    else Box(Modifier.fillMaxSize().padding(40.dp), Alignment.Center) { Loaded(state) { } }
}

@Composable
fun AlbumPageScreen(route: Route.AlbumPage) {
    val s by load(route) { Hub.api.album(route.source, route.id) }
    PageLoaded(s) { a ->
        CollectionPage(a.title, listOfNotNull(a.artist, a.year).joinToString(" · "), a.coverUrl ?: route.cover, a.tracks, "Album") {
            KeepButton("album", route.source, route.id)
            a.artistSourceId?.let { artist ->
                TvIconButton(Icons.Rounded.Person, "Voir l'artiste", { Nav.go(Route.ArtistPage(a.source, artist, a.artist, null)) }, Modifier.focusKey("artist"), size = 54.dp, iconSize = 26.dp)
            }
        }
    }
}

@Composable
fun PlaylistPageScreen(route: Route.PlaylistPage) {
    val s by load(route) { Hub.api.playlist(route.id) }
    PageLoaded(s) { p ->
        CollectionPage(p.name, p.description ?: "${p.trackCount} titres", p.coverUrl ?: p.covers.firstOrNull(), p.entries.map { it.track }, "Playlist")
    }
}

/** Un artiste à identités (FEMTOGO…) s'ouvre sur ses archives ; les autres, sur leur page habituelle. */
@Composable
fun ArtistPageScreen(route: Route.ArtistPage) {
    val s by load("personas:${route.source}:${route.id}") { runCatching { Hub.api.personas(route.source, route.id) }.getOrDefault(emptyList()) }
    PageLoaded(s) { personas -> if (personas.isEmpty()) CatalogArtistScreen(route) else ArchiveScreen(route, personas) }
}

@Composable
private fun CatalogArtistScreen(route: Route.ArtistPage) {
    val exclusives by load("exclusives") { Hub.api.exclusives() }
    val top by load(route) { Hub.api.artistTopTracks(route.source, route.id) }
    val disco by load("disco:${route.source}:${route.id}") { Hub.api.artistAlbums(route.source, route.id) }
    val related by load("related:${route.source}:${route.id}") { Hub.api.related(route.source, route.id) }
    val picture by load("artist:${route.source}:${route.id}") { route.picture ?: Hub.api.artist(route.source, route.id).pictureUrl.orEmpty() }
    var all by rememberSaveable { mutableStateOf(false) }
    PageLoaded(top) { tracks ->
        val shown = if (all) tracks else tracks.take(5)
        val releases = (disco as? Load.Done)?.value
        PageList {
            item(key = "head") {
                PageHeader(route.name, null, (picture as? Load.Done)?.value, "Artiste", round = true, fallback = Icons.Rounded.Person) {
                    if (tracks.isNotEmpty()) PlayButtons(tracks, route.name)
                    KeepButton("artist", route.source, route.id)
                }
                Spacer(Modifier.height(8.dp))
            }
            if (tracks.isNotEmpty()) item(key = "h:top") { SectionHeader("Populaires") }
            trackRows(shown, route.name, showCover = true)
            if (tracks.size > 5) {
                item(key = "more") {
                    PillButton(if (all) "Voir moins" else "Voir plus", { all = !all }, Modifier.padding(top = 8.dp).focusKey("more"), primary = false)
                }
            }
            val album: @Composable (Album, Modifier) -> Unit = { a, m ->
                CoverCard(a.coverUrl, a.title, a.year, { Nav.go(Route.AlbumPage(a.source, a.sourceId, a.title, a.coverUrl)) }, m, size = 140.dp)
            }
            shelf("albums", "Albums", releases?.albums.orEmpty(), { it.sourceId }, album)
            shelf("singles", "Singles", releases?.singles.orEmpty(), { it.sourceId }, album)
            val extra = (exclusives as? Load.Done)?.value.orEmpty().filter { it.artistRouteSource == route.source && it.artistSourceId == route.id }
            if (extra.isNotEmpty()) {
                item(key = "h:exclus") { SectionHeader("Exclus") }
                itemsIndexed(extra) { i, t ->
                    TrackItem(t, { play(extra, i, "Exclus · ${route.name}") }, Modifier.focusKey("x:$i"), current = isCurrent(t))
                }
            }
            shelf("related", "Les fans aiment aussi", (related as? Load.Done)?.value.orEmpty(), { it.sourceId }) { a, m ->
                CoverCard(a.pictureUrl, a.name, "Artiste", { Nav.go(Route.ArtistPage(a.source, a.sourceId, a.name, a.pictureUrl)) }, m, size = 120.dp, round = true)
            }
        }
    }
}
