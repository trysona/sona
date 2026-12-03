package fr.trysona.sona.ui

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
import androidx.compose.material.icons.rounded.Explore
import androidx.compose.material.icons.rounded.Groups
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import coil3.compose.AsyncImage
import fr.trysona.sona.net.Mix
import fr.trysona.sona.net.RadioStation
import fr.trysona.sona.net.SonaApi
import fr.trysona.sona.net.Track
import fr.trysona.sona.net.mixes
import fr.trysona.sona.net.recentPlays
import fr.trysona.sona.player.PlayerManager
import kotlinx.coroutines.launch

/** Accueil, comme `HomeView.swift` : le dernier titre en grand, les mix, les écoutes récentes, les radios. */
@Composable
fun HomeScreen(nav: Nav) {
    val scope = rememberCoroutineScope()
    val recent by load(Unit) { runCatching { SonaApi.recentPlays(30) }.getOrDefault(emptyList()) }
    val mixes by load(Unit) { runCatching { SonaApi.mixes() }.getOrDefault(emptyList()) }
    val radios by load(Unit) { runCatching { SonaApi.radioGroups() }.getOrDefault(emptyList()) }
    val tracks = (recent as? Load.Done)?.value?.mapNotNull { it.track }?.distinctBy { it.id }.orEmpty()
    fun radio(r: RadioStation) { scope.launch { runCatching { PlayerManager.playStation(r.title) { SonaApi.radioTracks(r.id) } } } }

    LazyColumn(Modifier.fillMaxSize().statusBarsPadding(), contentPadding = PaddingValues(bottom = 32.dp)) {
        item {
            ScreenHeader("Écouter") {
                CircleButton(Icons.Rounded.Explore, "Découvrir", { nav.open("discover") })
                CircleButton(Icons.Rounded.Groups, "Écoute ensemble", nav.party)
                CircleButton(Icons.Rounded.Settings, "Réglages", nav.settings)
            }
        }
        tracks.firstOrNull()?.let { t -> item { HeroCard(t) { PlayerManager.play(tracks, 0, "Écouté récemment") } } }
        if (recent == Load.Loading) item { Skeleton(Modifier.height(480.dp)) }
        (mixes as? Load.Done)?.value?.takeIf { it.isNotEmpty() }?.let { list ->
            item { SectionTitle("Faits pour toi") }
            item { Carousel { items(list) { m -> MixCard(m) { PlayerManager.play(m.tracks, 0, m.title) } } } }
        }
        if (tracks.size > 1) {
            item { SectionTitle("Écouté récemment") }
            item { Carousel { itemsIndexed(tracks.drop(1).take(14)) { i, t -> Tile(t.title, t.artist, t.coverUrl, width = 132.dp) { PlayerManager.play(tracks, i + 1, "Écouté récemment") } } } }
        }
        (radios as? Load.Done)?.value?.forEach { g ->
            item { SectionTitle(g.title) }
            item { Carousel { items(g.radios) { r -> RadioCard(r, Modifier.size(148.dp)) { radio(r) } } } }
        }
    }
}

@Composable
private fun Carousel(content: androidx.compose.foundation.lazy.LazyListScope.() -> Unit) =
    LazyRow(contentPadding = PaddingValues(horizontal = 20.dp), horizontalArrangement = Arrangement.spacedBy(14.dp), content = content)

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
                Text(track.title, style = Typo.largeTitle, fontFamily = DisplayFamily, color = Color.White, maxLines = 2, overflow = TextOverflow.Ellipsis)
                Text(track.artist, style = Typo.body, color = Color.White.copy(alpha = 0.75f), maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            Box(Modifier.size(56.dp).background(Color.White, CircleShape), Alignment.Center) {
                Icon(if (playingIt) Icons.Rounded.Pause else Icons.Rounded.PlayArrow, "Lecture/pause", Modifier.size(32.dp), tint = Color.Black)
            }
        }
    }
}

/** Un mix : sa pochette, son nom posé dessus. */
@Composable
private fun MixCard(mix: Mix, onClick: () -> Unit) {
    Column(Modifier.width(216.dp).pressable(onClick = onClick)) {
        Box(Modifier.size(216.dp).clip(RoundedCornerShape(16.dp)).background(Tone.surfaceStrong)) {
            AsyncImage(mix.covers.firstOrNull(), null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
            Box(Modifier.fillMaxSize().background(Brush.verticalGradient(0.45f to Color.Transparent, 1f to Color.Black.copy(alpha = 0.88f))))
            Text(mix.title, style = Typo.title, fontFamily = DisplayFamily, color = Color.White, maxLines = 2, modifier = Modifier.align(Alignment.BottomStart).padding(start = 14.dp, end = 62.dp, bottom = 14.dp))
            Box(Modifier.align(Alignment.BottomEnd).padding(12.dp).size(40.dp).background(Color.White, CircleShape), Alignment.Center) {
                Icon(Icons.Rounded.PlayArrow, "Lire", Modifier.size(26.dp), tint = Color.Black)
            }
        }
        Text(mix.subtitle, style = Typo.rowSubtitle, color = Tone.secondary, maxLines = 2, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 8.dp))
    }
}

/** Une radio : l'image du genre et son nom dessus. */
@Composable
fun RadioCard(radio: RadioStation, modifier: Modifier = Modifier, onClick: () -> Unit) {
    Box(modifier.aspectRatio(1f).pressable(onClick = onClick).clip(RoundedCornerShape(16.dp)).background(Tone.surfaceStrong)) {
        AsyncImage(radio.pictureUrl, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
        Box(Modifier.fillMaxSize().background(Brush.verticalGradient(0.4f to Color.Transparent, 1f to Color.Black.copy(alpha = 0.8f))))
        Text(radio.title, style = Typo.headline, color = Color.White, maxLines = 2, modifier = Modifier.align(Alignment.BottomStart).padding(12.dp))
    }
}
