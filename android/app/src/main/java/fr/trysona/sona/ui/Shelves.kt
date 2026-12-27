package fr.trysona.sona.ui

import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.snapping.SnapPosition
import androidx.compose.foundation.gestures.snapping.rememberSnapFlingBehavior
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshDefaults
import androidx.compose.material3.pulltorefresh.pullToRefresh
import androidx.compose.material3.pulltorefresh.rememberPullToRefreshState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shadow
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import coil3.compose.AsyncImage
import fr.trysona.sona.net.Album
import fr.trysona.sona.auth.AuthManager
import fr.trysona.sona.net.Track
import fr.trysona.sona.player.ArtMotif
import fr.trysona.sona.player.Chart
import fr.trysona.sona.player.DiscoverCatalog
import fr.trysona.sona.player.DiscoverStore
import fr.trysona.sona.player.PlayerManager
import fr.trysona.sona.player.Selection
import fr.trysona.sona.player.Station
import fr.trysona.sona.player.StationLauncher
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** Les mesures communes d'Accueil, Nouveautés et Radio (`Shelf` sur iPhone). */
object Shelf {
    val margin = 20.dp
    val gap = 12.dp
    val tile = 157.dp
    val radius = 9.dp
    val posterWidth = 242.dp
    val posterHeight = 322.dp
    val posterRadius = 14.dp
    val spacing = 38.dp
}

/** Taille d'un texte posé sur une image : elle ignore le réglage de taille du téléphone. */
@Composable
fun artSp(size: Float): TextUnit = with(LocalDensity.current) { size.dp.toSp() }

// MARK: - En-tête de page

/** Ouvre le compte (amis, stats, appareils, réglages). */
val LocalOpenAccount = compositionLocalOf<() -> Unit> { {} }

/** La photo du compte, en haut à droite de chaque onglet. */
@Composable
fun AccountButton(size: Dp = 36.dp) {
    val account = AuthManager.account
    val open = LocalOpenAccount.current
    Box(Modifier.size(44.dp).semantics { contentDescription = "Compte, amis, stats et réglages" }.pressable(scale = 0.9f, onClick = open), Alignment.Center) {
        if (!account?.avatarUrl.isNullOrBlank()) Artwork(account?.avatarUrl, size, circle = true)
        else Box(Modifier.size(size).background(Tone.surfaceStrong, CircleShape), Alignment.Center) {
            Text((account?.name ?: "S").take(1).uppercase(), fontSize = artSp(size.value * 0.42f), fontWeight = FontWeight.SemiBold, color = Color.White)
        }
    }
}

