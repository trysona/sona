package fr.sona.tv

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Intent
import android.speech.RecognizerIntent
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Cast
import androidx.compose.material.icons.filled.Devices
import androidx.compose.material.icons.filled.Home
import androidx.compose.material.icons.filled.LibraryMusic
import androidx.compose.material.icons.filled.Mic
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.Shuffle
import androidx.compose.material3.Icon
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.util.Calendar
import androidx.compose.animation.animateContentSize
import androidx.compose.material.icons.rounded.Devices
import androidx.compose.material.icons.rounded.FastForward
import androidx.compose.material.icons.rounded.Layers
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.PlayCircle
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.ui.graphics.lerp

@Composable
fun Root() {
    val loggedIn by Hub.loggedIn.collectAsState()
    LookBackground { if (loggedIn) Shell() else LoginScreen() }
}

private data class NavItem(val label: String, val icon: ImageVector, val route: Route)

private val navItems = listOf(
    NavItem("Écouter", Icons.Rounded.PlayCircle, Route.Home),
    NavItem("Bibliothèque", Icons.Rounded.Layers, Route.Library),
    NavItem("Rechercher", Icons.Rounded.Search, Route.Search),
    NavItem("Appareils", Icons.Rounded.Devices, Route.Devices),
    NavItem("Réglages", Icons.Rounded.Settings, Route.Settings),
)

