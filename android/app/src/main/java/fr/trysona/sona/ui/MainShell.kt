@file:OptIn(androidx.compose.animation.ExperimentalSharedTransitionApi::class)

package fr.trysona.sona.ui

import androidx.compose.animation.AnimatedVisibilityScope
import androidx.compose.animation.ExperimentalSharedTransitionApi
import androidx.compose.animation.SharedTransitionLayout
import androidx.compose.animation.SharedTransitionScope
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.layout.ContentScale
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.size
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.sp
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.rounded.GridView
import androidx.compose.material.icons.rounded.Home
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.Sensors
import androidx.compose.material3.Icon
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.unit.dp
import fr.trysona.sona.net.SonaApi
import fr.trysona.sona.net.sonadumpInfo
import fr.trysona.sona.net.mixes
import fr.trysona.sona.net.openShare
import fr.trysona.sona.player.PlayerManager
import kotlinx.coroutines.launch

enum class AppTab(val title: String, val icon: ImageVector) {
    Home("Accueil", Icons.Rounded.Home),
    New("Nouveautés", Icons.Rounded.GridView),
    Radio("Radio", Icons.Rounded.Sensors),
    Library("Bibliothèque", Icons.Rounded.LibraryMusic),
    Search("Recherche", Icons.Rounded.Search),
}

sealed interface Dest {
    data class UserPlaylist(val id: Int) : Dest
    data class Friend(val id: Int) : Dest
    data object Settings : Dest
    data object Party : Dest
    data class Page(val name: String) : Dest
    data class Album(val source: String, val id: String, val playlist: Boolean) : Dest
    data class Artist(val source: String, val id: String) : Dest
    data class ExclusiveArtist(val key: String) : Dest
    data class ExclusiveAlbum(val release: fr.trysona.sona.net.ExclusiveRelease) : Dest
}

/** La page d'un épinglé. */
internal fun fr.trysona.sona.player.Pin.dest(): Dest? = place.let { p ->
    when (p.firstOrNull()) {
        "playlist" -> Dest.UserPlaylist(p[1].toInt())
        "dplaylist" -> Dest.Album(p[1], p[2], true)
        "album" -> Dest.Album(p[1], p[2], false)
        "artist" -> if (p[1] == "exclusive") Dest.ExclusiveArtist("exclusive:${p[2]}") else Dest.Artist(p[1], p[2])
        else -> null
    }
}

