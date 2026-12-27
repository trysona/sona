package fr.trysona.sona.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.background
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import fr.trysona.sona.net.Album
import fr.trysona.sona.net.ClipsHome
import fr.trysona.sona.net.ExclusiveGroups
import fr.trysona.sona.net.ExclusiveStore
import fr.trysona.sona.net.RadioStation
import fr.trysona.sona.net.SonaApi
import fr.trysona.sona.net.SonadumpInfo
import fr.trysona.sona.net.Track
import fr.trysona.sona.net.asAlbum
import fr.trysona.sona.net.clipsHome
import fr.trysona.sona.net.mixes
import fr.trysona.sona.net.playlists
import fr.trysona.sona.net.recentPlays
import fr.trysona.sona.net.releases
import fr.trysona.sona.net.smartPlaylist
import fr.trysona.sona.net.sonadumpInfo
import fr.trysona.sona.net.upcomingReleases
import fr.trysona.sona.player.ArtistSummary
import fr.trysona.sona.player.DiscoverCatalog
import fr.trysona.sona.player.HomeStore
import fr.trysona.sona.player.albums
import fr.trysona.sona.player.artistsOf
import fr.trysona.sona.player.station
import fr.trysona.sona.system.WidgetFeed
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update

/** Ouvre un clip par-dessus toute l'appli. */
val LocalOpenClip = compositionLocalOf<(Track) -> Unit> { {} }

/** Ce qui change souvent et ne se garde pas d'une ouverture à l'autre ; il survit au changement d'onglet. */
internal data class Extras(
    val releases: List<Album> = emptyList(), val soon: List<Album> = emptyList(), val exclusives: List<Track> = emptyList(),
    val clips: List<Track> = emptyList(), val year: SonadumpInfo? = null, val at: Long = 0,
)

object HomeFeed {
    private val _extras = MutableStateFlow(Extras())
    internal val extras: StateFlow<Extras> = _extras

    private suspend fun <T> quiet(block: suspend () -> T): T? = try { block() } catch (e: kotlinx.coroutines.CancellationException) { throw e } catch (_: Exception) { null }

    /** Chaque rangée se met à jour dès que sa réponse arrive ; ce qui échoue garde ce qu'on montrait. */
    suspend fun load(force: Boolean = false) = coroutineScope {
        if (!force && System.currentTimeMillis() - _extras.value.at < 300_000) return@coroutineScope
        _extras.update { it.copy(at = System.currentTimeMillis()) }
        val jobs = listOf(
            async { quiet { SonaApi.recentPlays(80) }?.mapNotNull { it.track }?.distinctBy { it.id }?.let { l -> HomeStore.keep { it.copy(recent = l) }; if (l.isNotEmpty()) WidgetFeed.keep(recent = l) } },
            async { quiet { SonaApi.mixes() }?.filter { it.tracks.isNotEmpty() }?.let { l -> HomeStore.keep { it.copy(mixes = l) }; if (l.isNotEmpty()) WidgetFeed.keep(mixes = l) } },
            async { quiet { SonaApi.library("track", 0, 24).items }?.let { l -> HomeStore.keep { it.copy(library = l) } } },
            async { quiet { SonaApi.playlists() }?.filter { !it.importing }?.let { l -> HomeStore.keep { it.copy(playlists = l) } } },
            async { quiet { SonaApi.releases() }?.let { l -> _extras.update { it.copy(releases = l.map { r -> r.asAlbum }.distinctBy { a -> a.id }) } } },
            async { quiet { SonaApi.upcomingReleases() }?.let { l -> _extras.update { it.copy(soon = l.distinctBy { a -> a.id }) } } },
            async { quiet { ExclusiveStore.all() }?.let { l -> _extras.update { it.copy(exclusives = l) } } },
            async { quiet { SonaApi.clipsHome() }?.let { h -> _extras.update { it.copy(clips = pick(h)) } } },
            async { quiet { SonaApi.sonadumpInfo() }?.let { d -> _extras.update { it.copy(year = d) } } },
        )
        jobs.forEach { it.await() }
        // Rien n'est arrivé (hors ligne) : la prochaine ouverture réessaie.
        if (_extras.value.year == null && _extras.value.releases.isEmpty()) _extras.update { it.copy(at = 0) }
    }

    /** Tes titres en clip d'abord, puis les nouvelles sorties, puis ce qui tourne sur Sona. */
    private fun pick(h: ClipsHome): List<Track> =
        listOf("yours", "new", "trending").firstNotNullOfOrNull { id -> h.sections.firstOrNull { it.id == id }?.items?.takeIf { it.isNotEmpty() } }.orEmpty().map { it.track }.distinctBy { it.id }.take(12)

    /** Déconnexion : rien de ce compte ne reste. */
    fun forget() { _extras.value = Extras() }
}

