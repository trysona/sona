package fr.trysona.sona.ui

import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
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
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Shuffle
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.Info
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Share
import androidx.compose.material.icons.rounded.Star
import androidx.compose.material.icons.rounded.StarBorder
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import coil3.compose.AsyncImage
import fr.trysona.sona.net.Album
import fr.trysona.sona.net.SonaApi
import fr.trysona.sona.net.artistExclusives
import fr.trysona.sona.net.personas
import fr.trysona.sona.player.DiscoverCatalog
import fr.trysona.sona.player.DownloadManager
import fr.trysona.sona.player.Pin
import fr.trysona.sona.player.Pins
import fr.trysona.sona.player.PlayerManager
import kotlinx.coroutines.launch

// MARK: - Fiches (les affiches de l'iPhone)

/** Image plein cadre sous la barre d'état : zoom lent, parallaxe au défilement, fondu dans la page. */
@Composable
internal fun Poster(url: String?, list: LazyListState, modifier: Modifier, solid: Float, content: @Composable BoxScope.() -> Unit) = Poster(list, modifier, solid, { AsyncImage(url, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop) }, breathes = true, content = content)

/** La même affiche, avec n'importe quel visuel : dessin animé, pochettes en fondu, pochette animée. */
@Composable
internal fun Poster(list: LazyListState, modifier: Modifier, solid: Float, media: @Composable BoxScope.() -> Unit, breathes: Boolean = false, content: @Composable BoxScope.() -> Unit) {
    val breathe = if (!breathes || reduceMotion()) 1f else rememberInfiniteTransition(label = "poster")
        .animateFloat(1f, 1.08f, infiniteRepeatable(tween(14_000, easing = LinearEasing), RepeatMode.Reverse), label = "zoom").value
    Box(modifier.fillMaxWidth()) {
        Box(
            Modifier.matchParentSize().clipToBounds()
                .graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }
                .drawWithContent {
                    drawContent()
                    drawRect(Brush.verticalGradient(0f to Color.Black, solid to Color.Black, 1f to Color.Transparent), blendMode = BlendMode.DstIn)
                },
        ) {
            Box(Modifier.fillMaxSize().graphicsLayer {
                val y = list.scrolled()
                scaleX = breathe; scaleY = breathe
                translationY = y * 0.4f
                alpha = (1f - y / (size.height * 0.9f)).coerceAtLeast(0.3f)
            }, content = media)
        }
        content()
    }
}

/** Les boutons du haut restent lisibles sur une image claire. */
@Composable
internal fun TopShade() = Box(Modifier.fillMaxWidth().height(150.dp).background(Brush.verticalGradient(listOf(Color.Black.copy(alpha = 0.5f), Color.Transparent))))

private fun LazyListState.scrolled(): Float = if (firstVisibleItemIndex == 0) firstVisibleItemScrollOffset.toFloat() else 10_000f