/** Coquille de l'appli : cinq onglets (une pile de navigation chacun), mini-lecteur au-dessus de la barre, lecteur plein écran. */
@Composable
fun MainShell(startOnLibrary: Boolean = false) {
    var tab by rememberSaveable { mutableStateOf(if (startOnLibrary) AppTab.Library else AppTab.Home) }
    val stacks = remember { AppTab.entries.associateWith { mutableStateListOf<Dest>() } }
    var showPlayer by rememberSaveable { mutableStateOf(false) }
    var showCar by rememberSaveable { mutableStateOf(false) }
    var showAccount by rememberSaveable { mutableStateOf(false) }
    var clip by remember { mutableStateOf<fr.trysona.sona.net.Track?>(null) }
    // « Lancé depuis ton PC », « Salon ne répond pas » : dit où qu'on soit dans l'appli.
    val notice by fr.trysona.sona.connect.ConnectManager.message.collectAsStateCompat()
    androidx.compose.runtime.LaunchedEffect(notice) { notice?.let { PlayerManager.say(it); fr.trysona.sona.connect.ConnectManager.message.value = null } }
    androidx.compose.runtime.LaunchedEffect(Unit) { fr.trysona.sona.player.Pins.sync() }
    val player by PlayerManager.state.collectAsStateCompat()
    val stack = stacks.getValue(tab)
    val nav = Nav(
        album = { s, i -> stack += Dest.Album(s, i, false) },
        playlist = { s, i -> stack += Dest.Album(s, i, true) },
        // Un artiste qui n'existe que dans les exclus a sa page à lui.
        artist = { s, i -> stack += if (s == "exclusive") Dest.ExclusiveArtist("exclusive:$i") else Dest.Artist(s, i) },
        exclusive = { stack += Dest.ExclusiveArtist(it) },
        release = { stack += Dest.ExclusiveAlbum(it) },
        userPlaylist = { stack += Dest.UserPlaylist(it) },
        friend = { stack += Dest.Friend(it) },
        settings = { stack += Dest.Settings },
        party = { stack += Dest.Party },
        open = { if (it == "car") showCar = true else stack += Dest.Page(it) },
        back = { if (stack.isNotEmpty()) stack.removeLast() },
    )
    // Depuis le lecteur : la fiche s'ouvre dans l'onglet actif, le lecteur se range.
    // Liens encre://… (notifications, widget, raccourcis) : mêmes destinations que sur iOS.
    val link by fr.trysona.sona.system.DeepLinks.pending.collectAsStateCompat()
    androidx.compose.runtime.LaunchedEffect(link) {
        val uri = link ?: return@LaunchedEffect
        fr.trysona.sona.system.DeepLinks.pending.value = null
        showPlayer = false
        stack.clear()
        when (uri.host) {
            "recap" -> nav.open("recap|${if (uri.getQueryParameter("period") == "week") "week" else "month"}|-1")
            "album" -> { val s = uri.getQueryParameter("source"); val i = uri.getQueryParameter("id"); if (s != null && i != null) { tab = AppTab.Home; stacks.getValue(AppTab.Home) += Dest.Album(s, i, false) } }
            "party" -> { uri.getQueryParameter("code")?.let { fr.trysona.sona.party.PartyManager.join(it) }; nav.party() }
            "car" -> { nav.open("car"); if (uri.getQueryParameter("play") == "1") { startCarMusic() } }
            "search" -> tab = AppTab.Search
            "library" -> tab = AppTab.Library
            "pin" -> fr.trysona.sona.player.Pins.shown().firstOrNull { it.key == uri.getQueryParameter("id") }?.dest()?.let { d ->
                tab = AppTab.Library; stacks.getValue(AppTab.Library).apply { clear(); add(d) }
            }
            "exclusives" -> nav.open("exclusives")
            "shazam" -> nav.open("recognize")
            "devices" -> nav.open("devices")
            "share" -> uri.getQueryParameter("token")?.let { t -> runCatching { with(SonaApi) { openShare(t) } }.getOrNull()?.let { c -> PlayerManager.play(c.tracks, 0, c.title); showPlayer = true } }
            "player" -> if (PlayerManager.state.value.current != null) showPlayer = true
        }
    }
    LoginRequestDialog()
    PartyInviteBanner { showPlayer = false; if (stacks.getValue(tab).lastOrNull() != Dest.Party) nav.party() }
    val loginAsk by fr.trysona.sona.connect.ConnectManager.loginRequest.collectAsStateCompat()
    val newsScope = rememberCoroutineScope()
    AnnouncementSheet(busy = showPlayer || loginAsk != null || stack.isNotEmpty()) { news ->
        fun show(to: AppTab, page: String? = null) { stacks.getValue(to).clear(); tab = to; page?.let { stacks.getValue(to) += Dest.Page(it) } }
        when {
            // Le Sonadump s'il est prêt, sinon les stats.
            news.style == "sonadump" -> newsScope.launch {
                val info = runCatching { with(SonaApi) { sonadumpInfo() } }.getOrNull()
                show(AppTab.Home, info?.takeIf { it.available }?.let { "recap|year|${it.offset}" } ?: "stats")
            }
            news.link == "#/stats" -> show(AppTab.Home, "stats")
            news.link == "#/friends" -> show(AppTab.Home, "friends")
            news.link == "#/library" -> show(AppTab.Library)
            news.link == "#/exclusives" -> show(AppTab.Home, "exclusives")
            news.link == "#/settings" -> nav.settings()
        }
    }
    BackHandler(showCar) { showCar = false }
    BackHandler(showPlayer && !showCar) { showPlayer = false }
    BackHandler(!showPlayer && !showCar && stack.isNotEmpty()) { stack.removeLast() }

    val mode = currentThemeMode()
    val bg = when (mode) { ThemeMode.Gta -> Brush.verticalGradient(listOf(GtaColor.night, Color(0xFF3B0A5E), GtaColor.night)); ThemeMode.Archive -> Brush.verticalGradient(listOf(ArchiveColor.canvas, ArchiveColor.canvas)); else -> Brush.verticalGradient(listOf(Color.Black, Color.Black)) }
    androidx.compose.runtime.CompositionLocalProvider(LocalThemeMode provides mode, androidx.compose.material3.LocalTextStyle provides (if (mode == ThemeMode.Archive) androidx.compose.material3.LocalTextStyle.current.copy(fontFamily = androidx.compose.ui.text.font.FontFamily.Monospace) else androidx.compose.material3.LocalTextStyle.current)) {
    SharedTransitionLayout {
    CompositionLocalProvider(LocalSharedScope provides this, LocalOpenAccount provides { showAccount = true }, LocalOpenClip provides { clip = it }) {
    Box(Modifier.fillMaxSize().background(bg)) {
        // Rien ne s'anime sous le lecteur, le mode voiture ou un clip.
        CompositionLocalProvider(LocalArtPaused provides (showPlayer || showCar || clip != null)) {
        Scaffold(
            containerColor = Color.Transparent,
            bottomBar = { Dock(mode, tab, player.current != null, !showPlayer, { if (tab == it) stacks.getValue(it).clear() else tab = it }) { showPlayer = true } },
        ) { padding ->
            Box(Modifier.fillMaxSize().padding(bottom = padding.calculateBottomPadding())) {
                androidx.compose.animation.AnimatedContent(
                    tab to stack.lastOrNull(), label = "page",
                    transitionSpec = {
                        // Une fiche ouverte ou refermée grandit depuis sa vignette : un simple fondu autour.
                        if (targetState.second?.zoomKey() != null || initialState.second?.zoomKey() != null) fadeIn(tween(280)) togetherWith fadeOut(tween(280))
                        else (fadeIn(tween(220, delayMillis = 40)) + slideInVertically(Motion.smooth()) { it / 30 }) togetherWith fadeOut(tween(90))
                    },
                ) { (shown, d) ->
                CompositionLocalProvider(LocalPageScope provides this) {
                val key = d?.zoomKey()
                // Les affiches (artiste, album) montent sous la barre d'état.
                val top = if (d is Dest.Artist || d is Dest.Album || d is Dest.ExclusiveArtist || d is Dest.ExclusiveAlbum || d == null || d is Dest.Page && d.name.startsWith("mix|")) 0.dp else padding.calculateTopPadding()
                Box((if (key != null) Modifier.fillMaxSize().zoom(key, 20.dp).background(Color.Black) else Modifier.fillMaxSize()).padding(top = top).consumeWindowInsets(PaddingValues(top = top))) {
                when (d) {
                    is Dest.Album -> AlbumScreen(d.source, d.id, d.playlist, nav)
                    is Dest.Artist -> ArtistScreen(d.source, d.id, nav)
                    is Dest.ExclusiveArtist -> ExclusiveArtistScreen(d.key, nav)
                    is Dest.ExclusiveAlbum -> ExclusiveAlbumScreen(d.release, nav)
                    is Dest.UserPlaylist -> UserPlaylistScreen(d.id, nav)
                    is Dest.Friend -> FriendScreen(d.id, nav)
                    Dest.Settings -> SettingsScreen(nav)
                    Dest.Party -> PartyScreen(nav)
                    is Dest.Page -> when (d.name) {
                        "exclusives" -> ExclusivesScreen(nav); "shares" -> SharesScreen(nav); "public" -> PublicLinkScreen(nav)
                        "recognize" -> RecognizeScreen(nav); "admin-streaming" -> AdminScreen(nav)
                        "devices" -> DevicesScreen(nav)
                        "wake" -> WakeScreen(nav)
                        "discover" -> DiscoverScreen(nav)
                        "moments" -> MomentsScreen(nav); "map" -> MapScreen(nav)
                        "downloads" -> Column { PageTitleBar("Téléchargés", nav); DownloadsList(nav) }
                        "friends" -> FriendsScreen(nav); "stats" -> StatsScreen(nav); "recents" -> RecentsScreen(nav)
                        else -> d.name.split("|").let { p -> when (p[0]) {
                            "mix" -> MixScreen(p[1], nav)
                            "genre" -> fr.trysona.sona.player.DiscoverCatalog.genre(p[1])?.let { g -> Column { PageTitleBar(g.title, nav); GenreScreen(g, nav) } }
                            "list" -> LibraryListScreen(p[1], nav)
                            "smart" -> SmartScreen(p[1], p.getOrElse(2) { "Playlist" }, nav)
                            "import" -> ImportReportScreen(p[1].toInt(), nav)
                            "recap" -> RecapScreen(p[1], p[2].toInt(), nav)
                            else -> EmptyState("Bientôt")
                        } }
                    }
                    null -> when (shown) {
                        AppTab.Home -> HomeScreen(nav)
                        AppTab.Library -> LibraryScreen(nav)
                        AppTab.Search -> SearchScreen(nav)
                        AppTab.New -> NewScreen(nav)
                        AppTab.Radio -> RadioScreen(nav)
                    }
                }
                }
                }
                }
            }
        }
        }
        if (showAccount) AccountSheet(nav) { showAccount = false }
        // Le lecteur grandit depuis le mini-lecteur (transition zoom d'iOS) et y retourne.
        AnimatedVisibility(showPlayer && player.current != null, enter = fadeIn(tween(180)), exit = fadeOut(tween(260, delayMillis = 60))) {
            Box(playerBounds(this)) {
            FullPlayer(
                onClose = { showPlayer = false },
                onOpenArtist = { t -> nav.artist(t) },
                onOpenAlbum = { t -> nav.album(t) },
                onOpenMoments = { nav.open("moments") },
                onOpenDevices = { nav.open("devices") },
                onOpenCar = { nav.open("car") },
            )
            }
        }
        // Par-dessus tout : en roulant, ni onglets ni mini-lecteur.
        AnimatedVisibility(showCar, enter = fadeIn(tween(220)), exit = fadeOut(tween(220))) { CarScreen { showCar = false } }
        AnimatedVisibility(clip != null, enter = fadeIn(tween(220)), exit = fadeOut(tween(220))) { val shown = remember { clip }; if (shown != null) ClipScreen(shown) { clip = null } }
    }
    }
    }
    }
}

