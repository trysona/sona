package fr.trysona.sona.ui

import androidx.compose.material.icons.rounded.Person
import androidx.compose.foundation.gestures.snapping.SnapPosition
import androidx.compose.foundation.gestures.snapping.rememberSnapFlingBehavior
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.rounded.Devices
import androidx.compose.material.icons.rounded.DirectionsCar
import androidx.compose.material.icons.rounded.Mic
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.unit.sp
import fr.trysona.sona.net.ExclusiveGroups
import fr.trysona.sona.net.ExclusiveStore
import fr.trysona.sona.net.playlists
import fr.trysona.sona.net.releases
import fr.trysona.sona.net.upcomingReleases
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.Explore
import androidx.compose.material.icons.rounded.Groups
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import coil3.compose.AsyncImage
import fr.trysona.sona.net.RadioStation
import fr.trysona.sona.net.SonaApi
import fr.trysona.sona.net.Track
import fr.trysona.sona.net.mixes
import fr.trysona.sona.net.recentPlays
import fr.trysona.sona.player.PlayerManager
import kotlinx.coroutines.launch

/** Accueil, dans l'ordre de `HomeView.swift` : reprise, mix, exclus, sorties, raccourcis, playlists, écoutes, radios, artistes, titres. */
@Composable
fun HomeScreen(nav: Nav) {
    val scope = rememberCoroutineScope()
    val recent by load(Unit) { runCatching { SonaApi.recentPlays(30) }.getOrDefault(emptyList()) }
    val mixes by load(Unit) { runCatching { SonaApi.mixes() }.getOrDefault(emptyList()) }
    val radios by load(Unit) { runCatching { SonaApi.radioGroups() }.getOrDefault(emptyList()) }
    val exclusives by load(Unit) { runCatching { ExclusiveStore.all() }.getOrDefault(emptyList()) }
    val releases by load(Unit) { runCatching { SonaApi.releases() }.getOrDefault(emptyList()) }
    val soon by load(Unit) { runCatching { SonaApi.upcomingReleases() }.getOrDefault(emptyList()) }
    val playlists by load(Unit) { runCatching { SonaApi.playlists() }.getOrDefault(emptyList()) }
    val artists by load(Unit) { runCatching { SonaApi.library("artist", 0, 20).items }.getOrDefault(emptyList()) }
    val library by load(Unit) { runCatching { SonaApi.library("track", 0, 20).items.mapNotNull { it.track } }.getOrDefault(emptyList()) }
    fun <T> list(l: Load<List<T>>): List<T> = (l as? Load.Done)?.value.orEmpty()
    val tracks = list(recent).mapNotNull { it.track }.distinctBy { it.id }
    androidx.compose.runtime.LaunchedEffect(recent, mixes) {
        if (tracks.isNotEmpty()) fr.trysona.sona.system.WidgetFeed.keep(recent = tracks)
        if (list(mixes).isNotEmpty()) fr.trysona.sona.system.WidgetFeed.keep(mixes = list(mixes))
    }
    fun radio(r: RadioStation) { scope.launch { runCatching { PlayerManager.playStation(r.title) { SonaApi.radioTracks(r.id) } } } }

    LazyColumn(Modifier.fillMaxSize().statusBarsPadding(), contentPadding = PaddingValues(bottom = 32.dp)) {
        item {
            ScreenHeader("Écouter") {
                CircleButton(Icons.Rounded.Devices, "Appareils", { nav.open("devices") }, size = 42.dp)
                CircleButton(Icons.Rounded.Person, "Compte et réglages", nav.settings, size = 42.dp)
            }
        }
        if (recent == Load.Loading) item { Skeleton(Modifier.height(480.dp)) }
        if (tracks.isNotEmpty()) item("ahead") { AnnounceTop(tracks) }
        tracks.firstOrNull()?.let { t -> item("hero") { Box(Modifier.reveal(0)) { HeroCard(t) { PlayerManager.play(tracks, 0, "Écoutés récemment") } } } }
        if (list(mixes).isNotEmpty()) section("picks", "Faits pour toi", 0) {
            Carousel {
                items(list(mixes)) { m -> PickCard("Mix", m.title, m.subtitle, m.covers.firstOrNull()) { PlayerManager.play(m.tracks, 0, m.title) } }
            }
        }
        if (tracks.size > 1) {
            section("recent", "Écouté récemment", 1) { Carousel { itemsIndexed(tracks.drop(1).take(14)) { i, t -> OverlayCard(t.title, t.coverUrl) { PlayerManager.play(tracks, i + 1, "Écoutés récemment") } } } }
        }
        list(exclusives).takeIf { it.isNotEmpty() }?.let { l ->
            item("exclus") { Box(Modifier.reveal(1).padding(top = 28.dp)) { ExclusivesPoster(l, nav) } }
            item("exclusArtists") {
                val groups = remember(l) { ExclusiveGroups.of(l).sortedByDescending { it.tracks.size }.take(12) }
                Box(Modifier.padding(top = 18.dp)) { Carousel { items(groups) { g -> GroupCard(g, Modifier.carouselItem().width(128.dp)) { nav.open(g) } } } }
            }
            section("exclusLast", "Derniers exclus", 1) { Carousel { itemsIndexed(l.take(20)) { i, t -> Tile(t.title, t.artistLine, t.coverUrl, width = 150.dp) { PlayerManager.play(l, i, "Exclus") } } } }
        }
        list(soon).takeIf { it.isNotEmpty() }?.let { l ->
            section("soon", "Bientôt", 1) { Carousel { items(l) { a -> Tile(a.title, listOfNotNull(a.artist, a.releaseDate).joinToString(" · "), a.coverUrl, width = 150.dp, zoomKey = "album:${a.source}:${a.sourceId}") { nav.album(a.source, a.sourceId) } } } }
        }
        list(releases).takeIf { it.isNotEmpty() }?.let { l ->
            section("releases", "Nouvelles sorties", 1) { Carousel { items(l) { r -> Tile(r.title, "${r.artist} · ${r.ageLabel}", r.coverUrl, width = 150.dp, zoomKey = "album:${r.source}:${r.sourceId}") { nav.album(r.source, r.sourceId) } } } }
        }
        item("quick") {
            Column(Modifier.reveal(1).padding(horizontal = 20.dp).padding(top = 24.dp), Arrangement.spacedBy(10.dp)) {
                Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    Quick(Icons.Rounded.Explore, "Découvrir", Modifier.weight(1f)) { nav.open("discover") }
                    Quick(Icons.Rounded.Groups, "Écoute ensemble", Modifier.weight(1f), nav.party)
                }
                Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    Quick(Icons.Rounded.Mic, "Reconnaître un titre", Modifier.weight(1f)) { nav.open("recognize") }
                    Quick(Icons.Rounded.DirectionsCar, "Mode voiture", Modifier.weight(1f)) { nav.open("car") }
                }
            }
        }
        list(playlists).takeIf { it.isNotEmpty() }?.let { l ->
            section("playlists", "Tes playlists", 1) { Carousel { items(l) { p -> Tile(p.name, nb(p.trackCount, "titre"), p.coverUrl ?: p.covers.firstOrNull(), width = 150.dp, zoomKey = "mine:${p.id}") { nav.userPlaylist(p.id) } } } }
        }
        list(radios).forEach { g ->
            section("radio:${g.title}", g.title, 2) { Carousel { items(g.radios) { r -> RadioCard(r, Modifier.carouselItem().size(150.dp)) { radio(r) } } } }
        }
        list(artists).takeIf { it.isNotEmpty() }?.let { l ->
            section("artists", "Tes artistes", 3) { Carousel { items(l) { a -> Tile(a.title, null, a.coverUrl, circle = true, width = 110.dp, zoomKey = "artist:${a.source}:${a.sourceId}") { nav.artist(a.source, a.sourceId) } } } }
        }
        list(library).takeIf { it.isNotEmpty() }?.let { l ->
            // Façon « Best New Songs » : des colonnes de quatre titres qu'on fait défiler.
            section("library", "Tes titres", 4) {
                Carousel {
                    itemsIndexed(l.chunked(4)) { column, four ->
                        Column(Modifier.width(320.dp), Arrangement.spacedBy(4.dp)) {
                            four.forEachIndexed { row, t -> SongPill(t) { PlayerManager.play(l, column * 4 + row, "Bibliothèque") } }
                        }
                    }
                }
            }
        }
    }
}

