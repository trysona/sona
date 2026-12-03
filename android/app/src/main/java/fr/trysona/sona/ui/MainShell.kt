package fr.trysona.sona.ui

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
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
import androidx.compose.material.icons.rounded.BarChart
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.rounded.Layers
import androidx.compose.material.icons.rounded.People
import androidx.compose.material.icons.rounded.PlayCircle
import androidx.compose.material.icons.rounded.Search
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
import fr.trysona.sona.net.mixes
import fr.trysona.sona.net.openShare
import fr.trysona.sona.player.PlayerManager
import kotlinx.coroutines.launch

enum class AppTab(val title: String, val icon: ImageVector) {
    Home("Écouter", Icons.Rounded.PlayCircle),
    Library("Bibliothèque", Icons.Rounded.Layers),
    Friends("Amis", Icons.Rounded.People),
    Stats("Stats", Icons.Rounded.BarChart),
    Search("Rechercher", Icons.Rounded.Search),
}

sealed interface Dest {
    data class UserPlaylist(val id: Int) : Dest
    data class Friend(val id: Int) : Dest
    data object Settings : Dest
    data object Party : Dest
    data class Page(val name: String) : Dest
    data class Album(val source: String, val id: String, val playlist: Boolean) : Dest
    data class Artist(val source: String, val id: String) : Dest
}