@Composable
fun Shell() {
    val stack by Nav.stack.collectAsState()
    val playerOpen by Nav.playerOpen.collectAsState()
    val route = stack.last()
    val snackbar = remember { SnackbarHostState() }
    val message by Hub.message.collectAsState()
    LaunchedEffect(message) {
        message?.let {
            snackbar.showSnackbar(it)
            Hub.message.value = null
        }
    }
    // Retour : ferme le lecteur, puis remonte d'une fiche ; à la racine, la télécommande quitte l'appli.
    BackHandler(enabled = playerOpen || stack.size > 1) { Nav.back() }
    Box(Modifier.fillMaxSize()) {
        // Marges de sécurité : certaines TV rognent les bords de l'image (surbalayage).
        // Le lecteur plein écran passe par-dessus : la télécommande ne doit pas s'échapper vers l'écran caché dessous.
        // Comme sur le téléphone : le contenu, puis le mini-lecteur et la barre d'onglets en bas.
        Column(
            Modifier.fillMaxSize().focusProperties { canFocus = !playerOpen }.padding(start = 28.dp, end = 28.dp, top = 16.dp, bottom = 18.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Box(Modifier.weight(1f).fillMaxWidth()) {
                AnimatedContent(
                    targetState = route,
                    transitionSpec = { fadeIn(tween(240)) togetherWith fadeOut(tween(120)) },
                    label = "route",
                ) { r -> RouteContent(r) }
            }
            MiniPlayer(Modifier.padding(top = 6.dp).width(560.dp))
            TabBar(stack.first(), Modifier.padding(top = 8.dp))
        }
        AnimatedVisibility(
            visible = playerOpen,
            enter = slideInVertically(tween(380)) { it } + fadeIn(tween(380)),
            exit = slideOutVertically(tween(300)) { it } + fadeOut(tween(300)),
        ) { PlayerScreen() }
        SnackbarHost(snackbar, Modifier.align(Alignment.BottomCenter).padding(bottom = 160.dp))
    }
}

@Composable
private fun RouteContent(route: Route) {
    when (route) {
        Route.Home -> HomeScreen()
        Route.Search -> SearchScreen()
        Route.Library -> LibraryScreen()
        Route.Devices -> DevicesScreen()
        Route.Settings -> SettingsScreen()
        is Route.AlbumPage -> AlbumPageScreen(route)
        is Route.PlaylistPage -> PlaylistPageScreen(route)
        is Route.ArtistPage -> ArtistPageScreen(route)
        is Route.MixPage -> CollectionPage(route.mix.title, route.mix.subtitle, route.mix.covers.firstOrNull(), route.mix.tracks, "Mix")
    }
}

/**
 * La barre de l'app Android (`Dock`, branche feat/android-native) : une pilule pleine, sombre, d'icônes où seul
 * l'onglet actif montre son nom. À la télécommande, l'onglet sur lequel on est posé montre aussi le sien.
 */
@Composable
private fun TabBar(root: Route, modifier: Modifier = Modifier) {
    val look = LocalLook.current
    val pill = RoundedCornerShape(50)
    val cover by Hub.coverColor.collectAsState()
    Row(
        modifier.background(Color(0xFF1E1E22), pill).padding(6.dp),
        horizontalArrangement = Arrangement.spacedBy(2.dp), verticalAlignment = Alignment.CenterVertically,
    ) {
        navItems.forEachIndexed { i, item ->
            val selected = item.route == root
            var focused by remember { mutableStateOf(false) }
            val named = selected || focused
            val tint = if (!selected) look.secondary else if (look.id == ThemeId.Sona) Color.White else look.accent
            val back = if (!selected) Color.Transparent else if (cover != null) coverTint(cover) else Color.White.copy(alpha = 0.12f)
            Row(
                Modifier
                    .then(if (i == 0) Modifier.autoFocus() else Modifier)
                    .onFocusChanged { focused = it.isFocused }
                    .pressable(pill, focusScale = 1.08f) { Nav.tab(item.route) }
                    .height(48.dp)
                    .clip(pill)
                    .background(back)
                    .animateContentSize()
                    .padding(horizontal = if (named) 18.dp else 14.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(item.icon, if (named) null else item.label, tint = tint, modifier = Modifier.size(24.dp))
                if (named) SonaText(item.label, 15.sp, FontWeight.SemiBold, color = tint, maxLines = 1, modifier = Modifier.padding(start = 8.dp))
            }
        }
    }
}

/** Fond de carte tiré de la pochette, en sourdine (le `Tint.container` de l'app Android). */
private fun coverTint(cover: Int?): Color = lerp(cover?.let { Color(it) } ?: Color(0xFF202020), Color(0xFF1C1C1E), 0.55f)

// ── Mini-lecteur ─────────────────────────────────────────────────────────────────────────

/** Le mini-lecteur de l'app Android : carte teintée par la pochette (OK ouvre le lecteur), lecture et suivant à côté. */
@Composable
fun MiniPlayer(modifier: Modifier = Modifier) {
    val queue by Hub.queue.collectAsState()
    val index by Hub.index.collectAsState()
    val position by Hub.positionMs.collectAsState()
    val duration by Hub.durationMs.collectAsState()
    val playing by Hub.playing.collectAsState()
    val cover by Hub.coverColor.collectAsState()
    val track = queue.getOrNull(index) ?: return
    val card = RoundedCornerShape(30.dp)
    Row(
        modifier.height(66.dp).background(coverTint(cover), card).padding(start = 6.dp, end = 10.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Row(
            Modifier.weight(1f).pressable(RoundedCornerShape(26.dp), focusScale = 1.01f) { Nav.openPlayer() }.padding(6.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Cover(track.coverUrl, Modifier.size(46.dp), round = true)
            Column(Modifier.weight(1f)) {
                SonaText(track.title, 15.sp, FontWeight.Medium, color = Color.White, maxLines = 1)
                SonaText(track.artist, 13.sp, color = Color.White.copy(alpha = 0.65f), maxLines = 1)
                val frac = if (duration > 0) (position.toFloat() / duration).coerceIn(0f, 1f) else 0f
                Box(Modifier.padding(top = 4.dp).fillMaxWidth().height(3.dp).clip(RoundedCornerShape(50)).background(Color.White.copy(alpha = 0.22f))) {
                    Box(Modifier.fillMaxWidth(frac).fillMaxHeight().clip(RoundedCornerShape(50)).background(Color.White))
                }
            }
        }
        val button = RoundedCornerShape(16.dp)
        Box(
            Modifier.pressable(button) { Hub.toggle() }.size(48.dp).clip(button).background(Color.White),
            Alignment.Center,
        ) { Icon(if (playing) Icons.Rounded.Pause else Icons.Rounded.PlayArrow, "Lecture/pause", tint = Color.Black, modifier = Modifier.size(28.dp)) }
        Box(Modifier.pressable(CircleShape) { Hub.next() }.size(44.dp), Alignment.Center) {
            Icon(Icons.Rounded.FastForward, "Suivant", tint = Color.White, modifier = Modifier.size(28.dp))
        }
    }
}

// ── Accueil ──────────────────────────────────────────────────────────────────────────────

private fun greeting(): String {
    val h = Calendar.getInstance().get(Calendar.HOUR_OF_DAY)
    return if (h in 5..17) "Bonjour" else "Bonsoir"
}

@Composable
fun HomeScreen() {
    val mixes by load("mixes") { Hub.api.mixes() }
    val radios by load("radios") { Hub.api.radios() }
    val recent by load("recent") { Hub.api.history(20) }
    val session by Hub.session.collectAsState()
    val me = Hub.settings.deviceId
    val update by Updater.state.collectAsState()
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(horizontal = 8.dp, vertical = 12.dp)) {
        item { PageTitle(greeting(), "Ta musique, en clair.", Modifier.reveal(0)) }

        (update as? UpdateState.Ready)?.let { u ->
            item {
                Row(
                    Modifier.padding(top = 14.dp).fillMaxWidth().glass().padding(16.dp),
                    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(18.dp),
                ) {
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                        SonaText("Sona ${u.versionName} est prête", 21.sp, FontWeight.Bold)
                        SonaText("L'application se ferme le temps de l'installation.", 16.sp, tone = 1)
                    }
                    PillButton("Installer", { Updater.install() })
                }
            }
        }

        val s = session
        if (s != null && s.deviceId != me && s.track != null) {
            item {
                Row(
                    Modifier.padding(top = 14.dp).fillMaxWidth().glass().reveal(1).padding(16.dp),
                    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(18.dp),
                ) {
                    Cover(s.track.coverUrl, Modifier.size(88.dp))
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                        SonaText("Reprendre sur cette TV", 15.sp, FontWeight.Bold, tone = 3)
                        SonaText(s.track.title, 23.sp, FontWeight.Bold, maxLines = 1)
                        SonaText("${s.track.artist} · sur ${s.deviceName}", 16.sp, tone = 1, maxLines = 1)
                    }
                    PillButton("Écouter ici", { Hub.remote(me, "transfer") }, icon = Icons.Filled.Cast)
                }
            }
        }

        item { SectionHeader("Tes mix") }
        item {
            Loaded(mixes) { list ->
                HorizontalShelf(list, Modifier.reveal(3)) { _, mix ->
                    CoverCard(mix.covers.firstOrNull(), mix.title, mix.subtitle, { Nav.go(Route.MixPage(mix)) }, size = 170.dp)
                }
            }
        }

        item { SectionHeader("Écoutés récemment") }
        item {
            Loaded(recent) { r ->
                val tracks = r.items.map { Track(source = it.source, sourceId = it.sourceId, title = it.title, artist = it.subtitle.orEmpty(), coverUrl = it.coverUrl) }
                if (tracks.isEmpty()) SonaText("Rien pour l'instant : lance un titre pour le retrouver ici.", 16.sp, tone = 2, modifier = Modifier.padding(vertical = 8.dp))
                else HorizontalShelf(tracks, Modifier.reveal(4)) { i, t ->
                    CoverCard(t.coverUrl, t.title, t.artist, { Hub.playQueue(tracks, i, "Écoutés récemment") }, size = 170.dp)
                }
            }
        }

        item { SectionHeader("Radios") }
        item {
            Loaded(radios) { groups ->
                val all = groups.flatMap { it.radios }.take(24)
                HorizontalShelf(all, Modifier.reveal(5)) { _, radio ->
                    val scope = rememberCoroutineScope()
                    CoverCard(radio.pictureUrl, radio.title, "Radio", {
                        scope.launch {
                            runCatching { withContext(Dispatchers.IO) { Hub.api.radioTracks(radio.id) } }
                                .onSuccess { Hub.playQueue(it, 0, "Radio ${radio.title}") }
                                .onFailure { Hub.message.value = it.message ?: "Radio indisponible" }
                        }
                    }, size = 160.dp, round = true)
                }
            }
        }
        item { Spacer(Modifier.height(20.dp)) }
    }
}

// ── Recherche ────────────────────────────────────────────────────────────────────────────

private data class SearchResults(val tracks: List<Track>, val artists: List<Artist>, val albums: List<Album>)

@Composable
fun SearchScreen() {
    val look = LocalLook.current
    var q by remember { mutableStateOf("") }
    var results by remember { mutableStateOf<SearchResults?>(null) }
    var loading by remember { mutableStateOf(false) }
    var fieldFocused by remember { mutableStateOf(false) }
    val keyboard = LocalSoftwareKeyboardController.current
    val scope = rememberCoroutineScope()

    fun run(input: String = q) {
        val text = input.trim()
        if (text.isEmpty() || loading) return
        loading = true
        scope.launch {
            results = withContext(Dispatchers.IO) {
                coroutineScope {
                    val tracks = async { runCatching { Hub.api.search(text) }.getOrElse { Hub.message.value = it.message; emptyList() } }
                    val artists = async { runCatching { Hub.api.searchArtists(text) }.getOrDefault(emptyList()) }
                    val albums = async { runCatching { Hub.api.searchAlbums(text) }.getOrDefault(emptyList()) }
                    SearchResults(tracks.await(), artists.await(), albums.await())
                }
            }
            loading = false
        }
    }

    // Recherche vocale : le micro de la télécommande, via l'assistant de la TV.
    val speech = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { r ->
        val said = r.data?.getStringArrayListExtra(RecognizerIntent.EXTRA_RESULTS)?.firstOrNull()
        if (r.resultCode == Activity.RESULT_OK && !said.isNullOrBlank()) {
            q = said
            run(said)
        }
    }
    fun listen() {
        try {
            speech.launch(
                Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH)
                    .putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
                    .putExtra(RecognizerIntent.EXTRA_PROMPT, "Que veux-tu écouter ?"),
            )
        } catch (_: ActivityNotFoundException) {
            Hub.message.value = "La recherche vocale n'est pas disponible sur cette TV."
        }
    }

    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(horizontal = 8.dp, vertical = 12.dp)) {
        item { PageTitle("Recherche", "Un titre, un artiste, un album — tape avec le clavier de la TV ou dicte avec le micro.", Modifier.reveal(0)) }
        item {
            Row(
                Modifier.padding(vertical = 14.dp).fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                Row(
                    Modifier
                        .weight(1f)
                        .height(60.dp)
                        .glass()
                        .then(if (fieldFocused) Modifier.border(3.dp, look.primary, RoundedCornerShape(look.corner)) else Modifier)
                        .padding(horizontal = 18.dp),
                    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Icon(Icons.Filled.Search, null, tint = look.secondary)
                    Box(Modifier.weight(1f)) {
                        if (q.isEmpty()) SonaText("Rechercher dans Sona — OK pour taper", 20.sp, tone = 2)
                        BasicTextField(
                            value = q, onValueChange = { q = it }, singleLine = true,
                            textStyle = TextStyle(color = look.primary, fontSize = 20.sp, fontFamily = look.font),
                            cursorBrush = SolidColor(look.accent),
                            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                            keyboardActions = KeyboardActions(onSearch = { run() }),
                            modifier = Modifier
                                .fillMaxWidth()
                                .onFocusChanged { fieldFocused = it.isFocused }
                                // OK sur le champ : fait apparaître le clavier de la TV.
                                .onPreviewKeyEvent { e ->
                                    if (e.type == KeyEventType.KeyUp && (e.key == Key.DirectionCenter || e.key == Key.Enter)) {
                                        keyboard?.show()
                                        true
                                    } else false
                                },
                        )
                    }
                }
                PillButton("Voix", { listen() }, icon = Icons.Filled.Mic, primary = false)
                PillButton("Chercher", { run() })
            }
        }
        if (loading) item { Loaded<Unit>(Load.Loading) { } }
        val r = results
        if (r != null && !loading) {
            if (r.tracks.isEmpty() && r.artists.isEmpty() && r.albums.isEmpty()) {
                item { SonaText("Rien trouvé pour « ${q.trim()} ».", 18.sp, tone = 1, modifier = Modifier.padding(top = 20.dp)) }
            }
            if (r.artists.isNotEmpty()) {
                item { SectionHeader("Artistes") }
                item {
                    HorizontalShelf(r.artists) { _, a ->
                        CoverCard(a.pictureUrl, a.name, "Artiste", { Nav.go(Route.ArtistPage(a.source, a.sourceId, a.name, a.pictureUrl)) }, size = 150.dp, round = true)
                    }
                }
            }
            if (r.albums.isNotEmpty()) {
                item { SectionHeader("Albums") }
                item {
                    HorizontalShelf(r.albums) { _, a ->
                        CoverCard(a.coverUrl, a.title, a.artist, { Nav.go(Route.AlbumPage(a.source, a.sourceId, a.title, a.coverUrl)) }, size = 170.dp)
                    }
                }
            }
            if (r.tracks.isNotEmpty()) {
                item { SectionHeader("Titres") }
                itemsIndexed(r.tracks) { i, t ->
                    TrackItem(t, { Hub.playQueue(r.tracks, i, "Recherche : ${q.trim()}") }, current = isCurrent(t))
                }
            }
        }
    }
}

