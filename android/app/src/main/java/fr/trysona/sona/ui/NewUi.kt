package fr.trysona.sona.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import fr.trysona.sona.net.Album
import fr.trysona.sona.net.RadioGroup
import fr.trysona.sona.net.SonaApi
import fr.trysona.sona.net.asAlbum
import fr.trysona.sona.net.releases
import fr.trysona.sona.player.DiscoverCatalog
import fr.trysona.sona.player.DiscoverStore
import fr.trysona.sona.player.Genre
import fr.trysona.sona.player.HomeStore
import fr.trysona.sona.player.Selection
import fr.trysona.sona.player.Station
import fr.trysona.sona.player.StationLauncher
import fr.trysona.sona.player.StationSource
import fr.trysona.sona.player.albums
import fr.trysona.sona.player.artistsOf
import fr.trysona.sona.player.station
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch

private class Feature(val selection: Selection, val overline: String, val subtitle: String)

private val features = listOf(
    Feature(DiscoverCatalog.friday, "Playlist mise à jour", "Toutes les sorties, chaque vendredi"),
    Feature(DiscoverCatalog.actuRap, "Playlist mise à jour", "Le rap français du moment"),
    Feature(Selection("3272614282", "Rapstars"), "En ce moment", "Les têtes d'affiche du rap"),
    Feature(Selection("1189520191", "Bleu Blanc Hits"), "En ce moment", "Les hits français"),
)

private suspend fun loadNew(force: Boolean) = coroutineScope { (listOf(DiscoverCatalog.topFrance) + features.map { it.selection }).forEach { launch { DiscoverStore.load(it.id, force) } } }

/** Nouveautés : à la une, classements, titres du moment, sorties, genres (`NewView.swift`). */
@Composable
fun NewScreen(nav: Nav) {
    val albums by DiscoverStore.albums.collectAsStateCompat()
    var releases by remember { mutableStateOf<List<Album>>(emptyList()) }
    LaunchedEffect(Unit) { loadNew(false) }
    LaunchedEffect(Unit) { runCatching { SonaApi.releases() }.getOrNull()?.let { l -> releases = l.map { it.asAlbum }.distinctBy { it.id } } }
    val width = (LocalConfiguration.current.screenWidthDp - 40).coerceIn(260, 520).dp
    RootPage("Nouveautés", refresh = { loadNew(true) }) {
        item("une") {
            ShelfRow(Modifier.padding(bottom = Shelf.spacing)) {
                items(features, key = { it.selection.id }) { f ->
                    val album = albums[f.selection.id]
                    val names = album?.tracks.orEmpty().map { it.artist }.distinct().take(4)
                    WideCard(f.overline, f.selection.title, f.subtitle, if (names.isEmpty()) "" else "Avec ${names.joinToString(", ")}…", album?.tracks?.firstOrNull()?.coverUrl ?: album?.coverUrl, width) { nav.playlist("deezer", f.selection.id) }
                }
            }
        }
        item("classements") { ShelfSection("Les meilleurs titres") { ShelfRow { items(DiscoverCatalog.charts, key = { it.id }) { ChartTile(it, nav) } } } }
        albums[DiscoverCatalog.topFrance.id]?.let { top ->
            item("titres") { ShelfSection("Titres du moment", { nav.playlist("deezer", DiscoverCatalog.topFrance.id) }) { SongPages(top.tracks.take(24), "Titres du moment", nav) } }
        }
        albums[DiscoverCatalog.friday.id]?.let { a ->
            item("semaine") { ShelfSection("Nouveautés de la semaine", { nav.playlist("deezer", DiscoverCatalog.friday.id) }) { AlbumRow(remember(a) { a.tracks.albums(24, onePerArtist = true) }, nav) } }
        }
        if (releases.isNotEmpty()) item("artistes") { ShelfSection("Chez tes artistes") { AlbumRow(releases, nav) } }
        albums[DiscoverCatalog.actuRap.id]?.let { a ->
            item("rap") { ShelfSection("Sorties récentes en rap", { nav.playlist("deezer", DiscoverCatalog.actuRap.id) }) { AlbumRow(remember(a) { a.tracks.albums(24, onePerArtist = true) }, nav) } }
        }
        item("genres") { ShelfSection("Parcourir par genre") { GenreGrid(nav) } }
    }
}

