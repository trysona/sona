package fr.sona.quest

import android.view.TextureView
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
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
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Shuffle
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Album
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.PlaylistAdd
import androidx.compose.material.icons.rounded.PlaylistPlay
import androidx.compose.material.icons.rounded.QueueMusic
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

// ── Menu d'un titre (⋮ ou appui maintenu sur une ligne) ──────────────────────────────

@Composable
fun TrackDialogs() {
    val menu by Hub.menuFor.collectAsState()
    val adding by Hub.playlistFor.collectAsState()
    menu?.let { TrackMenu(it) { Hub.menuFor.value = null } }
    adding?.let { PlaylistPicker(it) { Hub.playlistFor.value = null } }
}

@Composable
private fun DialogBox(title: String, sub: String, onDismiss: () -> Unit, content: @Composable () -> Unit) {
    val look = LocalLook.current
    Dialog(onDismissRequest = onDismiss, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Column(
            Modifier.reveal().width(560.dp).background(look.background, RoundedCornerShape(26.dp)).glass(26.dp, strong = true).padding(22.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            SonaText(title, 24.sp, FontWeight.Bold, title = true, maxLines = 1)
            SonaText(sub, 16.sp, tone = 1, maxLines = 1, modifier = Modifier.padding(bottom = 8.dp))
            content()
        }
    }
}

@Composable
private fun MenuRow(icon: ImageVector, label: String, modifier: Modifier = Modifier, onClick: () -> Unit) {
    val look = LocalLook.current
    val shape = RoundedCornerShape(look.corner)
    Row(
        modifier.fillMaxWidth().pressable(onClick = onClick).clip(shape).padding(horizontal = 14.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Icon(icon, null, tint = look.secondary, modifier = Modifier.size(24.dp))
        SonaText(label, 18.sp, FontWeight.Medium, maxLines = 1)
    }
}

@Composable
private fun TrackMenu(track: Track, onDismiss: () -> Unit) {
    val liked by Hub.liked.collectAsState()
    val like = track.key in liked
    fun then(action: () -> Unit) {
        onDismiss()
        action()
    }
    fun open(route: Route) = then {
        Nav.playerOpen.value = false
        Nav.go(route)
    }
    DialogBox(track.title, track.artistLine, onDismiss) {
        MenuRow(Icons.Rounded.PlaylistPlay, "Lire ensuite") { then { Hub.playNext(track) } }
        MenuRow(Icons.Rounded.QueueMusic, "Ajouter à la file") { then { Hub.playLater(track) } }
        MenuRow(Icons.Rounded.PlaylistAdd, "Ajouter à une playlist…") { then { Hub.playlistFor.value = track } }
        MenuRow(if (like) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder, if (like) "Retirer des titres aimés" else "Ajouter aux titres aimés") {
            then { Hub.toggleLike(track) }
        }
        track.artistRoute()?.let { route -> MenuRow(Icons.Rounded.Person, "Voir l'artiste") { open(route) } }
        track.albumSourceId?.takeIf { track.source != "exclusive" }?.let { id ->
            MenuRow(Icons.Rounded.Album, "Voir l'album") { open(Route.AlbumPage(track.source, id, track.album.orEmpty(), track.coverUrl)) }
        }
    }
}

@Composable
private fun PlaylistPicker(track: Track, onDismiss: () -> Unit) {
    val lists by load("lib-playlists") { Hub.api.playlists() }
    fun save(name: String, action: suspend () -> Unit) {
        onDismiss()
        Hub.scope.launch {
            runCatching { withContext(Dispatchers.IO) { action() } }
                .onSuccess { Hub.message.value = "Ajouté à « $name »" }
                .onFailure { Hub.message.value = it.message ?: "Impossible pour le moment" }
        }
    }
    DialogBox("Ajouter à une playlist", "${track.title} · ${track.artistLine}", onDismiss) {
        Loaded(lists) { all ->
            val mine = all.filter { it.canEdit }
            val name = "Ma playlist n° ${mine.size + 1}"
            LazyColumn(Modifier.heightIn(max = 330.dp), contentPadding = PaddingValues(4.dp)) {
                item { MenuRow(Icons.Rounded.Add, "Nouvelle playlist") { save(name) { Hub.api.createPlaylist(name, listOf(track)) } } }
                itemsIndexed(mine) { _, p ->
                    val look = LocalLook.current
                    val shape = RoundedCornerShape(look.corner)
                    Row(
                        Modifier.fillMaxWidth().pressable { save(p.name) { Hub.api.addToPlaylist(p.id, listOf(track)) } }.clip(shape).padding(8.dp),
                        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp),
                    ) {
                        Cover(p.coverUrl ?: p.covers.firstOrNull(), Modifier.size(46.dp))
                        Column(Modifier.weight(1f)) {
                            SonaText(p.name, 18.sp, FontWeight.Medium, maxLines = 1)
                            SonaText("${p.trackCount} titre${if (p.trackCount > 1) "s" else ""}", 14.sp, tone = 1)
                        }
                    }
                }
            }
        }
    }
}

// ── Exclus ───────────────────────────────────────────────────────────────────

private val PagePadding = PaddingValues(start = 30.dp, end = 30.dp, top = 20.dp, bottom = 40.dp)

private fun count(n: Int, word: String) = "$n $word${if (n > 1) "s" else ""}"

@Composable
fun PlayButtons(tracks: List<Track>, name: String) {
    // Le haut de la page est le plus probable : son adresse se cherche déjà.
    LaunchedEffect(tracks.firstOrNull()?.key) {
        delay(700)
        Ahead.announce(tracks.take(2))
    }
    PillButton("Lecture", { Hub.playQueue(tracks, 0, name) }, Modifier.width(170.dp), icon = Icons.Filled.PlayArrow)
    PillButton("Aléatoire", { Hub.playQueue(tracks.shuffled(), 0, name) }, Modifier.width(170.dp), primary = false, icon = Icons.Filled.Shuffle)
}

@Composable
private fun ArtistHeader(name: String, sub: String, cover: String?, tracks: List<Track>, playName: String) {
    Row(Modifier.fillMaxWidth().reveal(0).padding(bottom = 14.dp), horizontalArrangement = Arrangement.spacedBy(28.dp), verticalAlignment = Alignment.CenterVertically) {
        Cover(cover, Modifier.size(200.dp), round = true)
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            SonaText(name, 40.sp, FontWeight.ExtraBold, maxLines = 2, title = true)
            SonaText(sub, 16.sp, tone = 1)
            Spacer(Modifier.height(8.dp))
            if (tracks.isNotEmpty()) Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) { PlayButtons(tracks, playName) }
        }
    }
}