private fun LazyListScope.section(key: String, title: String, index: Int, content: @Composable () -> Unit) =
    item(key) { Column(Modifier.reveal(index)) { SectionTitle(title); content() } }

@Composable
private fun Quick(icon: ImageVector, title: String, modifier: Modifier, onClick: () -> Unit) {
    Row(modifier.height(54.dp).pressable(scale = 0.97f, onClick = onClick).clip(RoundedCornerShape(16.dp)).background(Tone.surfaceStrong).padding(horizontal = 14.dp), verticalAlignment = Alignment.CenterVertically) {
        Icon(icon, null, Modifier.size(20.dp), tint = Color.White)
        Text(title, style = Typo.rowTitle.copy(fontSize = 14.sp), color = Color.White, maxLines = 2, modifier = Modifier.padding(start = 10.dp))
    }
}

/** Rangée horizontale qui s'arrête sur une vignette, comme `Carousel`. */
@Composable
internal fun Carousel(content: LazyListScope.() -> Unit) {
    val state = rememberLazyListState()
    LazyRow(state = state, flingBehavior = rememberSnapFlingBehavior(state, SnapPosition.Start), contentPadding = PaddingValues(horizontal = 20.dp), horizontalArrangement = Arrangement.spacedBy(14.dp), content = content)
}