/** Le grand titre d'un onglet, avec la photo du compte sur la même ligne. */
@Composable
fun PageHeader(title: String, modifier: Modifier = Modifier) {
    val gta = LocalThemeMode.current == ThemeMode.Gta
    Row(modifier.fillMaxWidth().padding(start = Shelf.margin, end = Shelf.margin - 4.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(title, Modifier.weight(1f).semantics { heading() }, style = Typo.page, fontFamily = if (gta) PricedownFamily else null, color = if (gta) GtaColor.pink else Color.White, maxLines = 1, overflow = TextOverflow.Ellipsis)
        AccountButton()
    }
}

/** Une page d'onglet : le contenu se fond sous l'heure en défilant ; les sections sont espacées partout pareil. */
@OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
@Composable
fun RootPage(title: String, state: LazyListState = rememberLazyListState(), refresh: (suspend () -> Unit)? = null, content: LazyListScope.() -> Unit) {
    val top = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    val scope = androidx.compose.runtime.rememberCoroutineScope()
    var refreshing by remember { mutableStateOf(false) }
    val pull = rememberPullToRefreshState()
    val pulled = if (refresh == null) Modifier else Modifier.pullToRefresh(refreshing, pull) { refreshing = true; scope.launch { try { refresh() } finally { refreshing = false } } }
    Box(Modifier.fillMaxSize().then(pulled)) {
        LazyColumn(Modifier.fillMaxSize(), state, PaddingValues(top = top + 14.dp, bottom = 8.dp)) {
            // Chaque section porte son écart du bas : celle qui n'a rien à montrer ne laisse pas de trou.
            item(key = "titre") { PageHeader(title, Modifier.padding(bottom = 18.dp)) }
            content()
        }
        StatusShade()
        if (refresh != null) PullToRefreshDefaults.Indicator(pull, refreshing, Modifier.align(Alignment.TopCenter).padding(top = top), containerColor = Color(0xFF1C1C1E), color = Color.White)
    }
}

/** Le haut de l'écran s'assombrit derrière l'heure et la batterie. */
@Composable
fun StatusShade() {
    val top = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    Box(Modifier.fillMaxWidth().height(top + 14.dp).background(Brush.verticalGradient(0f to Color.Black.copy(alpha = 0.92f), 0.6f to Color.Black.copy(alpha = 0.75f), 1f to Color.Transparent)))
}

// MARK: - Vignettes

/** Une vignette carrée : image ou dessin, titre, sous-titre. */
@Composable
fun ShelfTile(title: String, subtitle: String?, modifier: Modifier = Modifier, size: Dp = Shelf.tile, onClick: () -> Unit, cover: @Composable BoxScope.() -> Unit) {
    Column(modifier.width(size).pressable(onClick = onClick)) {
        Box(Modifier.size(size).clip(RoundedCornerShape(Shelf.radius)).background(Tone.surfaceStrong), content = cover)
        Text(title, Modifier.padding(top = 7.dp), style = Typo.tileTitle, color = Tone.primary, maxLines = 1, overflow = TextOverflow.Ellipsis)
        if (!subtitle.isNullOrBlank()) Text(subtitle, style = Typo.tileSubtitle, color = Tone.secondary, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
fun FillArt(url: String?, modifier: Modifier = Modifier) {
    if (!url.isNullOrBlank()) AsyncImage(url, null, modifier.fillMaxSize(), contentScale = ContentScale.Crop)
}

@Composable
fun AlbumTile(album: Album, nav: Nav, modifier: Modifier = Modifier, size: Dp = Shelf.tile, subtitle: String = album.artistLine) =
    ShelfTile(album.shownTitle, subtitle, modifier, size, { nav.album(album.source, album.sourceId) }) {
        Box(Modifier.zoom("album:${album.source}:${album.sourceId}", Shelf.radius).fillMaxSize()) { FillArt(album.coverUrl) }
    }

/** Le petit logo Sona posé sur les visuels dessinés. */
@Composable
fun ArtMark(size: Dp = 16.dp, modifier: Modifier = Modifier) = androidx.compose.foundation.Canvas(modifier.size(size)) { drawPath(sonaMarkPath(this.size.width), Color.White.copy(alpha = 0.92f)) }

@Composable
fun BoxScope.LoadingVeil() = Box(Modifier.matchParentSize().background(Color.Black.copy(alpha = 0.4f)), Alignment.Center) { CircularProgressIndicator(Modifier.size(28.dp), Color.White, 3.dp) }

/** Une station : son dessin animé, ou la pochette de l'artiste. Un toucher la lance. */
@Composable
fun StationTile(station: Station, modifier: Modifier = Modifier, size: Dp = Shelf.tile) {
    val loading by StationLauncher.loadingId.collectAsStateCompat()
    val haptic = rememberHaptic()
    ShelfTile(station.title, "Station de radio", modifier, size, { haptic(); StationLauncher.start(station) }) {
        if (station.coverUrl != null) ArtistStationArt(station.coverUrl) else LivingArt(station.motif, station.hexes.colors, Modifier.fillMaxSize())
        ArtMark(16.dp, Modifier.align(Alignment.TopEnd).padding(11.dp))
        if (loading == station.id) LoadingVeil()
    }
}

/** La pochette d'un artiste dans un rond, sur ses propres couleurs. */
@Composable
private fun ArtistStationArt(cover: String) {
    val mesh = rememberMesh(cover)
    Box(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(Color(mesh[0]), Color(mesh[15])))), Alignment.Center) {
        Box(Modifier.fillMaxSize(0.68f).shadow(14.dp, CircleShape).clip(CircleShape)) { FillArt(cover) }
    }
}

/** Une sélection : la pochette d'un de ses titres, chargée quand la vignette apparaît, son nom posé dessus. */
@Composable
fun SelectionTile(selection: Selection, nav: Nav, modifier: Modifier = Modifier, size: Dp = Shelf.tile) {
    val albums by DiscoverStore.albums.collectAsStateCompat()
    val album = albums[selection.id]
    LaunchedEffect(selection.id) { DiscoverStore.load(selection.id) }
    ShelfTile(selection.title, album?.trackCount?.let { nb(it, "titre") } ?: "Playlist", modifier, size, { nav.playlist("deezer", selection.id) }) {
        Box(Modifier.zoom("playlist:deezer:${selection.id}", Shelf.radius).fillMaxSize()) { SelectionArt(selection.title, album?.let(DiscoverCatalog::cover), size.value / Shelf.tile.value) }
    }
}

@Composable
private fun BoxScope.SelectionArt(title: String, cover: String?, scale: Float) {
    FillArt(cover)
    Box(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(Color.Black.copy(alpha = 0.62f), Color.Black.copy(alpha = 0.1f), Color.Black.copy(alpha = 0.35f)))))
    Text(title, Modifier.padding(11.dp * scale), fontSize = artSp(19 * scale), lineHeight = artSp(22 * scale), fontWeight = FontWeight.Bold, letterSpacing = (-0.4).sp, color = Color.White, maxLines = 3, overflow = TextOverflow.Ellipsis)
    ArtMark(16.dp * scale, Modifier.align(Alignment.BottomEnd).padding(11.dp * scale))
}