fun isCurrent(t: Track): Boolean {
    val c = Hub.current ?: return false
    return c.source == t.source && c.sourceId == t.sourceId
}

// ── Bibliothèque ─────────────────────────────────────────────────────────────────────────

private enum class LibTab(val label: String) { Titres("Titres"), Albums("Albums"), Artistes("Artistes"), Playlists("Playlists") }

private fun LibraryItem.asTrack() = track ?: Track(
    source = source, sourceId = sourceId, title = title, artist = subtitle.orEmpty(), coverUrl = coverUrl,
)

@Composable
fun LibraryScreen() {
    var tab by remember { mutableStateOf(LibTab.Titres) }
    Column(Modifier.fillMaxSize().padding(horizontal = 8.dp, vertical = 12.dp)) {
        PageTitle("Bibliothèque", modifier = Modifier.reveal(0))
        Row(Modifier.padding(vertical = 10.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            LibTab.entries.forEach { t -> Chip(t.label, t == tab, { tab = t }) }
        }
        Box(Modifier.weight(1f)) {
            when (tab) {
                LibTab.Titres -> {
                    val s by load("lib-track") { Hub.api.library("track") }
                    Loaded(s) { r ->
                        if (r.items.isEmpty()) EmptyState("Aucun titre aimé", "Ajoute des titres à ta bibliothèque depuis l'iPhone ou le site.")
                        else {
                            val tracks = r.items.map { it.asTrack() }
                            LazyColumn(contentPadding = PaddingValues(vertical = 8.dp)) {
                                itemsIndexed(tracks) { i, t -> TrackItem(t, { Hub.playQueue(tracks, i, "Bibliothèque") }, current = isCurrent(t)) }
                            }
                        }
                    }
                }
                LibTab.Albums -> {
                    val s by load("lib-album") { Hub.api.library("album") }
                    Loaded(s) { r ->
                        if (r.items.isEmpty()) EmptyState("Aucun album")
                        else LazyVerticalGrid(GridCells.Adaptive(206.dp), verticalArrangement = Arrangement.spacedBy(8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp), contentPadding = PaddingValues(vertical = 12.dp)) {
                            items(r.items) { a -> CoverCard(a.coverUrl, a.title, a.subtitle, { Nav.go(Route.AlbumPage(a.source, a.sourceId, a.title, a.coverUrl)) }) }
                        }
                    }
                }
                LibTab.Artistes -> {
                    val s by load("lib-artist") { Hub.api.library("artist") }
                    Loaded(s) { r ->
                        if (r.items.isEmpty()) EmptyState("Aucun artiste")
                        else LazyVerticalGrid(GridCells.Adaptive(176.dp), verticalArrangement = Arrangement.spacedBy(8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp), contentPadding = PaddingValues(vertical = 12.dp)) {
                            items(r.items) { a -> CoverCard(a.coverUrl, a.title, null, { Nav.go(Route.ArtistPage(a.source, a.sourceId, a.title, a.coverUrl)) }, size = 150.dp, round = true) }
                        }
                    }
                }
                LibTab.Playlists -> {
                    val s by load("lib-playlists") { Hub.api.playlists() }
                    Loaded(s) { list ->
                        if (list.isEmpty()) EmptyState("Aucune playlist")
                        else LazyVerticalGrid(GridCells.Adaptive(206.dp), verticalArrangement = Arrangement.spacedBy(8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp), contentPadding = PaddingValues(vertical = 12.dp)) {
                            items(list) { p -> CoverCard(p.coverUrl ?: p.covers.firstOrNull(), p.name, "${p.trackCount} titres", { Nav.go(Route.PlaylistPage(p.id, p.name)) }) }
                        }
                    }
                }
            }
        }
    }
}

// ── Fiches : album, playlist, artiste, mix ───────────────────────────────────────────────

@Composable
fun CollectionPage(title: String, sub: String?, cover: String?, tracks: List<Track>, kind: String, round: Boolean = false) {
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(horizontal = 8.dp, vertical = 12.dp)) {
        item {
            Row(Modifier.fillMaxWidth().reveal(0), horizontalArrangement = Arrangement.spacedBy(28.dp), verticalAlignment = Alignment.Bottom) {
                Cover(cover, Modifier.size(230.dp), round)
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    SonaText(kind, 15.sp, FontWeight.Bold, tone = 3, title = true)
                    SonaText(title, 42.sp, FontWeight.ExtraBold, maxLines = 3, title = true)
                    if (!sub.isNullOrBlank()) SonaText(sub, 18.sp, tone = 1, maxLines = 2)
                    Spacer(Modifier.height(10.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                        PillButton("Lecture", { Hub.playQueue(tracks, 0, title) }, Modifier.width(190.dp).autoFocus(), icon = Icons.Filled.PlayArrow)
                        PillButton("Aléatoire", { Hub.playQueue(tracks.shuffled(), 0, title) }, Modifier.width(190.dp), primary = false, icon = Icons.Filled.Shuffle)
                    }
                }
            }
            Spacer(Modifier.height(18.dp))
        }
        itemsIndexed(tracks) { i, t ->
            TrackItem(t, { Hub.playQueue(tracks, i, title) }, number = i + 1, current = isCurrent(t), showCover = false)
        }
        item { Spacer(Modifier.height(20.dp)) }
    }
}

@Composable
fun AlbumPageScreen(route: Route.AlbumPage) {
    val s by load(route) { Hub.api.album(route.source, route.id) }
    Loaded(s) { a ->
        CollectionPage(a.title, listOfNotNull(a.artist, a.year).joinToString(" · "), a.coverUrl ?: route.cover, a.tracks, "Album")
    }
}

@Composable
fun PlaylistPageScreen(route: Route.PlaylistPage) {
    val s by load(route) { Hub.api.playlist(route.id) }
    Loaded(s) { p ->
        CollectionPage(p.name, p.description ?: "${p.trackCount} titres", p.coverUrl ?: p.covers.firstOrNull(), p.entries.map { it.track }, "Playlist")
    }
}

@Composable
fun ArtistPageScreen(route: Route.ArtistPage) {
    val s by load(route) { Hub.api.artistTopTracks(route.source, route.id) }
    Loaded(s) { tracks ->
        CollectionPage(route.name, "Titres populaires", route.picture, tracks, "Artiste", round = true)
    }
}
