package fr.sona.tv

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.gestures.LocalBringIntoViewSpec
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.Devices
import androidx.compose.material.icons.rounded.Home
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material3.Icon
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.withFrameNanos
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

@Composable
fun Root() {
    val loggedIn by Hub.loggedIn.collectAsState()
    LookBackground { if (loggedIn) Shell() else LoginScreen() }
}

private data class RailItem(val label: String, val icon: ImageVector, val route: Route)

private val railItems = listOf(
    RailItem("Accueil", Icons.Rounded.Home, Route.Home),
    RailItem("Rechercher", Icons.Rounded.Search, Route.Search),
    RailItem("Bibliothèque", Icons.Rounded.LibraryMusic, Route.Library),
    RailItem("Exclus", Icons.Rounded.AutoAwesome, Route.Exclusives),
    RailItem("Appareils", Icons.Rounded.Devices, Route.Devices),
    RailItem("Réglages", Icons.Rounded.Settings, Route.Settings),
)

private val RailClosed = 80.dp
private val RailOpen = 244.dp

@Composable
fun Shell() {
    val stack by Nav.stack.collectAsState()
    val playerOpen by Nav.playerOpen.collectAsState()
    val entry = stack.last()
    val snackbar = remember { SnackbarHostState() }
    val message by Hub.message.collectAsState()
    var railFocused by remember { mutableStateOf(false) }
    // D'où l'on a ouvert le lecteur : on y retourne en le fermant.
    var playerFromRail by remember { mutableStateOf(false) }
    var playerWasOpen by remember { mutableStateOf(false) }
    val railSelected = remember { FocusRequester() }
    val saved = rememberSaveableStateHolder()
    val scope = rememberCoroutineScope()

    LaunchedEffect(message) {
        message?.let {
            snackbar.showSnackbar(it)
            Hub.message.value = null
        }
    }
    LaunchedEffect(playerOpen) {
        if (playerOpen) {
            playerFromRail = railFocused
            playerWasOpen = true
        } else if (playerWasOpen) {
            playerWasOpen = false
            delay(60)
            val back = !playerFromRail && Nav.current.focus.restore()
            if (!back) runCatching { railSelected.requestFocus() }
        }
    }
    // Retour : ferme le lecteur, remonte d'une fiche, puis revient à la barre latérale, puis à l'accueil.
    // Depuis l'accueil dans la barre, la télécommande quitte l'appli (la musique continue).
    val root = stack.first().route
    BackHandler(enabled = playerOpen || stack.size > 1 || !railFocused || root != Route.Home) {
        when {
            Nav.back() -> Unit
            !railFocused -> {
                entry.focus.pending = false
                runCatching { railSelected.requestFocus() }
            }
            else -> {
                Nav.tab(Route.Home)
                Nav.current.focus.pending = false // le focus reste dans la barre…
                scope.launch {
                    withFrameNanos { }
                    runCatching { railSelected.requestFocus() } // …et se pose sur « Accueil »
                }
            }
        }
    }

    Box(Modifier.fillMaxSize()) {
        // Sous le lecteur, rien ne doit prendre le focus : la télécommande ne s'échappe pas vers l'écran caché.
        Box(
            Modifier
                .fillMaxSize()
                .focusProperties { enter = { if (Nav.playerOpen.value) FocusRequester.Cancel else FocusRequester.Default } }
                .focusGroup(),
        ) {
            Box(Modifier.fillMaxSize().padding(start = RailClosed)) {
                // Seul l'écran courant est affiché : deux écrans superposés pendant un fondu se disputeraient le focus.
                androidx.compose.runtime.key(entry.id) {
                    saved.SaveableStateProvider(entry.id) { Screen(entry) }
                }
            }
            SideRail(
                root = root,
                open = railFocused,
                selected = railSelected,
                onFocus = { railFocused = it },
                onEnterContent = { Nav.current.focus.restore() },
            )
        }
        AnimatedVisibility(
            visible = playerOpen,
            enter = slideInVertically(tween(320)) { it / 3 } + fadeIn(tween(320)),
            exit = slideOutVertically(tween(220)) { it / 3 } + fadeOut(tween(220)),
        ) { PlayerScreen() }
        TrackDialogs()
        SnackbarHost(snackbar, Modifier.align(Alignment.BottomCenter).padding(bottom = 24.dp).width(520.dp))
    }
}

@Composable
private fun Screen(entry: Entry) {
    val alpha = remember { Animatable(0f) }
    LaunchedEffect(Unit) { alpha.animateTo(1f, tween(320, easing = FastOutSlowInEasing)) }
    // Filet de sécurité : si l'élément attendu n'existe plus (liste changée, écran vide), on en vise un autre.
    LaunchedEffect(Unit) {
        repeat(20) { i ->
            delay(250)
            if (!entry.focus.pending) return@LaunchedEffect
            if (i >= 4) entry.focus.restore()
        }
    }
    CompositionLocalProvider(LocalScreenFocus provides entry.focus, LocalBringIntoViewSpec provides remember { PivotSpec(0.32f) }) {
        Box(Modifier.fillMaxSize().graphicsLayer {
            // La page glisse un peu en arrivant : on sent qu'on avance dans l'app.
            this.alpha = alpha.value
            translationX = (1f - alpha.value) * 36.dp.toPx()
        }) { RouteContent(entry.route) }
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
        Route.Liked -> LikedPageScreen()
        Route.Exclusives -> ExclusivesScreen()
        is Route.ExclusiveArtist -> ExclusiveArtistScreen(route)
        is Route.ExclusiveRelease ->
            CollectionPage(route.title, listOfNotNull(route.artist, route.year).joinToString(" · "), route.cover, route.tracks, "Exclus")
        is Route.AlbumPage -> AlbumPageScreen(route)
        is Route.PlaylistPage -> PlaylistPageScreen(route)
        is Route.ArtistPage -> ArtistPageScreen(route)
        is Route.MixPage -> CollectionPage(route.mix.title, route.mix.subtitle, route.mix.covers.firstOrNull(), route.mix.tracks, "Mix")
    }
}