/** Un texte sur une ligne qui rétrécit au lieu d'être coupé. */
@Composable
fun FitText(text: String, size: Float, weight: FontWeight, modifier: Modifier = Modifier, tracking: Float = 0f, alpha: Float = 1f, min: Float = 0.4f, align: TextAlign = TextAlign.Start, maxLines: Int = 1, shadow: Shadow? = null) {
    BasicText(
        text, modifier, maxLines = maxLines, overflow = TextOverflow.Ellipsis, autoSize = TextAutoSize.StepBased(artSp(size * min), artSp(size), 0.5.sp),
        style = TextStyle(color = Color.White.copy(alpha = alpha), fontWeight = weight, letterSpacing = artSp(tracking), textAlign = align, shadow = shadow),
    )
}

/** Un classement : bandes lumineuses, son nom, et l'année en très grand (« En ce moment » en petit). */
@Composable
fun ChartTile(chart: Chart, nav: Nav, modifier: Modifier = Modifier, size: Dp = Shelf.tile) {
    val k = size.value / Shelf.tile.value
    ShelfTile(chart.selection.title, if (chart.badge == "Top 100") "Classement" else "Playlist", modifier, size, { nav.playlist("deezer", chart.id) }) {
        Box(Modifier.zoom("playlist:deezer:${chart.id}", Shelf.radius).fillMaxSize()) {
            LivingArt(ArtMotif.Stripes, chart.hexes.colors, Modifier.fillMaxSize())
            Column(Modifier.fillMaxSize().padding(10.dp * k)) {
                FitText(chart.badge, 16 * k, FontWeight.SemiBold, Modifier.padding(end = 24.dp * k))
                Spacer(Modifier.weight(1f))
                FitText(chart.name, 20 * k, FontWeight.Bold)
                if (chart.footer.length > 4) FitText(chart.footer, 20 * k, FontWeight.Medium, alpha = 0.8f)
                else Text(chart.footer, fontSize = artSp(50 * k), lineHeight = artSp(50 * k), fontWeight = FontWeight.SemiBold, letterSpacing = artSp(-2 * k), color = Color.White, maxLines = 1)
            }
            ArtMark(16.dp * k, Modifier.align(Alignment.TopEnd).padding(11.dp * k))
        }
    }
}

/** Plein cadre en haut de la page d'un classement ou d'une sélection : ses bandes en mouvement, ou les pochettes de ses titres qui se fondent l'une dans l'autre. */
@Composable
fun SelectionBackdrop(id: String, album: Album, modifier: Modifier = Modifier) {
    val chart = DiscoverCatalog.chart(id)
    if (chart != null) { LivingArt(ArtMotif.Stripes, chart.hexes.colors, modifier.fillMaxSize()); return }
    val covers = remember(album) { (listOf(DiscoverCatalog.cover(album)) + album.tracks.take(16).map { it.coverUrl }).filterNotNull().distinct().take(6) }
    Box(modifier.fillMaxSize()) { CoverSlides(covers); Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.18f))) }
}