/** Accueil, dans l'ordre de `HomeView.swift`. */
@Composable
fun HomeScreen(nav: Nav) {
    val s by HomeStore.state.collectAsStateCompat()
    val x by HomeFeed.extras.collectAsStateCompat()
    LaunchedEffect(Unit) { HomeFeed.load() }
    val recent = remember(s.recent) { s.recent.albums() }
    val artists = remember(s.recent, s.library) { artistsOf(s.recent + s.library.mapNotNull { it.track }) }
    val fans = remember(artists) { artists.filter { it.source == "deezer" }.take(3) }
    val mood = DiscoverCatalog.mood()
    val openClip = LocalOpenClip.current

    RootPage("Accueil", refresh = { HomeFeed.load(force = true) }) {
        item("reprise") { ConnectResume() }
        item("pour-toi") {
            ShelfSection("Pour toi") {
                ShelfRow {
                    recent.firstOrNull()?.let { a -> item("recent-1") { AlbumPoster("Écouter à nouveau", a, nav, Modifier.animateItem()) } }
                    item("decouverte") { StationPoster(DiscoverCatalog.discovery, Modifier.animateItem()) }
                    item("humeur") { StationPoster(mood, Modifier.animateItem(), "Humeur du moment") }
                    x.releases.firstOrNull()?.let { a -> item("nouveaute") { AlbumPoster("Nouveauté", a, nav, Modifier.animateItem()) } }
                    item("station") { StationPoster(DiscoverCatalog.mine, Modifier.animateItem()) }
                    recent.getOrNull(1)?.let { a -> item("recent-2") { AlbumPoster("Écouter à nouveau", a, nav, Modifier.animateItem()) } }
                }
            }
        }
        if (recent.isNotEmpty()) item("recents") { ShelfSection("Écoutés récemment", { nav.open("recents") }) { AlbumRow(recent, nav) } }
        if (x.releases.isNotEmpty()) item("sorties") { ShelfSection("Nouveautés de tes artistes") { AlbumRow(x.releases, nav) } }
        if (x.exclusives.isNotEmpty()) item("exclus") {
            val groups = remember(x.exclusives) { ExclusiveGroups.of(x.exclusives).sortedByDescending { it.tracks.size }.take(12) }
            Column(Modifier.padding(bottom = Shelf.spacing), Arrangement.spacedBy(18.dp)) {
                ExclusivesPoster(x.exclusives, nav)
                ShelfRow { items(groups) { g -> GroupCard(g, Modifier.width(128.dp)) { nav.open(g) } } }
            }
        }
        item("oublies") {
            AlbumShelf("forgotten", nav, { SonaApi.smartPlaylist("forgotten").albums() }) { ShelfHeader("À réécouter") { nav.open("smart|forgotten|À réécouter") } }
        }
        fans.getOrNull(0)?.let { fanShelf(it, nav) }
        item("stations") { ShelfSection("Tes stations") { ShelfRow { items(listOf(DiscoverCatalog.mine, DiscoverCatalog.discovery) + artists.filter { it.source == "deezer" }.take(8).map { it.station() }, key = { it.id }) { StationTile(it) } } } }
        recent.firstOrNull()?.let { a ->
            val seed = s.recent.firstOrNull { it.source == a.source && it.albumSourceId == a.sourceId }
            if (seed != null) item("semblable") {
                AlbumShelf("similar-${a.id}", nav, { SonaApi.djRadio(seed, listOf(seed.sourceId)).albums(without = setOf(a.id)) }) { SimilarHeader(a) { nav.album(a.source, a.sourceId) } }
            }
        }
        item("humeurs") { ShelfSection("Selon ton humeur") { ShelfRow { items(DiscoverCatalog.moods, key = { it.id }) { StationTile(it) } } } }
        if (s.mixes.isNotEmpty()) item("mixes") {
            ShelfSection("Tes playlists sur mesure") { ShelfRow { items(s.mixes, key = { it.id }) { m -> MixPoster(m, Modifier.zoom("mix:${m.id}", Shelf.posterRadius)) { nav.open("mix|${m.id}") } } } }
        }
        if (s.playlists.isNotEmpty()) item("playlists") {
            ShelfSection("Tes playlists", { nav.open("list|mine") }) {
                ShelfRow {
                    items(s.playlists.take(12), key = { it.id }) { p ->
                        ShelfTile(p.name, nb(p.trackCount, "titre"), onClick = { nav.userPlaylist(p.id) }) { PlaylistArt(p, Modifier.zoom("mine:${p.id}", Shelf.radius)) }
                    }
                }
            }
        }
        item("annee") {
            val y = x.year
            if (y?.available == true) YearCard("Ton année", "${y.year}", "Tes titres, tes artistes et tes minutes : ton bilan est prêt.") { nav.open("recap|year|${y.offset}") }
            else YearCard("Le meilleur de l'année", DiscoverCatalog.YEAR, DiscoverCatalog.bestOfYear.title) { nav.playlist("deezer", DiscoverCatalog.bestOfYear.id) }
        }
        fans.getOrNull(1)?.let { fanShelf(it, nav) }
        if (x.clips.isNotEmpty()) item("clips") { ShelfSection("Clips") { ShelfRow { items(x.clips, key = { it.id }) { t -> ClipTile(t) { openClip(t) } } } } }
        if (x.soon.isNotEmpty()) item("bientot") { ShelfSection("Bientôt") { ShelfRow { items(x.soon, key = { it.id }) { a -> AlbumTile(a, nav, subtitle = listOf(a.artistLine, dayLabel(a.releaseDate)).filter { it.isNotBlank() }.joinToString(" · ")) } } } }
        genreShelf("rapfr", nav)
        fans.getOrNull(2)?.let { fanShelf(it, nav) }
        genreShelf("sport", nav, "S'entraîner")
        genreShelf("fete", nav, "Faire la fête")
        if (artists.isNotEmpty()) item("artistes") {
            ShelfSection("Tes artistes", { nav.open("list|artist") }) { ShelfRow { items(artists.take(20), key = { it.id }) { a -> ArtistBubble(a) { nav.artist(a.source, a.artistSourceId) } } } }
        }
        val mine = s.library.mapNotNull { it.track }
        if (mine.isNotEmpty()) item("titres") { ShelfSection("Tes titres", { nav.open("list|track") }) { SongPages(mine, "Bibliothèque", nav) } }
    }
}