/** Barre du haut posée sur l'affiche : le titre n'apparaît qu'une fois le grand nom parti. */
@Composable
internal fun TopBar(title: String, list: LazyListState, appearsAt: Dp, back: () -> Unit, actions: @Composable () -> Unit) {
    val start = with(LocalDensity.current) { appearsAt.toPx() }
    val fade = with(LocalDensity.current) { 60.dp.toPx() }
    fun k() = ((list.scrolled() - start) / fade).coerceIn(0f, 1f)
    Box(Modifier.fillMaxWidth()) {
        Box(Modifier.matchParentSize().graphicsLayer { alpha = k() }.background(Color.Black.copy(alpha = 0.92f)))
        Row(Modifier.statusBarsPadding().padding(horizontal = 14.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            CircleButton(Icons.AutoMirrored.Rounded.ArrowBack, "Retour", back)
            Text(title, style = Typo.headline, color = Color.White, maxLines = 1, overflow = TextOverflow.Ellipsis, textAlign = TextAlign.Center, modifier = Modifier.weight(1f).padding(horizontal = 12.dp).graphicsLayer { alpha = k() })
            actions()
        }
    }
}

/** Carte « Dernière sortie » et « À venir ». */
@Composable
private fun ReleaseCard(album: Album, label: String, detail: String?, onClick: () -> Unit) {
    Row(
        Modifier.padding(horizontal = 20.dp, vertical = 6.dp).fillMaxWidth().pressable(onClick = onClick)
            .clip(RoundedCornerShape(24.dp)).background(Tone.surface).padding(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Artwork(album.coverUrl, 76.dp, corner = 10.dp)
        Column(Modifier.weight(1f).padding(horizontal = 14.dp), Arrangement.spacedBy(3.dp)) {
            Text(label, style = Typo.rowSubtitle, color = Tone.secondary)
            Text(album.shownTitle, style = Typo.headline, color = Color.White, maxLines = 2, overflow = TextOverflow.Ellipsis)
            detail?.let { Text(it, style = Typo.rowSubtitle, color = Tone.secondary) }
        }
        Icon(Icons.AutoMirrored.Rounded.KeyboardArrowRight, null, tint = Tone.tertiary)
    }
}

private fun releaseDay(date: String?): String = runCatching {
    java.time.LocalDate.parse(date!!.take(10)).format(java.time.format.DateTimeFormatter.ofPattern("EEEE d MMMM", java.util.Locale.FRANCE))
}.getOrDefault("bientôt")

private fun LazyListScope.albumRow(title: String, albums: List<Album>, nav: Nav) {
    if (albums.isEmpty()) return
    item { SectionTitle(title) }
    item {
        LazyRow(contentPadding = PaddingValues(horizontal = 20.dp), horizontalArrangement = Arrangement.spacedBy(14.dp)) {
            items(albums) { x -> Tile(x.shownTitle, x.year, x.coverUrl, width = 150.dp, zoomKey = "album:${x.source}:${x.sourceId}") { nav.album(x.source, x.sourceId) } }
        }
    }
}

@Composable
fun ArtistScreen(source: String, id: String, nav: Nav) {
    val artist by load(source to id) { SonaApi.artist(source, id) }
    val top by load(source to id) { runCatching { SonaApi.artistTopTracks(source, id) }.getOrDefault(emptyList()) }
    val albums by load(source to id) { runCatching { SonaApi.artistAlbums(source, id) }.getOrNull() }
    val related by load(source to id) { runCatching { SonaApi.relatedArtists(source, id) }.getOrDefault(emptyList()) }
    val bio by load(source to id) { runCatching { SonaApi.artistBio(source, id) }.getOrNull() }
    val motion by load(source to id) { runCatching { SonaApi.artistMotion(source, id) }.getOrNull() }
    // Un artiste à identités (FEMTO…) s'ouvre sur ses archives ; les autres, sur leur page habituelle.
    val identities by load(source to id) { runCatching { SonaApi.personas(source, id) }.getOrDefault(emptyList()) }
    val scope = rememberCoroutineScope()
    var following by remember { mutableStateOf(false) }
    var allTracks by rememberSaveable { mutableStateOf(false) }
    var bioOpen by rememberSaveable { mutableStateOf(false) }
    var menu by remember { mutableStateOf(false) }
    val list = rememberLazyListState()
    val links = LocalUriHandler.current
    val names = (identities as? Load.Done)?.value
    if (names == null) { Skeleton(Modifier.statusBarsPadding().padding(top = 60.dp)); return }
    if (names.isNotEmpty()) { ArchiveScreen(source, id, names, nav); return }
    Loaded(artist) { a ->
        val exclusives by load(a.id) { runCatching { SonaApi.artistExclusives(source, id, a.name) }.getOrDefault(emptyList()) }
        val tracks = (top as? Load.Done)?.value.orEmpty()
        AnnounceTop(tracks)
        val al = (albums as? Load.Done)?.value
        val about = (bio as? Load.Done)?.value?.takeIf { it.text.isNotBlank() }
        val brand = (motion as? Load.Done)?.value
        val accent = brand?.accent?.takeIf { it.length == 6 }?.toLongOrNull(16)?.let { Color(0xFF000000 or it) } ?: Color.White
        val tint = lerp(rememberCoverColor(a.pictureUrl), Color.Black, 0.35f)
        val tintEnd = with(LocalDensity.current) { 1100.dp.toPx() }
        fun radio() { scope.launch { runCatching { PlayerManager.playStation("Radio · ${a.name}") { SonaApi.artistRadio(source, id) } }.onFailure { PlayerManager.say(it.message ?: "Impossible pour le moment.") } } }

        Box(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(tint, Color.Black), endY = tintEnd))) {
            LazyColumn(Modifier.fillMaxSize(), list, contentPadding = PaddingValues(bottom = 28.dp)) {
                item {
                    Poster(a.pictureUrl, list, Modifier.height(500.dp), solid = 0.55f) {
                        TopShade()
                        Column(Modifier.align(Alignment.BottomCenter).padding(horizontal = 20.dp, vertical = 12.dp).reveal(0), horizontalAlignment = Alignment.CenterHorizontally) {
                            val logo = brand?.logo
                            // Logo Apple Music quand il existe ; sombre, on le dessine en blanc.
                            if (logo != null) AsyncImage(logo, a.name, Modifier.widthIn(max = 300.dp).heightIn(max = 110.dp), colorFilter = if (brand.darkLogo == true) ColorFilter.tint(Color.White) else null)
                            else Text(a.name, style = Typo.hero.copy(fontSize = 44.sp), fontFamily = DisplayFamily, color = Color.White, textAlign = TextAlign.Center, maxLines = 2, overflow = TextOverflow.Ellipsis)
                            a.fans?.takeIf { it > 0 }?.let {
                                val count = android.icu.text.CompactDecimalFormat.getInstance(java.util.Locale.FRANCE, android.icu.text.CompactDecimalFormat.CompactStyle.SHORT).format(it)
                                Text("$count fans", style = Typo.rowSubtitle, color = Tone.secondary, modifier = Modifier.padding(top = 4.dp))
                            }
                        }
                    }
                }
                // À propos · lecture · bibliothèque, centrés sous le nom.
                item {
                    Row(Modifier.fillMaxWidth().padding(top = 8.dp).reveal(0), Arrangement.spacedBy(18.dp, Alignment.CenterHorizontally), Alignment.CenterVertically) {
                        val soft = accent.copy(alpha = 0.18f)
                        @Composable
                        fun round(size: Dp, color: Color, onClick: () -> Unit, content: @Composable () -> Unit) =
                            Box(Modifier.size(size).pressable(scale = 0.88f, onClick = onClick).clip(CircleShape).background(color), Alignment.Center) { content() }
                        round(52.dp, soft, {
                            // La biographie est le dernier élément de la liste.
                            if (about != null) scope.launch { list.animateScrollToItem(list.layoutInfo.totalItemsCount - 1) }
                        }) { Icon(Icons.Rounded.Info, "À propos", tint = Color.White.copy(alpha = if (about != null) 1f else 0.35f)) }
                        round(76.dp, accent, { if (tracks.isNotEmpty()) PlayerManager.play(tracks, 0, a.name) }) {
                            Icon(Icons.Rounded.PlayArrow, "Lecture", Modifier.size(40.dp), tint = if (accent.luminance() > 0.35f) Color.Black else Color.White)
                        }
                        round(52.dp, soft, {
                            following = !following
                            scope.launch { runCatching { if (following) SonaApi.addToLibrary("artist", source, id) else SonaApi.removeFromLibrary("artist", source, id) } }
                        }) { Icon(if (following) Icons.Rounded.Star else Icons.Rounded.StarBorder, if (following) "Retirer de la bibliothèque" else "Ajouter à la bibliothèque", tint = Color.White) }
                    }
                }
                al?.upcoming?.takeIf { it.isNotEmpty() }?.let { soon ->
                    item { SectionTitle("À venir") }
                    items(soon) { x -> ReleaseCard(x, "Sortie ${releaseDay(x.releaseDate)}", null) { nav.album(x.source, x.sourceId) } }
                }
                al?.let { (it.albums + it.singles).filter { x -> x.year != null }.maxByOrNull { x -> x.year!! } }?.let { latest ->
                    item {
                        Box(Modifier.padding(top = 24.dp).reveal(1)) {
                            ReleaseCard(latest, "Dernière sortie · ${latest.year}", latest.trackCount?.let { if (it == 1) "1 morceau" else "$it morceaux" }) { nav.album(latest.source, latest.sourceId) }
                        }
                    }
                }
                (exclusives as? Load.Done)?.value?.takeIf { it.isNotEmpty() }?.let { l ->
                    item { SectionTitle("Exclus") }
                    itemsIndexed(l) { i, t -> TrackRow(t, { PlayerManager.play(l, i, "Exclus · ${a.name}") }) }
                }
                if (tracks.isNotEmpty()) {
                    item {
                        Row(verticalAlignment = Alignment.Bottom) {
                            SectionTitle("Populaires", Modifier.weight(1f))
                            if (tracks.size > 5) LinkButton(if (allTracks) "Moins" else "Tout voir", { allTracks = !allTracks }, Modifier.padding(end = 8.dp))
                        }
                    }
                    itemsIndexed(if (allTracks) tracks else tracks.take(5)) { i, t -> TrackRow(t, { PlayerManager.play(tracks, i, a.name) }, Modifier.reveal(minOf(i, 6) + 1), onAlbum = nav::album) }
                }
                al?.let {
                    albumRow("Albums", it.albums, nav)
                    albumRow("Singles et EP", it.singles, nav)
                    albumRow("Autres versions", it.otherVersions.orEmpty(), nav)
                }
                (related as? Load.Done)?.value?.takeIf { it.isNotEmpty() }?.let { l ->
                    item { SectionTitle("Artistes similaires") }
                    item {
                        LazyRow(contentPadding = PaddingValues(horizontal = 20.dp), horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                            items(l) { x -> Tile(x.name, null, x.pictureUrl, circle = true, width = 110.dp, zoomKey = "artist:${x.source}:${x.sourceId}") { nav.artist(x.source, x.sourceId) } }
                        }
                    }
                }
                about?.let { b ->
                    item {
                        Column {
                            SectionTitle("À propos")
                            Column(Modifier.padding(horizontal = 20.dp).animateContentSize(Motion.smooth())) {
                                Text(b.text, style = Typo.body, color = Tone.secondary, maxLines = if (bioOpen) Int.MAX_VALUE else 5, overflow = TextOverflow.Ellipsis)
                            }
                            Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp), Arrangement.SpaceBetween) {
                                LinkButton(if (bioOpen) "Réduire" else "Lire la suite", { bioOpen = !bioOpen })
                                b.url?.takeIf { it.startsWith("https://") }?.let { url -> LinkButton(b.source ?: "Wikipédia", { links.openUri(url) }) }
                            }
                        }
                    }
                }
            }
            TopBar(a.name, list, 350.dp, nav.back) {
                Box {
                    CircleButton(Icons.Rounded.MoreVert, "Plus", { menu = true })
                    DropdownMenu(menu, { menu = false }) {
                        DropdownMenuItem({ Text("Radio de l'artiste") }, { menu = false; radio() })
                        val pin = Pin.artist(source, id, a.name, a.pictureUrl)
                        DropdownMenuItem({ Text(if (rememberPinned(pin)) "Désépingler" else "Épingler") }, { menu = false; Pins.toggle(pin) })
                        DropdownMenuItem({ Text("Lecture aléatoire") }, { menu = false; if (tracks.isNotEmpty()) PlayerManager.playShuffled(tracks, a.name) })
                    }
                }
            }
        }
    }
}