@Composable
fun PageTitleBar(title: String, nav: Nav) = BackHeader(title, nav.back)

/** Vignette et fiche partagent cette clé : la première grandit jusqu'à devenir la seconde. */
internal fun Dest.zoomKey(): String? = when (this) {
    is Dest.Album -> "${if (playlist) "playlist" else "album"}:$source:$id"
    is Dest.Artist -> "artist:$source:$id"
    is Dest.UserPlaylist -> "mine:$id"
    is Dest.Page -> name.takeIf { it.startsWith("mix|") }?.replace('|', ':')
    is Dest.ExclusiveArtist -> "exclu:$key"
    is Dest.ExclusiveAlbum -> "release:${release.artist}:${release.title}"
    else -> null
}

/** Les bornes communes au mini-lecteur et au lecteur plein écran. */
@Composable
private fun SharedTransitionScope.playerBounds(visibility: AnimatedVisibilityScope): Modifier = Modifier.sharedBounds(
    rememberSharedContentState("player"), visibility,
    boundsTransform = { _, _ -> Motion.smooth() },
    resizeMode = SharedTransitionScope.ResizeMode.ScaleToBounds(ContentScale.Crop, Alignment.TopCenter),
    clipInOverlayDuringTransition = OverlayClip(RoundedCornerShape(32.dp)),
)