private fun <T> LazyListScope.shelf(title: String, items: List<T>, card: @Composable (T) -> Unit) {
    if (items.isEmpty()) return
    item { SectionHeader(title) }
    item { HorizontalShelf(items) { _, it -> card(it) } }
}

private fun LazyListScope.rows(tracks: List<Track>, name: String) {
    itemsIndexed(tracks) { i, t -> TrackItem(t, { Hub.playQueue(tracks, i, name) }, current = isCurrent(t)) }
}

@Composable
fun ExclusiveCard(g: ExclusiveGroup) {
    CoverCard(g.cover, g.label, (if (g.archive) "Archives · " else "") + count(g.tracks.size, "exclu"), { Nav.go(g.route) }, size = 160.dp, round = !g.archive)
}

@Composable
fun ExclusivesScreen() {
    val s by load("exclusives") { Hub.api.exclusives() }
    Loaded(s) { tracks ->
        val groups = remember(tracks) { ExclusiveGroups.of(tracks) }
        Column(Modifier.fillMaxSize().padding(horizontal = 30.dp, vertical = 26.dp)) {
            Row(Modifier.padding(bottom = 14.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                PageTitle("Exclus", "Des titres introuvables ailleurs. Choisis un artiste.", Modifier.weight(1f).reveal(0))
                if (tracks.isNotEmpty()) PlayButtons(tracks, "Exclus")
            }
            if (tracks.isEmpty()) EmptyState("Aucun exclu pour l'instant")
            else LazyVerticalGrid(
                GridCells.Adaptive(170.dp), verticalArrangement = Arrangement.spacedBy(20.dp), horizontalArrangement = Arrangement.spacedBy(18.dp),
                contentPadding = PaddingValues(bottom = 24.dp),
            ) { items(groups, key = { it.key }) { ExclusiveCard(it) } }
        }
    }
}

@Composable
fun ExclusiveArtistScreen(route: Route.ExclusiveArtist) {
    val s by load("exclusives") { Hub.api.exclusives() }
    Loaded(s) { all ->
        val group = remember(all, route.key) { ExclusiveGroups.find(all, route.key) }
        if (group == null) {
            EmptyState("Page indisponible", "Cet artiste n'a pas d'exclu (ou plus).")
            return@Loaded
        }
        LazyColumn(Modifier.fillMaxSize(), contentPadding = PagePadding) {
            item { ArtistHeader(group.label, "Exclus · ${count(group.tracks.size, "titre")}", group.cover, group.tracks, group.label) }
            rows(group.tracks, group.label)
            shelf("Sorties", group.releases) { r -> CoverCard(r.cover, r.title, r.year, { Nav.go(r) }, size = 160.dp) }
        }
    }
}

/** Un artiste à identités (FEMTOGO…) s'ouvre sur ses archives ; les autres, sur leur page habituelle. */
@Composable
fun ArtistPageScreen(route: Route.ArtistPage) {
    val s by load("personas:${route.source}:${route.id}") { runCatching { Hub.api.personas(route.source, route.id) }.getOrDefault(emptyList()) }
    Loaded(s) { personas -> if (personas.isEmpty()) CatalogArtistScreen(route) else ArchiveScreen(route, personas) }
}

@Composable
private fun CatalogArtistScreen(route: Route.ArtistPage) {
    val top by load(route) { Hub.api.artistTopTracks(route.source, route.id) }
    val disco by load("disco:${route.source}:${route.id}") { Hub.api.artistAlbums(route.source, route.id) }
    val related by load("related:${route.source}:${route.id}") { Hub.api.related(route.source, route.id) }
    val picture by load("artist:${route.source}:${route.id}") { route.picture ?: Hub.api.artist(route.source, route.id).pictureUrl.orEmpty() }
    val exclusives by load("exclusives") { Hub.api.exclusives() }
    var all by rememberSaveable { mutableStateOf(false) }
    Loaded(top) { tracks ->
        val releases = (disco as? Load.Done)?.value
        val extra = (exclusives as? Load.Done)?.value.orEmpty().filter { it.artistRouteSource == route.source && it.artistSourceId == route.id }
        LazyColumn(Modifier.fillMaxSize(), contentPadding = PagePadding) {
            item { ArtistHeader(route.name, "Artiste", (picture as? Load.Done)?.value, tracks, route.name) }
            if (tracks.isNotEmpty()) item { SectionHeader("Populaires") }
            itemsIndexed(if (all) tracks else tracks.take(5)) { i, t -> TrackItem(t, { Hub.playQueue(tracks, i, route.name) }, current = isCurrent(t)) }
            if (tracks.size > 5) item { PillButton(if (all) "Voir moins" else "Voir plus", { all = !all }, Modifier.padding(top = 8.dp), primary = false) }
            val album: @Composable (Album) -> Unit = { a ->
                CoverCard(a.coverUrl, a.title, a.year, { Nav.go(Route.AlbumPage(a.source, a.sourceId, a.title, a.coverUrl)) }, size = 170.dp)
            }
            shelf("Albums", releases?.albums.orEmpty(), album)
            shelf("Singles", releases?.singles.orEmpty(), album)
            if (extra.isNotEmpty()) item { SectionHeader("Exclus") }
            rows(extra, "Exclus · ${route.name}")
            shelf("Les fans aiment aussi", (related as? Load.Done)?.value.orEmpty()) { a ->
                CoverCard(a.pictureUrl, a.name, "Artiste", { Nav.go(Route.ArtistPage(a.source, a.sourceId, a.name, a.pictureUrl)) }, size = 150.dp, round = true)
            }
        }
    }
}

/** Page d'un artiste à identités (« FEMTO », archives) : une identité à la fois, ses sorties, puis ses titres. */
@Composable
private fun ArchiveScreen(route: Route.ArtistPage, personas: List<String>) {
    val look = LocalLook.current
    val s by load("archive:${route.source}:${route.id}") { Hub.api.archive(route.source, route.id) }
    Loaded(s) { archive ->
        val names = archive.personas.ifEmpty { personas }
        var persona by rememberSaveable { mutableStateOf(names.firstOrNull().orEmpty()) }
        val releases = archive.releases.filter { it.persona == persona }
        val tracks = releases.flatMap { it.tracks }
        val name = "$ARCHIVE_NAME · $persona"
        LazyColumn(Modifier.fillMaxSize(), contentPadding = PagePadding) {
            item { ArtistHeader(ARCHIVE_NAME, "Archives · ${count(archive.releases.sumOf { it.tracks.size }, "titre")}", releases.firstOrNull()?.coverUrl ?: route.picture, tracks, name) }
            item {
                HorizontalShelf(names) { _, n ->
                    Box(
                        Modifier.clip(RoundedCornerShape(50)).background(if (n == persona) look.buttonFill else look.surfaceStrong)
                            .pressable { persona = n }.padding(horizontal = 20.dp, vertical = 10.dp),
                    ) { SonaText(n, 15.sp, FontWeight.SemiBold, color = if (n == persona) look.buttonText else look.primary) }
                }
            }
            val card: @Composable (ArchiveRelease) -> Unit = { r ->
                CoverCard(r.coverUrl, r.album, r.year, { Nav.go(Route.ExclusiveRelease(r.album, r.persona, r.year, r.coverUrl, r.tracks)) }, size = 160.dp)
            }
            shelf("Albums", releases.filter { it.kind != "ep" && it.kind != "single" }, card)
            shelf("EP", releases.filter { it.kind == "ep" }, card)
            shelf("Singles", releases.filter { it.kind == "single" }, card)
            item { if (tracks.isNotEmpty()) SectionHeader("Tous les titres") else SonaText("Aucune sortie de $persona pour l'instant.", 16.sp, tone = 1, modifier = Modifier.padding(top = 20.dp)) }
            rows(tracks, name)
        }
    }
}

// ── Clip ─────────────────────────────────────────────────────────────────────

/** Le clip en grand. Un appui montre ou cache les commandes ; le fermer rend la musique où elle en était. */
@Composable
fun ClipScreen(track: Track, onClose: () -> Unit) {
    val clip = remember(track.key) { ClipPlayer(track) }
    val phase by clip.phase.collectAsState()
    val playing by clip.playing.collectAsState()
    val aspect by clip.aspect.collectAsState()
    val ended by clip.ended.collectAsState()
    var touches by remember { mutableIntStateOf(0) }
    var controls by remember { mutableStateOf(true) }
    var slow by remember { mutableStateOf(false) }
    val lifecycle = LocalLifecycleOwner.current.lifecycle

    DisposableEffect(clip) {
        val resume = Hub.playing.value || Hub.buffering.value
        Hub.pause()
        val observer = LifecycleEventObserver { _, event -> if (event == Lifecycle.Event.ON_STOP) clip.player.pause() }
        lifecycle.addObserver(observer)
        onDispose {
            lifecycle.removeObserver(observer)
            clip.release()
            if (resume) Hub.resume()
        }
    }
    LaunchedEffect(touches, playing, controls) {
        if (playing && controls) {
            delay(3_500)
            controls = false
        }
    }
    LaunchedEffect(phase) {
        slow = false
        if (phase == ClipPlayer.Phase.Loading) {
            delay(6_000)
            slow = true
        }
    }
    LaunchedEffect(ended) { if (ended) onClose() }
    BackHandler { onClose() }

    Box(
        Modifier.fillMaxSize().background(Color.Black).clickable(remember { MutableInteractionSource() }, null) { controls = !controls },
        Alignment.Center,
    ) {
        AndroidView(
            factory = { TextureView(it).also { view -> view.keepScreenOn = true; clip.player.setVideoTextureView(view) } },
            modifier = Modifier.aspectRatio(aspect, matchHeightConstraintsFirst = aspect < 16f / 9f),
        )
        when (phase) {
            ClipPlayer.Phase.Failed -> Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(16.dp)) {
                SonaText("Le clip ne se lance pas pour l'instant.", 18.sp, FontWeight.SemiBold, color = Color.White)
                PillButton("Réessayer", { clip.retry() })
            }
            ClipPlayer.Phase.Loading -> Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(14.dp)) {
                CircularProgressIndicator(Modifier.size(44.dp), color = Color.White, strokeWidth = 4.dp)
                if (slow) SonaText("Le clip se prépare, encore un instant…", 15.sp, color = Color.White.copy(alpha = 0.7f))
            }
            ClipPlayer.Phase.Showing -> Unit
        }
        AnimatedVisibility(controls && phase == ClipPlayer.Phase.Showing, Modifier.align(Alignment.BottomCenter), enter = fadeIn(tween(200)), exit = fadeOut(tween(400))) {
            ClipBar(track, clip, playing) { touches++ }
        }
        if (controls || phase != ClipPlayer.Phase.Showing) {
            IconButton(onClose, Modifier.align(Alignment.TopStart).padding(18.dp).background(Color.Black.copy(alpha = 0.5f), CircleShape)) {
                Icon(Icons.Filled.Close, "Fermer le clip", tint = Color.White)
            }
        }
    }
}

