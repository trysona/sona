package fr.sona.tv

import android.view.SurfaceView
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.focusable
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
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Album
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.PlaylistAdd
import androidx.compose.material.icons.rounded.PlaylistPlay
import androidx.compose.material.icons.rounded.QueueMusic
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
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

// ── Menu d'un titre (OK maintenu sur une ligne) ──────────────────────────────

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
            Modifier.freshKeysOnly().reveal().width(560.dp).background(look.background, RoundedCornerShape(26.dp)).glass(26.dp, strong = true).padding(22.dp),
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
        modifier.fillMaxWidth().pressable(shape, focusScale = 1.02f, onClick = onClick).clip(shape).padding(horizontal = 14.dp, vertical = 12.dp),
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
        MenuRow(Icons.Rounded.PlaylistPlay, "Lire ensuite", Modifier.autoFocus()) { then { Hub.playNext(track) } }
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
                item { MenuRow(Icons.Rounded.Add, "Nouvelle playlist", Modifier.autoFocus()) { save(name) { Hub.api.createPlaylist(name, listOf(track)) } } }
                itemsIndexed(mine) { _, p ->
                    val look = LocalLook.current
                    val shape = RoundedCornerShape(look.corner)
                    Row(
                        Modifier.fillMaxWidth().pressable(shape, focusScale = 1.02f) { save(p.name) { Hub.api.addToPlaylist(p.id, listOf(track)) } }.clip(shape).padding(8.dp),
                        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp),
                    ) {
                        Cover(p.coverUrl ?: p.covers.firstOrNull(), Modifier.size(46.dp), fallback = Icons.Rounded.LibraryMusic)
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

@Composable
fun ExclusivesScreen() {
    val s by load("exclusives") { Hub.api.exclusives() }
    PageLoaded(s) { tracks ->
        if (tracks.isEmpty()) {
            EmptyState("Aucun exclu pour l'instant", "Des titres introuvables ailleurs arriveront ici.")
            return@PageLoaded
        }
        val groups = remember(tracks) { ExclusiveGroups.of(tracks) }
        Column(Modifier.fillMaxSize().padding(start = 20.dp, end = 20.dp, top = 22.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Column(Modifier.weight(1f)) {
                    SonaText("Exclus", 32.sp, FontWeight.Bold, title = true)
                    SonaText("Des titres introuvables ailleurs. Choisis un artiste.", 16.sp, tone = 1, maxLines = 1)
                }
                PlayButtons(tracks, "Exclus", focusFirst = false)
            }
            Grid(groups, { it.key }) { g, m ->
                val count = "${g.tracks.size} exclu${if (g.tracks.size > 1) "s" else ""}"
                CoverCard(g.cover, g.label, if (g.archive) "Archives · $count" else count, { Nav.go(g.route) }, m, size = 140.dp, round = !g.archive)
            }
        }
    }
}

@Composable
fun ExclusiveArtistScreen(route: Route.ExclusiveArtist) {
    val s by load("exclusives") { Hub.api.exclusives() }
    PageLoaded(s) { all ->
        val group = remember(all, route.key) { ExclusiveGroups.find(all, route.key) }
        if (group == null) {
            EmptyState("Page indisponible", "Cet artiste n'a pas d'exclu (ou plus).")
            return@PageLoaded
        }
        val tracks = group.tracks
        PageList {
            item(key = "head") {
                PageHeader(group.label, "${tracks.size} titre${if (tracks.size > 1) "s" else ""}", group.cover, "Exclus", round = true, fallback = Icons.Rounded.Person) {
                    PlayButtons(tracks, group.label)
                }
                Spacer(Modifier.height(16.dp))
            }
            trackRows(tracks, group.label, showCover = true)
            shelf("releases", "Sorties", group.releases, { it.title }) { r, m ->
                CoverCard(r.cover, r.title, r.year, { Nav.go(r) }, m, size = 140.dp)
            }
        }
    }
}

/** Page d'un artiste à identités (« FEMTO », archives) : une identité à la fois, ses sorties, puis ses titres. */
@Composable
fun ArchiveScreen(route: Route.ArtistPage, personas: List<String>) {
    val s by load("archive:${route.source}:${route.id}") { Hub.api.archive(route.source, route.id) }
    PageLoaded(s) { archive ->
        val names = archive.personas.ifEmpty { personas }
        var persona by androidx.compose.runtime.saveable.rememberSaveable { mutableStateOf(names.firstOrNull().orEmpty()) }
        val releases = archive.releases.filter { it.persona == persona }
        val tracks = releases.flatMap { it.tracks }
        val name = "$ARCHIVE_NAME · $persona"
        PageList {
            item(key = "head") {
                PageHeader(ARCHIVE_NAME, archive.releases.sumOf { it.tracks.size }.let { "Archives · $it titre${if (it > 1) "s" else ""}" }, releases.firstOrNull()?.coverUrl ?: route.picture, "Exclus", round = true, fallback = Icons.Rounded.Person) {
                    if (tracks.isNotEmpty()) PlayButtons(tracks, name)
                    KeepButton("artist", route.source, route.id)
                }
                Spacer(Modifier.height(12.dp))
            }
            item(key = "personas") {
                HorizontalShelf(names, key = { it }) { _, n -> Chip(n, n == persona, { persona = n }, Modifier.focusKey("persona:$n")) }
            }
            fun kind(id: String, title: String, list: List<ArchiveRelease>) =
                shelf("$id:$persona", title, list, { it.album }) { r, m ->
                    CoverCard(r.coverUrl, r.album, r.year, { Nav.go(Route.ExclusiveRelease(r.album, r.persona, r.year, r.coverUrl, r.tracks)) }, m, size = 140.dp)
                }
            kind("albums", "Albums", releases.filter { it.kind != "ep" && it.kind != "single" })
            kind("eps", "EP", releases.filter { it.kind == "ep" })
            kind("singles", "Singles", releases.filter { it.kind == "single" })
            if (tracks.isNotEmpty()) item(key = "h:all") { SectionHeader("Tous les titres") }
            else item(key = "none") { SonaText("Aucune sortie de $persona pour l'instant.", 16.sp, tone = 1) }
            trackRows(tracks, name, showCover = true)
        }
    }
}

// ── Clip ─────────────────────────────────────────────────────────────────────

/**
 * Le clip en plein écran. OK : pause ; gauche / droite : ±10 s ; Retour : la musique reprend où elle en était.
 */
@Composable
fun ClipScreen(track: Track, onClose: () -> Unit) {
    val clip = remember(track.key) { ClipPlayer(track) }
    val phase by clip.phase.collectAsState()
    val playing by clip.playing.collectAsState()
    val buffering by clip.buffering.collectAsState()
    val aspect by clip.aspect.collectAsState()
    val ended by clip.ended.collectAsState()
    var presses by remember { mutableIntStateOf(0) }
    var controls by remember { mutableStateOf(true) }
    var slow by remember { mutableStateOf(false) }
    val lifecycle = LocalLifecycleOwner.current.lifecycle

    DisposableEffect(clip) {
        val resume = Hub.playing.value || Hub.buffering.value
        Hub.pause()
        Hub.clipPlayer = clip
        // L'app passe derrière : le clip se met en pause.
        val observer = LifecycleEventObserver { _, event -> if (event == Lifecycle.Event.ON_STOP) clip.player.pause() }
        lifecycle.addObserver(observer)
        onDispose {
            lifecycle.removeObserver(observer)
            Hub.clipPlayer = null
            clip.release()
            if (resume) Hub.resume()
        }
    }
    LaunchedEffect(presses, playing) {
        controls = true
        if (playing) {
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

    Box(Modifier.fillMaxSize().background(Color.Black), Alignment.Center) {
        AndroidView(
            factory = { SurfaceView(it).also { view -> view.keepScreenOn = true; clip.player.setVideoSurfaceView(view) } },
            modifier = Modifier.aspectRatio(aspect, matchHeightConstraintsFirst = aspect < 16f / 9f),
        )
        if (phase != ClipPlayer.Phase.Showing) Box(Modifier.fillMaxSize().background(Color.Black))
        when {
            phase == ClipPlayer.Phase.Failed -> Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(16.dp)) {
                SonaText("Le clip ne se lance pas pour l'instant.", 20.sp, FontWeight.SemiBold)
                Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    PillButton("Réessayer", { clip.retry() }, Modifier.autoFocus())
                    PillButton("Fermer", onClose, primary = false)
                }
            }
            phase == ClipPlayer.Phase.Loading || (buffering && playing.not()) -> Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(14.dp)) {
                CircularProgressIndicator(Modifier.size(44.dp), color = Color.White, strokeWidth = 4.dp)
                if (slow) SonaText("Le clip se prépare, encore un instant…", 16.sp, tone = 1)
            }
        }
        // Toute la surface reçoit la télécommande tant qu'il n'y a pas de bouton à l'écran.
        if (phase != ClipPlayer.Phase.Failed) {
            Box(
                Modifier.fillMaxSize().autoFocus().onPreviewKeyEvent { e ->
                    if (e.type != KeyEventType.KeyDown) return@onPreviewKeyEvent false
                    when (e.key) {
                        Key.DirectionCenter, Key.Enter, Key.NumPadEnter -> { presses++; clip.toggle(); true }
                        Key.DirectionLeft -> { presses++; clip.seekBy(-10_000); true }
                        Key.DirectionRight -> { presses++; clip.seekBy(10_000); true }
                        Key.DirectionUp, Key.DirectionDown -> { presses++; true }
                        else -> false
                    }
                }.focusable(),
            )
        }
        AnimatedVisibility(controls && phase == ClipPlayer.Phase.Showing, Modifier.align(Alignment.BottomCenter), enter = fadeIn(tween(200)), exit = fadeOut(tween(500))) {
            ClipBar(track, clip, playing)
        }
    }
}