/** Bas d'écran façon Cider : la carte du mini-lecteur, puis une pilule d'icônes où seul l'onglet actif montre son nom. */
@Composable
private fun Dock(mode: ThemeMode, tab: AppTab, hasTrack: Boolean, miniVisible: Boolean, select: (AppTab) -> Unit, openPlayer: () -> Unit) {
    val remote = rememberRemote()
    val shared = LocalSharedScope.current ?: return
    val player by PlayerManager.state.collectAsStateCompat()
    val tint = Tint(rememberCoverColor(player.current?.coverUrl))
    Column(Modifier.fillMaxWidth().navigationBarsPadding().padding(horizontal = 14.dp).padding(top = 6.dp, bottom = 8.dp), Arrangement.spacedBy(10.dp), Alignment.CenterHorizontally) {
        if (remote != null) RemoteMiniPlayer(remote)
        else if (hasTrack) AnimatedVisibility(miniVisible, Modifier.fillMaxWidth().height(68.dp), enter = fadeIn(), exit = fadeOut()) {
            MiniPlayer(with(shared) { playerBounds(this@AnimatedVisibility) }, openPlayer)
        }
        Row(Modifier.background(Color(0xFF1E1E22), CircleShape).padding(6.dp), Arrangement.spacedBy(2.dp), Alignment.CenterVertically) {
            AppTab.entries.forEach { t ->
                val on = t == tab
                val color by animateColorAsState(if (on) (if (mode == ThemeMode.Gta || mode == ThemeMode.Archive) mode.accent() else Color.White) else Tone.secondary, label = "tab")
                val back by animateColorAsState(if (on) (if (hasTrack) tint.container else Tone.surfaceStrong) else Color.Transparent, label = "tabBack")
                Row(
                    Modifier.height(48.dp).semantics { selected = on }.pressable(scale = 0.9f) { select(t) }.clip(CircleShape).background(back)
                        .animateContentSize(Motion.snappy()).padding(horizontal = if (on) 18.dp else 14.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(t.icon, if (on) null else t.title, Modifier.size(24.dp), tint = color)
                    if (on) Text(t.title, style = Typo.rowSubtitle, fontWeight = androidx.compose.ui.text.font.FontWeight.SemiBold, color = color, maxLines = 1, modifier = Modifier.padding(start = 8.dp))
                }
            }
        }
    }
}