/** Des pochettes en fondu enchaîné, toutes les six secondes, chacune en léger mouvement. */
@Composable
fun CoverSlides(urls: List<String>, modifier: Modifier = Modifier) {
    var index by remember(urls) { mutableIntStateOf(0) }
    val still = LocalArtPaused.current || reduceMotion()
    LaunchedEffect(urls, still) { while (urls.size > 1 && !still) { delay(5_600); index = (index + 1) % urls.size } }
    val ms by rememberSeconds(!still)
    val context = androidx.compose.ui.platform.LocalContext.current
    // La suivante est déjà en mémoire quand son fondu commence.
    LaunchedEffect(index, urls) { urls.getOrNull((index + 1) % urls.size.coerceAtLeast(1))?.let { coil3.SingletonImageLoader.get(context).enqueue(coil3.request.ImageRequest.Builder(context).data(it).build()) } }
    androidx.compose.animation.Crossfade(urls.getOrNull(index), modifier.fillMaxSize(), tween(1_600), label = "pochettes") { url ->
        AsyncImage(
            url, null,
            Modifier.fillMaxSize().graphicsLayer {
                val t = ms / 1000f; val s = 1.08f + 0.03f * kotlin.math.sin(t * 0.23f)
                scaleX = s; scaleY = s; translationX = 8.dp.toPx() * kotlin.math.sin(t * 0.17f); translationY = 6.dp.toPx() * kotlin.math.cos(t * 0.21f)
            },
            contentScale = ContentScale.Crop,
        )
    }
}

/** Le nom d'un classement écrit en très grand sur ses bandes, à la place d'un titre ordinaire. */
@Composable
fun ChartTitle(chart: Chart) {
    val shade = Shadow(Color.Black.copy(alpha = 0.28f), blurRadius = 40f)
    Column(Modifier.fillMaxWidth().semantics(mergeDescendants = true) { heading() }, horizontalAlignment = Alignment.CenterHorizontally) {
        FitText(chart.badge, 22f, FontWeight.SemiBold, alpha = 0.9f, shadow = shade)
        FitText(chart.name, 60f, FontWeight.ExtraBold, tracking = -2.4f, align = TextAlign.Center, shadow = shade)
        if (chart.footer.length > 4) FitText(chart.footer, 26f, FontWeight.Medium, alpha = 0.85f, shadow = shade)
        else Text(chart.footer, fontSize = artSp(100f), lineHeight = artSp(92f), fontWeight = FontWeight.Black, letterSpacing = artSp(-6f), color = Color.White, maxLines = 1, style = TextStyle(shadow = shade))
    }
}

// MARK: - Rangées

/** Une rangée horizontale : vignettes accrochées au bord, comme le défilement d'iOS. */
@Composable
fun ShelfRow(modifier: Modifier = Modifier, content: LazyListScope.() -> Unit) {
    val state = rememberLazyListState()
    LazyRow(modifier.fillMaxWidth(), state, PaddingValues(horizontal = Shelf.margin), horizontalArrangement = Arrangement.spacedBy(Shelf.gap), flingBehavior = rememberSnapFlingBehavior(state, SnapPosition.Start), content = content)
}

@Composable
internal fun Carousel(content: LazyListScope.() -> Unit) = ShelfRow(content = content)