/** Les genres en tuiles de couleur (Nouveautés et Recherche). Figées : douze dessins animés à la fois videraient la batterie pour rien. */
@Composable
fun GenreGrid(nav: Nav) {
    Column(Modifier.padding(horizontal = Shelf.margin), Arrangement.spacedBy(Shelf.gap)) {
        DiscoverCatalog.genres.chunked(2).forEach { pair ->
            Row(horizontalArrangement = Arrangement.spacedBy(Shelf.gap)) {
                pair.forEach { g ->
                    Box(Modifier.weight(1f).height(112.dp).pressable { nav.open("genre|${g.id}") }.clip(RoundedCornerShape(12.dp))) {
                        LivingArt(g.motif, g.hexes.colors, Modifier.fillMaxSize(), moves = false)
                        Box(Modifier.fillMaxSize().background(Brush.verticalGradient(0.5f to Color.Transparent, 1f to Color.Black.copy(alpha = 0.35f))))
                        Text(g.title, Modifier.align(Alignment.BottomStart).padding(12.dp), fontSize = 16.sp, fontWeight = FontWeight.SemiBold, color = Color.White, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                }
            }
        }
    }
}

/** Un genre : sa station, ses playlists, ses titres et ses albums du moment. */
@Composable
fun GenreScreen(genre: Genre, nav: Nav) {
    val albums by DiscoverStore.albums.collectAsStateCompat()
    val main = genre.selections[0]
    LaunchedEffect(genre.id) { DiscoverStore.load(main.id) }
    LazyColumn(Modifier.fillMaxSize()) {
        item("carte") { StationCard(genre.station) }
        item("playlists") { ShelfSection("Playlists") { ShelfRow { items(genre.selections, key = { it.id }) { SelectionTile(it, nav) } } } }
        albums[main.id]?.let { a ->
            item("titres") { ShelfSection("Titres du moment", { nav.playlist("deezer", main.id) }) { SongPages(a.tracks.take(24), genre.title, nav) } }
            item("albums") { ShelfSection("Albums et singles") { AlbumRow(remember(a) { a.tracks.albums(24, onePerArtist = true) }, nav) } }
        }
    }
}

@Composable
private fun StationCard(station: Station) {
    val loading by StationLauncher.loadingId.collectAsStateCompat()
    Box(
        Modifier.padding(horizontal = Shelf.margin).padding(top = 8.dp, bottom = Shelf.spacing).fillMaxWidth().height(210.dp)
            .semantics(mergeDescendants = true) { contentDescription = "Lancer la station ${station.title}" }.pressable(scale = 0.98f) { StationLauncher.start(station) }.clip(RoundedCornerShape(Shelf.posterRadius)),
    ) {
        LivingArt(station.motif, station.hexes.colors, Modifier.fillMaxSize())
        Box(Modifier.fillMaxSize().background(Brush.verticalGradient(0.5f to Color.Transparent, 1f to Color.Black.copy(alpha = 0.45f))))
        Row(Modifier.align(Alignment.BottomStart).fillMaxWidth().padding(16.dp), verticalAlignment = Alignment.Bottom) {
            Column(Modifier.weight(1f)) {
                Text("Station de radio", fontSize = 14.sp, color = Color.White.copy(alpha = 0.85f))
                Text(station.title, fontSize = 20.sp, fontWeight = FontWeight.Bold, color = Color.White, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            Box(Modifier.size(44.dp).background(Color.White, CircleShape), Alignment.Center) { Icon(Icons.Rounded.PlayArrow, null, Modifier.size(28.dp), tint = Color.Black) }
        }
        ArtMark(20.dp, Modifier.align(Alignment.TopEnd).padding(14.dp))
        if (loading == station.id) LoadingVeil()
    }
}

/** Radio : tes stations, celles des humeurs, des genres et de tes artistes, et l'écoute à plusieurs (`RadioView.swift`). */
@Composable
fun RadioScreen(nav: Nav) {
    val home by HomeStore.state.collectAsStateCompat()
    val artists = remember(home.recent, home.library) { artistsOf(home.recent + home.library.mapNotNull { it.track }).filter { it.source == "deezer" }.take(12).map { it.station() } }
    var groups by remember { mutableStateOf(radioGroups) }
    LaunchedEffect(Unit) { if (groups.isEmpty()) runCatching { SonaApi.radioGroups() }.getOrNull()?.let { radioGroups = it; groups = it } }
    val loading by StationLauncher.loadingId.collectAsStateCompat()
    RootPage("Radio") {
        item("une") {
            ShelfRow(Modifier.padding(bottom = Shelf.spacing)) {
                item { StationPoster(DiscoverCatalog.mine, overline = "Rien que pour toi") }
                item { StationPoster(DiscoverCatalog.discovery) }
                items(DiscoverCatalog.moods.take(4), key = { it.id }) { StationPoster(it) }
            }
        }
        item("direct") { LiveCard(nav.party) }
        if (artists.isNotEmpty()) item("artistes") { ShelfSection("Les stations de tes artistes") { ShelfRow { items(artists, key = { it.id }) { StationTile(it) } } } }
        item("humeurs") { ShelfSection("Selon ton humeur") { ShelfRow { items(DiscoverCatalog.moods, key = { it.id }) { StationTile(it) } } } }
        item("genres") { ShelfSection("Par genre") { ShelfRow { items(DiscoverCatalog.genres, key = { it.id }) { StationTile(it.station) } } } }
        items(groups) { g ->
            ShelfSection(g.title) {
                ShelfRow {
                    items(g.radios) { r ->
                        val station = Station("radio-${r.id}", r.title, source = StationSource.Radio(r.id))
                        Box { RadioCard(r, Modifier.size(Shelf.tile)) { StationLauncher.start(station) }; if (loading == station.id) Box(Modifier.size(Shelf.tile).clip(RoundedCornerShape(16.dp))) { LoadingVeil() } }
                    }
                }
            }
        }
    }
}

private var radioGroups: List<RadioGroup> = emptyList()

/** L'écoute ensemble : le même son au même moment. */
@Composable
private fun LiveCard(onClick: () -> Unit) {
    Row(
        Modifier.padding(horizontal = Shelf.margin).padding(bottom = Shelf.spacing).fillMaxWidth().pressable(scale = 0.98f, onClick = onClick)
            .background(Tone.surface, RoundedCornerShape(Shelf.posterRadius)).padding(14.dp),
        Arrangement.spacedBy(14.dp), Alignment.CenterVertically,
    ) {
        Box(Modifier.size(48.dp).background(Tone.accent, CircleShape), Alignment.Center) { EqualizerBars(true, Modifier.size(22.dp, 20.dp)) }
        Column(Modifier.weight(1f)) {
            Text("Écouter à plusieurs", style = Typo.headline, color = Color.White)
            Text("Le même son au même moment, et on vote pour la suite.", style = Typo.rowSubtitle, color = Tone.secondary)
        }
        Icon(Icons.Rounded.ChevronRight, null, tint = Tone.tertiary)
    }
}