/** Les albums que passe la radio de l'artiste, sans les siens. */
private fun LazyListScope.fanShelf(artist: ArtistSummary, nav: Nav) = item("fans-${artist.id}") {
    AlbumShelf("fans-${artist.id}", nav, { SonaApi.artistRadio(artist.source, artist.artistSourceId).filter { it.artistSourceId != artist.artistSourceId }.albums() }) {
        ShelfHeader("Les fans de ${artist.name} écoutent") { nav.artist(artist.source, artist.artistSourceId) }
    }
}

private fun LazyListScope.genreShelf(id: String, nav: Nav, title: String? = null) {
    val genre = DiscoverCatalog.genre(id) ?: return
    item("genre-$id") { ShelfSection(title ?: genre.title, { nav.open("genre|$id") }) { ShelfRow { items(genre.selections, key = { it.id }) { SelectionTile(it, nav) } } } }
}

/** « 12 janvier » ; vide si la date manque. */
internal fun dayLabel(date: String?): String =
    runCatching { java.time.LocalDate.parse(date!!.take(10)).format(java.time.format.DateTimeFormatter.ofPattern("d MMMM", java.util.Locale.FRANCE)) }.getOrDefault("")

/** Un artiste : sa pochette dans un rond, son nom dessous. */
@Composable
private fun ArtistBubble(artist: ArtistSummary, onClick: () -> Unit) {
    Column(Modifier.width(112.dp).pressable(onClick = onClick), horizontalAlignment = Alignment.CenterHorizontally) {
        Artwork(artist.coverUrl, 112.dp, circle = true)
        Text(artist.name, Modifier.fillMaxWidth().padding(top = 8.dp), style = Typo.tileTitle, color = Color.White, textAlign = TextAlign.Center, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** Un clip : une image large, lancée plein écran. */
@Composable
private fun ClipTile(track: Track, onClick: () -> Unit) {
    Column(Modifier.width(250.dp).pressable(onClick = onClick)) {
        Box(Modifier.fillMaxWidth().aspectRatio(16f / 9f).clip(RoundedCornerShape(Shelf.radius)).background(Tone.surfaceStrong), Alignment.Center) {
            FillArt(track.coverUrl)
            Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.2f)))
            Box(Modifier.size(44.dp).background(Color.Black.copy(alpha = 0.55f), CircleShape), Alignment.Center) { Icon(Icons.Rounded.PlayArrow, null, Modifier.size(28.dp), tint = Color.White) }
        }
        Text(track.shownTitle, Modifier.padding(top = 7.dp), style = Typo.tileTitle, color = Tone.primary, maxLines = 1, overflow = TextOverflow.Ellipsis)
        Text(track.artistLine, style = Typo.tileSubtitle, color = Tone.secondary, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
fun RadioCard(radio: RadioStation, modifier: Modifier = Modifier, onClick: () -> Unit) =
    RadioArt(radio, modifier.aspectRatio(1f).semantics { contentDescription = "Radio ${radio.title}" }.pressable(onClick = onClick).clip(RoundedCornerShape(16.dp)))