@Composable
fun AlbumScreen(source: String, id: String, isPlaylist: Boolean, nav: Nav) {
    val state by load(Triple(source, id, isPlaylist)) { 
        if (!isPlaylist) SonaApi.album(source, id)
        // Une sélection de Sona garde le nom et l'image de sa vignette.
        else SonaApi.playlist(source, id).let { a -> if (source == "deezer") DiscoverCatalog.title(id)?.let { a.copy(title = it, artist = "Sona", artistSourceId = null, artists = emptyList(), coverUrl = DiscoverCatalog.cover(a)) } ?: a else a }
    }
    val selection = isPlaylist && source == "deezer" && DiscoverCatalog.isSelection(id)
    val chart = if (selection) DiscoverCatalog.chart(id) else null
    val scope = rememberCoroutineScope()
    val kind = if (isPlaylist) "playlist" else "album"
    var liked by remember { mutableStateOf(false) }
    val list = rememberLazyListState()
    val context = LocalContext.current
    Loaded(state) { album ->
        AnnounceTop(album.tracks)
        val tint = lerp(chart?.let { hex(it.hexes[1]) } ?: rememberCoverColor(album.coverUrl), Color.Black, 0.35f)
        val tintEnd = with(LocalDensity.current) { 900.dp.toPx() }
        val count = "${album.tracks.size} titre${if (album.tracks.size > 1) "s" else ""}"
        Box(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(tint, Color.Black), endY = tintEnd))) {
            LazyColumn(Modifier.fillMaxSize(), list, contentPadding = PaddingValues(bottom = 28.dp)) {
                item {
                    val still: @Composable BoxScope.() -> Unit = { AsyncImage(album.coverUrl, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop); if (!isPlaylist) MotionCover(source, id, Modifier.fillMaxSize()) }
                    Poster(list, Modifier.aspectRatio(if (selection) 1f / 1.22f else 1f / 1.12f), 0.6f, if (selection) ({ SelectionBackdrop(id, album) }) else still, breathes = !selection) {
                        TopShade()
                        Column(Modifier.align(Alignment.BottomCenter).padding(horizontal = 24.dp, vertical = 8.dp).reveal(0), horizontalAlignment = Alignment.CenterHorizontally) {
                            if (chart != null) ChartTitle(chart)
                            else if (selection) FitText(album.title, 44f, FontWeight.ExtraBold, tracking = -1.4f, align = TextAlign.Center, maxLines = 3, min = 0.6f)
                            else Text(album.shownTitle, style = Typo.largeTitle.copy(fontSize = 28.sp), fontFamily = DisplayFamily, color = Color.White, textAlign = TextAlign.Center, maxLines = 3, overflow = TextOverflow.Ellipsis)
                            if (album.artist.isNotBlank()) Box {
                                // Album en commun : on choisit la page à ouvrir.
                                val people = album.artists.filter { it.sourceId != null }
                                var choosing by remember { mutableStateOf(false) }
                                Text(
                                    album.artistLine, style = Typo.body.copy(fontSize = 19.sp), color = Color.White.copy(alpha = 0.85f), textAlign = TextAlign.Center, maxLines = 2, overflow = TextOverflow.Ellipsis,
                                    modifier = Modifier.padding(top = 6.dp).clickable(enabled = album.artistSourceId != null) { if (people.size > 1) choosing = true else nav.artist(album.source, album.artistSourceId!!) },
                                )
                                DropdownMenu(choosing, { choosing = false }) { people.forEach { a -> DropdownMenuItem({ Text(a.name) }, { choosing = false; nav.artist(album.source, a.sourceId!!) }) } }
                            }
                            val type = if (isPlaylist) "Playlist" else if (album.tracks.size > 1 || (album.trackCount ?: 0) > 1) "Album" else "Single"
                            Text(listOfNotNull(type, album.year, if (album.upcoming == true) "Sortie ${releaseDay(album.releaseDate)}" else null).joinToString(" · "), style = Typo.rowSubtitle, color = Tone.secondary, modifier = Modifier.padding(top = 6.dp))
                        }
                    }
                }
                item {
                    Row(Modifier.padding(horizontal = 20.dp, vertical = 16.dp).reveal(1), Arrangement.spacedBy(12.dp)) {
                        PillButton("Lecture", { PlayerManager.play(album.tracks, 0, album.shownTitle) }, Modifier.weight(1f), icon = Icons.Filled.PlayArrow, enabled = album.tracks.isNotEmpty())
                        PillButton("Aléatoire", { PlayerManager.playShuffled(album.tracks, album.shownTitle) }, Modifier.weight(1f), icon = Icons.Filled.Shuffle, secondary = true, enabled = album.tracks.isNotEmpty())
                    }
                }
                itemsIndexed(album.tracks) { i, t ->
                    TrackRow(t, { PlayerManager.play(album.tracks, i, album.shownTitle) }, Modifier.reveal(minOf(i, 6) + 1), number = i + 1, showCover = isPlaylist, onArtist = nav::artist, onAlbum = nav::album)
                }
                item {
                    val minutes = album.tracks.sumOf { it.durationSeconds ?: 0 } / 60
                    Column(Modifier.padding(horizontal = 20.dp, vertical = 16.dp)) {
                        Text(listOfNotNull(album.year, count, "$minutes min").joinToString(" · "), style = Typo.rowSubtitle, color = Tone.secondary)
                        CircleButton(Icons.Rounded.Download, "Télécharger", { DownloadManager.enqueue(album.tracks) }, Modifier.padding(top = 12.dp))
                    }
                }
            }
            TopBar(album.shownTitle, list, 300.dp, nav.back) {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    PinButton(if (isPlaylist) Pin.playlist(source, id, album.shownTitle, album.coverUrl) else Pin.album(source, id, album.shownTitle, album.artistLine, album.coverUrl))
                    CircleButton(if (liked) Icons.Rounded.Check else Icons.Rounded.Add, if (liked) "Retirer de la bibliothèque" else "Ajouter à la bibliothèque", {
                        liked = !liked
                        scope.launch { runCatching { if (liked) SonaApi.addToLibrary(kind, source, id) else SonaApi.removeFromLibrary(kind, source, id) } }
                    })
                    CircleButton(Icons.Rounded.Share, "Partager", { createAndShare(scope, context, kind, source, id) })
                }
            }
        }
    }
}