@Composable
private fun ClipBar(track: Track, clip: ClipPlayer, playing: Boolean, onTouch: () -> Unit) {
    val position by clip.positionMs.collectAsState()
    val duration by clip.durationMs.collectAsState()
    var drag by remember { mutableStateOf<Float?>(null) }
    val total = duration.coerceAtLeast(1L).toFloat()
    Column(Modifier.fillMaxWidth().background(Brush.verticalGradient(listOf(Color.Transparent, Color.Black.copy(alpha = 0.85f)))).padding(start = 30.dp, end = 30.dp, top = 50.dp, bottom = 18.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
            Box(Modifier.size(54.dp).clip(CircleShape).background(Color.White).pressable { onTouch(); clip.toggle() }, Alignment.Center) {
                Icon(if (playing) Icons.Filled.Pause else Icons.Filled.PlayArrow, if (playing) "Pause" else "Lecture", tint = Color.Black, modifier = Modifier.size(32.dp))
            }
            Column(Modifier.weight(1f)) {
                SonaText(track.title, 20.sp, FontWeight.Bold, maxLines = 1, color = Color.White)
                SonaText(track.artistLine, 15.sp, maxLines = 1, color = Color.White.copy(alpha = 0.7f))
            }
            SonaText("${formatTime((drag ?: position.toFloat()).toLong())} / ${formatTime(duration)}", 14.sp, color = Color.White.copy(alpha = 0.7f))
        }
        Slider(
            value = (drag ?: position.toFloat()).coerceIn(0f, total),
            onValueChange = { drag = it; onTouch() },
            onValueChangeFinished = {
                drag?.let { clip.seekTo(it.toLong()) }
                drag = null
            },
            valueRange = 0f..total,
            colors = SliderDefaults.colors(thumbColor = Color.White, activeTrackColor = Color.White, inactiveTrackColor = Color.White.copy(alpha = 0.25f)),
        )
    }
}