@Composable
private fun ClipBar(track: Track, clip: ClipPlayer, playing: Boolean) {
    val position by clip.positionMs.collectAsState()
    val duration by clip.durationMs.collectAsState()
    val done = if (duration > 0) (position.toFloat() / duration).coerceIn(0f, 1f) else 0f
    Column(
        Modifier.fillMaxWidth().background(Brush.verticalGradient(listOf(Color.Transparent, Color.Black.copy(alpha = 0.85f)))).padding(start = 48.dp, end = 48.dp, top = 60.dp, bottom = 30.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
            if (!playing) {
                Box(Modifier.size(40.dp).clip(CircleShape).background(Color.White), Alignment.Center) { Icon(Icons.Filled.PlayArrow, "En pause", tint = Color.Black) }
            }
            Column {
                SonaText(track.title, 24.sp, FontWeight.Bold, maxLines = 1, color = Color.White)
                SonaText(track.artistLine, 16.sp, maxLines = 1, color = Color.White.copy(alpha = 0.7f))
            }
        }
        Box(Modifier.fillMaxWidth().height(6.dp).clip(RoundedCornerShape(50)).background(Color.White.copy(alpha = 0.25f))) {
            Box(Modifier.fillMaxWidth(done).height(6.dp).background(Color.White))
        }
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
            SonaText(formatTime(position), 14.sp, color = Color.White.copy(alpha = 0.7f))
            SonaText("OK : pause   ◀ ▶ : ±10 s   Retour : la musique reprend", 13.sp, color = Color.White.copy(alpha = 0.5f))
            SonaText(formatTime(duration), 14.sp, color = Color.White.copy(alpha = 0.7f))
        }
    }
}