/** La pochette en grand, fondue dans un voile sombre, titre et bouton lecture posés dessus. */
@Composable
private fun HeroCard(track: Track, onPlay: () -> Unit) {
    val s by PlayerManager.state.collectAsStateCompat()
    val playingIt = s.current?.id == track.id && s.playing
    Box(
        Modifier.padding(horizontal = 20.dp).fillMaxWidth().height(300.dp)
            .pressable(scale = 0.97f) { if (s.current?.id == track.id) PlayerManager.togglePlayPause() else onPlay() }
            .clip(RoundedCornerShape(20.dp)).background(Tone.surface),
    ) {
        AsyncImage(track.coverUrl, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
        Box(Modifier.fillMaxSize().background(Brush.verticalGradient(0.35f to Color.Transparent, 0.7f to Color.Black.copy(alpha = 0.55f), 1f to Color.Black.copy(alpha = 0.92f))))
        Row(Modifier.align(Alignment.BottomStart).padding(18.dp), verticalAlignment = Alignment.Bottom) {
            Column(Modifier.weight(1f).padding(end = 14.dp)) {
                Text("REPRENDRE", style = Typo.caption.copy(letterSpacing = 1.5.sp), color = Color.White.copy(alpha = 0.6f))
                Text(track.title, style = Typo.largeTitle, fontFamily = DisplayFamily, color = Color.White, maxLines = 2, overflow = TextOverflow.Ellipsis)
                Text(track.artistLine, style = Typo.body, color = Color.White.copy(alpha = 0.75f), maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            Box(Modifier.size(56.dp).background(Color.White, CircleShape), Alignment.Center) {
                PlayPauseIcon(playingIt, 32.dp, Color.Black)
            }
        }
    }
}

/** Grande carte haute : la pochette, une étiquette et le nom posés dessus. */
@Composable
private fun PickCard(label: String, title: String, subtitle: String, imageUrl: String?, onClick: () -> Unit) {
    Box(Modifier.carouselItem().size(208.dp, 276.dp).pressable(scale = 0.97f, onClick = onClick).clip(RoundedCornerShape(20.dp)).background(Tone.surfaceStrong)) {
        AsyncImage(imageUrl, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
        Box(Modifier.fillMaxSize().background(Brush.verticalGradient(0.45f to Color.Transparent, 1f to Color.Black.copy(alpha = 0.9f))))
        Column(Modifier.align(Alignment.BottomStart).padding(14.dp)) {
            Text(label, style = Typo.caption, color = Color.White.copy(alpha = 0.7f))
            Text(title, style = Typo.headline, color = Color.White, maxLines = 2, overflow = TextOverflow.Ellipsis)
            Text(subtitle, style = Typo.rowSubtitle.copy(fontSize = 13.sp), color = Color.White.copy(alpha = 0.75f), maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

/** Vignette carrée avec son titre posé dessus. */
@Composable
private fun OverlayCard(title: String, imageUrl: String?, onClick: () -> Unit) {
    Box(Modifier.carouselItem().size(144.dp).pressable(onClick = onClick).clip(RoundedCornerShape(16.dp)).background(Tone.surfaceStrong)) {
        AsyncImage(imageUrl, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
        Box(Modifier.fillMaxSize().background(Brush.verticalGradient(0.55f to Color.Transparent, 1f to Color.Black.copy(alpha = 0.85f))))
        Text(title, style = Typo.rowSubtitle, color = Color.White, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.align(Alignment.BottomStart).padding(10.dp))
    }
}

/** Une ligne de titre dans sa propre carte arrondie. */
@Composable
private fun SongPill(track: Track, onClick: () -> Unit) {
    Row(Modifier.fillMaxWidth().height(58.dp).pressable(scale = 0.98f, onClick = onClick).clip(RoundedCornerShape(14.dp)).background(Tone.surface).padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        Artwork(track.coverUrl, 42.dp)
        Column(Modifier.weight(1f).padding(horizontal = 12.dp)) {
            Text(track.title, style = Typo.rowSubtitle, color = Color.White, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(track.artistLine, style = Typo.caption.copy(fontWeight = androidx.compose.ui.text.font.FontWeight.Normal), color = Tone.secondary, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        Text(track.durationLabel, style = Typo.caption.copy(fontFeatureSettings = "tnum"), color = Tone.tertiary)
    }
}

/** Une radio : sa cover dessinée (voir [RadioArt]). */
@Composable
fun RadioCard(radio: RadioStation, modifier: Modifier = Modifier, onClick: () -> Unit) =
    RadioArt(radio, modifier.aspectRatio(1f).semantics { contentDescription = "Radio ${radio.title}" }.pressable(onClick = onClick).clip(RoundedCornerShape(16.dp)))