/**
 * La barre latérale : repliée sur ses icônes, elle s'ouvre avec les noms dès qu'on y entre (flèche gauche).
 * OK ouvre la section et y emmène le focus ; flèche droite retourne au contenu là où on l'avait laissé.
 */
@Composable
private fun SideRail(
    root: Route,
    open: Boolean,
    selected: FocusRequester,
    onFocus: (Boolean) -> Unit,
    onEnterContent: () -> Unit,
) {
    val look = LocalLook.current
    val width by animateDpAsState(if (open) RailOpen else RailClosed, tween(180), label = "rail")
    val queue by Hub.queue.collectAsState()
    val index by Hub.index.collectAsState()
    val playing by Hub.playing.collectAsState()
    val track = queue.getOrNull(index)
    val shade = if (open) {
        Brush.horizontalGradient(0f to look.background, 0.8f to look.background, 1f to Color.Transparent)
    } else {
        Brush.horizontalGradient(listOf(look.background, look.background))
    }
    Box(Modifier.fillMaxHeight().width(width + if (open) 70.dp else 0.dp).background(shade)) {
        Column(
            Modifier
                .fillMaxHeight()
                .width(width)
                .onFocusChanged { onFocus(it.hasFocus) }
                .focusProperties {
                    // On n'entre dans la barre que par la gauche : au bout d'une liste, « bas » ne doit pas y sauter.
                    enter = {
                        when (it) {
                            FocusDirection.Left -> selected
                            FocusDirection.Up, FocusDirection.Down -> FocusRequester.Cancel
                            else -> FocusRequester.Default
                        }
                    }
                }
                .focusGroup()
                .onPreviewKeyEvent { e ->
                    if (e.type != KeyEventType.KeyDown) return@onPreviewKeyEvent false
                    when (e.key) {
                        Key.DirectionRight -> { onEnterContent(); true }
                        // Il se promène dans la barre : un écran encore en chargement ne doit pas lui reprendre le focus.
                        Key.DirectionUp, Key.DirectionDown -> { Nav.current.focus.pending = false; false }
                        else -> false
                    }
                }
                .padding(horizontal = 14.dp, vertical = 18.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Row(Modifier.height(46.dp), verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.size(52.dp), Alignment.Center) {
                    Image(painterResource(R.drawable.ic_launcher_foreground), "Sona", Modifier.size(52.dp))
                }
                if (open) SonaText("Sona", 24.sp, FontWeight.ExtraBold, maxLines = 1, modifier = Modifier.padding(start = 6.dp))
            }
            Spacer(Modifier.height(10.dp))
            railItems.forEach { item ->
                val on = item.route == root
                RailRow(
                    open = open,
                    active = on,
                    label = item.label,
                    modifier = if (on) Modifier.focusRequester(selected) else Modifier,
                    onClick = {
                        if (on && Nav.stack.value.size == 1) onEnterContent() else Nav.tab(item.route)
                    },
                ) { tint -> Icon(item.icon, if (open) null else item.label, tint = tint, modifier = Modifier.size(26.dp)) }
            }
            Spacer(Modifier.weight(1f))
            if (track != null) {
                RailRow(open = open, active = false, label = track.title, sub = track.artist, modifier = Modifier, onClick = { Nav.openPlayer() }) {
                    Box(Modifier.size(32.dp), Alignment.Center) {
                        Cover(track.coverUrl, Modifier.size(32.dp).clip(RoundedCornerShape(8.dp)))
                        if (!open) {
                            Box(Modifier.fillMaxSize().clip(RoundedCornerShape(8.dp)).background(Color.Black.copy(alpha = 0.45f)), Alignment.Center) {
                                NowBars(playing, Modifier.size(16.dp), Color.White)
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun RailRow(
    open: Boolean,
    active: Boolean,
    label: String,
    modifier: Modifier,
    onClick: () -> Unit,
    sub: String? = null,
    icon: @Composable (Color) -> Unit,
) {
    val look = LocalLook.current
    val shape = RoundedCornerShape(if (look.corner < 6.dp) look.corner else 14.dp)
    val tint = if (active) (if (look.id == ThemeId.Sona) Color.White else look.accent) else look.secondary
    Row(
        modifier
            .pressable(shape, focusScale = 1.03f, onClick = onClick)
            .fillMaxWidth()
            .height(48.dp)
            .clip(shape)
            .background(if (active) look.surfaceStrong else Color.Transparent),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(52.dp, 48.dp), Alignment.Center) { icon(tint) }
        if (open) {
            Column(Modifier.padding(start = 6.dp, end = 8.dp)) {
                SonaText(label, 17.sp, if (active) FontWeight.Bold else FontWeight.Medium, color = if (active) tint else look.primary, maxLines = 1)
                if (sub != null) SonaText(sub, 12.sp, tone = 1, maxLines = 1)
            }
        }
    }
}