/** Le titre d'une section : touchable quand il ouvre « Tout voir ». */
@Composable
fun ShelfHeader(title: String, more: (() -> Unit)? = null) {
    Row(
        Modifier.fillMaxWidth().then(if (more != null) Modifier.pressable(scale = 0.98f, onClick = more) else Modifier).padding(horizontal = Shelf.margin).padding(bottom = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(title, Modifier.weight(1f, fill = false).semantics { heading() }, style = Typo.title, color = Color.White, maxLines = 1, overflow = TextOverflow.Ellipsis)
        if (more != null) Icon(Icons.Rounded.ChevronRight, "Tout voir", Modifier.padding(start = 2.dp).size(24.dp), tint = Tone.tertiary)
    }
}

@Composable
fun ShelfSection(title: String, more: (() -> Unit)? = null, content: @Composable () -> Unit) = Column(Modifier.fillMaxWidth().padding(bottom = Shelf.spacing)) { ShelfHeader(title, more); content() }

/** « Dans le même genre que » : la pochette de départ, puis son nom. */
@Composable
fun SimilarHeader(album: Album, onClick: () -> Unit) {
    Row(Modifier.fillMaxWidth().pressable(scale = 0.98f, onClick = onClick).padding(horizontal = Shelf.margin).padding(bottom = 12.dp), verticalAlignment = Alignment.CenterVertically) {
        Artwork(album.coverUrl, 40.dp, corner = 5.dp)
        Column(Modifier.padding(start = 12.dp)) {
            Text("Dans le même genre que", style = Typo.tileSubtitle, color = Tone.secondary)
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(album.shownTitle, Modifier.weight(1f, fill = false), style = Typo.title, color = Color.White, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Icon(Icons.Rounded.ChevronRight, null, Modifier.size(24.dp), tint = Tone.tertiary)
            }
        }
    }
}

@Composable
fun AlbumRow(albums: List<Album>, nav: Nav) = ShelfRow { items(albums, key = { it.id }) { AlbumTile(it, nav, Modifier.animateItem()) } }

/** Ce que les rangées ont chargé : une page quittée puis rouverte ne recommence pas. */
private val shelfCache = object : LinkedHashMap<String, List<Album>>(16, 0.75f, true) { override fun removeEldestEntry(e: Map.Entry<String, List<Album>>) = size > 40 }

/** Une rangée d'albums chargée quand on s'en approche ; elle disparaît si rien ne vient. */
@Composable
fun AlbumShelf(id: String, nav: Nav, load: suspend () -> List<Album>, header: @Composable () -> Unit) {
    var albums by remember(id) { mutableStateOf(shelfCache[id]) }
    LaunchedEffect(id) {
        if (albums != null) return@LaunchedEffect
        albums = try { load().also { if (it.isNotEmpty()) shelfCache[id] = it } } catch (e: kotlinx.coroutines.CancellationException) { throw e } catch (_: Exception) { emptyList() }
    }
    if (albums?.isEmpty() == true) return
    Column(Modifier.fillMaxWidth().padding(bottom = Shelf.spacing)) { header(); albums?.let { AlbumRow(it, nav) } ?: ShelfSkeleton() }
}

/** Les cases grises d'une rangée qui arrive. */
@Composable
fun ShelfSkeleton() {
    Row(Modifier.fillMaxWidth().padding(start = Shelf.margin).clip(RoundedCornerShape(0.dp)), Arrangement.spacedBy(Shelf.gap)) {
        repeat(3) {
            Column(Modifier.width(Shelf.tile)) {
                Box(Modifier.size(Shelf.tile).background(Tone.surface, RoundedCornerShape(Shelf.radius)))
                Box(Modifier.padding(top = 10.dp).size(96.dp, 10.dp).background(Tone.surface, CircleShape))
                Box(Modifier.padding(top = 7.dp, bottom = 5.dp).size(64.dp, 10.dp).background(Tone.surface, CircleShape))
            }
        }
    }
}

/** Les titres d'une sélection, quatre par quatre, à faire glisser de côté. */
@Composable
fun SongPages(tracks: List<Track>, name: String, nav: Nav) {
    val width = (LocalConfiguration.current.screenWidthDp - 47).coerceIn(260, 420).dp
    // Glisser vers la gauche montre les titres suivants : « Lire ensuite » reste dans le menu de la ligne.
    CompositionLocalProvider(LocalRowSwipes provides false) {
        val state = rememberLazyListState()
        LazyRow(Modifier.fillMaxWidth(), state, PaddingValues(end = Shelf.margin), flingBehavior = rememberSnapFlingBehavior(state, SnapPosition.Start)) {
            itemsIndexed(tracks.chunked(4)) { _, page ->
                Column(Modifier.width(width)) {
                    page.forEach { t ->
                        TrackRow(t, { PlayerManager.play(t, tracks, name) }, onArtist = nav::artist, onAlbum = nav::album)
                        Box(Modifier.fillMaxWidth().padding(start = 86.dp).height(0.5.dp).background(Color.White.copy(alpha = 0.14f)))
                    }
                }
            }
        }
    }
}