/** Coquille de l'appli : cinq onglets (une pile de navigation chacun), mini-lecteur au-dessus de la barre, lecteur plein écran. */
@Composable
fun MainShell(startOnLibrary: Boolean = false) {
    var tab by rememberSaveable { mutableStateOf(if (startOnLibrary) AppTab.Library else AppTab.Home) }
    val stacks = remember { AppTab.entries.associateWith { mutableStateListOf<Dest>() } }
    var showPlayer by rememberSaveable { mutableStateOf(false) }
    val player by PlayerManager.state.collectAsStateCompat()
    val stack = stacks.getValue(tab)
    val nav = Nav(
        album = { s, i -> stack += Dest.Album(s, i, false) },
        playlist = { s, i -> stack += Dest.Album(s, i, true) },
        artist = { s, i -> stack += Dest.Artist(s, i) },
        userPlaylist = { stack += Dest.UserPlaylist(it) },
        friend = { stack += Dest.Friend(it) },
        settings = { stack += Dest.Settings },
        party = { stack += Dest.Party },
        open = { stack += Dest.Page(it) },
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
            "car" -> { nav.open("car"); if (uri.getQueryParameter("play") == "1") { if (PlayerManager.state.value.current != null) PlayerManager.player.play() else runCatching { with(SonaApi) { mixes().firstOrNull()?.tracks } }.getOrNull()?.let { PlayerManager.play(it, 0, "Mode voiture") } } }
            "shazam" -> nav.open("recognize")
            "devices" -> nav.open("devices")
            "share" -> uri.getQueryParameter("token")?.let { t -> runCatching { with(SonaApi) { openShare(t) } }.getOrNull()?.let { c -> PlayerManager.play(c.tracks, 0, c.title); showPlayer = true } }
            "player" -> if (PlayerManager.state.value.current != null) showPlayer = true
        }
    }
    LoginRequestDialog()
    BackHandler(showPlayer) { showPlayer = false }
    BackHandler(!showPlayer && stack.isNotEmpty()) { stack.removeLast() }

    val mode = currentThemeMode()
    val bg = when (mode) { ThemeMode.Gta -> Brush.verticalGradient(listOf(GtaColor.night, Color(0xFF3B0A5E), GtaColor.night)); ThemeMode.Archive -> Brush.verticalGradient(listOf(ArchiveColor.canvas, ArchiveColor.canvas)); else -> Brush.verticalGradient(listOf(Color.Black, Color.Black)) }
    androidx.compose.runtime.CompositionLocalProvider(LocalThemeMode provides mode, androidx.compose.material3.LocalTextStyle provides (if (mode == ThemeMode.Archive) androidx.compose.material3.LocalTextStyle.current.copy(fontFamily = androidx.compose.ui.text.font.FontFamily.Monospace) else androidx.compose.material3.LocalTextStyle.current)) {
    Box(Modifier.fillMaxSize().background(bg)) {
        Scaffold(
            containerColor = Color.Transparent,
            bottomBar = { Dock(mode, tab, player.current != null, { if (tab == it) stacks.getValue(it).clear() else tab = it }) { showPlayer = true } },
        ) { padding ->
            Box(Modifier.fillMaxSize().padding(padding)) {
                androidx.compose.animation.AnimatedContent(
                    tab to stack.lastOrNull(), label = "page",
                    transitionSpec = { (fadeIn(tween(220, delayMillis = 40)) + slideInVertically(tween(260)) { it / 40 }) togetherWith fadeOut(tween(90)) },
                ) { (shown, d) ->
                when (d) {
                    is Dest.Album -> AlbumScreen(d.source, d.id, d.playlist, nav)
                    is Dest.Artist -> ArtistScreen(d.source, d.id, nav)
                    is Dest.UserPlaylist -> UserPlaylistScreen(d.id, nav)
                    is Dest.Friend -> FriendScreen(d.id, nav)
                    Dest.Settings -> SettingsScreen(nav)
                    Dest.Party -> PartyScreen(nav)
                    is Dest.Page -> when (d.name) {
                        "exclusives" -> ExclusivesScreen(nav); "shares" -> SharesScreen(nav); "public" -> PublicLinkScreen(nav)
                        "recognize" -> RecognizeScreen(nav); "admin-streaming" -> AdminScreen(nav)
                        "devices" -> DevicesScreen(nav)
                        "car" -> CarScreen(nav); "wake" -> WakeScreen(nav)
                        "discover" -> DiscoverScreen(nav)
                        "moments" -> MomentsScreen(nav); "map" -> MapScreen(nav)
                        "downloads" -> Column { PageTitleBar("Téléchargés", nav); DownloadsList(nav) }
                        else -> if (d.name.startsWith("import|")) ImportReportScreen(d.name.substringAfter("|").toInt(), nav) else if (d.name.startsWith("recap|")) d.name.split("|").let { RecapScreen(it[1], it[2].toInt(), nav) } else EmptyState("Bientôt")
                    }
                    null -> when (shown) {
                        AppTab.Home -> HomeScreen(nav)
                        AppTab.Library -> LibraryScreen(nav)
                        AppTab.Search -> SearchScreen(nav)
                        AppTab.Friends -> FriendsScreen(nav)
                        AppTab.Stats -> StatsScreen(nav)
                    }
                }
                }
            }
        }
        AnimatedVisibility(showPlayer && player.current != null, enter = slideInVertically { it }, exit = slideOutVertically { it }) {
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
    }
}

@Composable
fun PageTitleBar(title: String, nav: Nav) = BackHeader(title, nav.back)

/** Bas d'écran, comme sur iOS 26 : le mini-lecteur et les onglets en deux capsules qui flottent. */
@Composable
private fun Dock(mode: ThemeMode, tab: AppTab, hasTrack: Boolean, select: (AppTab) -> Unit, openPlayer: () -> Unit) {
    Column(Modifier.fillMaxWidth().navigationBarsPadding().padding(horizontal = 12.dp).padding(top = 6.dp, bottom = 8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        val remote by fr.trysona.sona.connect.ConnectManager.remoteTarget.collectAsStateCompat()
        if (remote != null) RemoteMiniPlayer() else if (hasTrack) MiniPlayer(onOpen = openPlayer)
        Row(Modifier.fillMaxWidth().height(64.dp).background(Color(0xFF17171A), CircleShape).padding(5.dp)) {
            AppTab.entries.forEach { t ->
                val on = t == tab
                val tint by animateColorAsState(if (on) mode.accent() else Tone.secondary, label = "tab")
                val back by animateColorAsState(if (on) Tone.surfaceStrong else Color.Transparent, label = "tabBack")
                Column(
                    Modifier.weight(1f).fillMaxHeight().semantics { selected = on }.pressable(scale = 0.9f) { select(t) }.clip(CircleShape).background(back),
                    Arrangement.Center, Alignment.CenterHorizontally,
                ) {
                    Icon(t.icon, null, Modifier.size(23.dp), tint = tint)
                    Text(t.title, style = Typo.caption.copy(fontSize = 10.sp), color = tint, maxLines = 1)
                }
            }
        }
    }
}
