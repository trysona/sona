package fr.trysona.sona.ui

import androidx.compose.foundation.background
import androidx.compose.ui.draw.rotate
import androidx.compose.foundation.layout.requiredHeight
import androidx.compose.foundation.layout.requiredWidth
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Shuffle
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import coil3.compose.AsyncImage
import fr.trysona.sona.net.ARCHIVE_NAME
import fr.trysona.sona.net.ArchiveRelease
import fr.trysona.sona.net.ExclusiveGroup
import fr.trysona.sona.net.ExclusiveGroups
import fr.trysona.sona.net.ExclusiveRelease
import fr.trysona.sona.net.ExclusiveStore
import fr.trysona.sona.net.SonaApi
import fr.trysona.sona.net.Track
import fr.trysona.sona.net.archive
import fr.trysona.sona.player.PlayerManager

// MARK: - Exclus : la page, un artiste, une sortie, les archives

private fun count(n: Int, word: String) = "$n $word${if (n > 1) "s" else ""}"

/** « Lecture » et « Aléatoire » ; le haut de la liste est déjà annoncé au serveur. */
@Composable
private fun PlayRow(tracks: List<Track>, name: String, modifier: Modifier = Modifier) {
    AnnounceTop(tracks)
    Row(modifier.fillMaxWidth(), Arrangement.spacedBy(12.dp)) {
        PillButton("Lecture", { PlayerManager.play(tracks, 0, name) }, Modifier.weight(1f), icon = Icons.Filled.PlayArrow, enabled = tracks.isNotEmpty())
        PillButton("Aléatoire", { PlayerManager.playShuffled(tracks, name) }, Modifier.weight(1f), icon = Icons.Filled.Shuffle, secondary = true, enabled = tracks.isNotEmpty())
    }
}

/** Ouvre la page d'un artiste des exclus : la vraie s'il en a une, sinon celle bâtie sur ses titres. */
fun Nav.open(g: ExclusiveGroup) = if (g.hasCatalogPage) artist(g.source!!, g.artistId!!) else exclusive(g.key)

private fun ExclusiveGroup.zoomKey() = if (hasCatalogPage) "artist:$source:$artistId" else "exclu:$key"

@Composable
fun ExclusivesScreen(nav: Nav) {
    val state by load(Unit) { ExclusiveStore.all() }
    var byCount by rememberSaveable { mutableStateOf(false) }
    Column(Modifier.fillMaxSize()) {
        PageTitleBar("Exclus", nav)
        Loaded(state) { all ->
            if (all.isEmpty()) { EmptyState("Aucun exclu", "Les titres inédits ajoutés à la main apparaissent ici."); return@Loaded }
            val groups = remember(all, byCount) { ExclusiveGroups.of(all).let { g -> if (byCount) g.sortedByDescending { it.tracks.size } else g } }
            LazyVerticalGrid(
                GridCells.Adaptive(150.dp), contentPadding = PaddingValues(start = 20.dp, end = 20.dp, bottom = 28.dp),
                horizontalArrangement = Arrangement.spacedBy(14.dp), verticalArrangement = Arrangement.spacedBy(18.dp),
            ) {
                item(span = { GridItemSpan(maxLineSpan) }) {
                    Column {
                        Text("Des titres inédits, introuvables ailleurs : choisis un artiste pour voir ses exclus.", style = Typo.rowSubtitle, color = Tone.secondary)
                        PlayRow(all, "Exclus", Modifier.padding(top = 14.dp))
                    }
                }
                item(span = { GridItemSpan(maxLineSpan) }) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(count(groups.size, "artiste"), Modifier.weight(1f), style = Typo.rowSubtitle, color = Tone.tertiary)
                        Pills(listOf(false to "A–Z", true to "Plus d'exclus"), byCount, Modifier.width(232.dp)) { byCount = it }
                    }
                }
                items(groups, key = { it.key }) { g -> GroupCard(g, Modifier.animateItem()) { nav.open(g) } }
            }
        }
    }
}

/** Les exclus dans l'onglet Écouter : une affiche (tout lire, tout voir) sur un mur de pochettes en biais. */
@Composable
internal fun ExclusivesPoster(tracks: List<Track>, nav: Nav) {
    val covers = remember(tracks) { tracks.mapNotNull { it.coverUrl }.distinct().take(8) }
    val s = if (tracks.size > 1) "s" else ""
    Box(Modifier.padding(horizontal = 20.dp).fillMaxWidth().height(248.dp).pressable(scale = 0.98f) { nav.open("exclusives") }.clip(RoundedCornerShape(20.dp)).background(Tone.surface)) {
        BoxWithConstraints(Modifier.fillMaxSize()) {
            val side = maxWidth / 3
            Column(Modifier.align(Alignment.Center).requiredWidth(side * 4 + 24.dp).requiredHeight(side * 3 + 16.dp).rotate(-9f), Arrangement.spacedBy(8.dp)) {
                repeat(3) { row -> Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) { repeat(4) { i -> Artwork(covers.getOrNull((row * 4 + i + row) % covers.size.coerceAtLeast(1)), side, corner = 10.dp) } } }
            }
        }
        Box(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(Color.Black.copy(alpha = 0.25f), Color.Black.copy(alpha = 0.9f)))))
        Column(Modifier.fillMaxSize().padding(18.dp)) {
            Text("SEULEMENT SUR SONA", style = Typo.caption.copy(letterSpacing = 1.2.sp), color = Color.White.copy(alpha = 0.75f))
            Spacer(Modifier.weight(1f))
            Text("Exclus", style = Typo.hero, color = Color.White)
            Text("${tracks.size} titre$s inédit$s, introuvable$s ailleurs", style = Typo.rowSubtitle, color = Color.White.copy(alpha = 0.8f), maxLines = 1)
            Row(Modifier.padding(top = 14.dp), Arrangement.spacedBy(12.dp)) {
                PillButton("Tout lire", { PlayerManager.play(tracks, 0, "Exclus") }, Modifier.weight(1f), icon = Icons.Filled.PlayArrow)
                PillButton("Tout voir", { nav.open("exclusives") }, Modifier.weight(1f), secondary = true)
            }
        }
    }
}

@Composable
internal fun GroupCard(g: ExclusiveGroup, modifier: Modifier, onClick: () -> Unit) {
    Column(modifier.fillMaxWidth().pressable(onClick = onClick)) {
        Box(Modifier.zoom(g.zoomKey()).fillMaxWidth().aspectRatio(1f).clip(RoundedCornerShape(16.dp)).background(Tone.surfaceStrong)) {
            AsyncImage(g.cover, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
        }
        Text(g.label, style = Typo.rowTitle, color = Color.White, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 8.dp))
        Text((if (g.archive) "Archives · " else "") + count(g.tracks.size, "exclu"), style = Typo.rowSubtitle, color = Tone.secondary, maxLines = 1)
    }
}

/** Page à affiche commune aux exclus : image plein cadre, nom, lecture, puis le contenu. */
@Composable
private fun ExclusivePage(title: String, detail: String, cover: String?, tracks: List<Track>, playName: String, nav: Nav, content: LazyListScope.() -> Unit) {
    val list = rememberLazyListState()
    val tint = lerp(rememberCoverColor(cover), Color.Black, 0.35f)
    val end = with(LocalDensity.current) { 900.dp.toPx() }
    Box(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(tint, Color.Black), endY = end))) {
        LazyColumn(Modifier.fillMaxSize(), list, contentPadding = PaddingValues(bottom = 28.dp)) {
            item {
                Poster(cover, list, Modifier.aspectRatio(1f / 1.05f), solid = 0.6f) {
                    Box(Modifier.fillMaxWidth().height(150.dp).background(Brush.verticalGradient(listOf(Color.Black.copy(alpha = 0.45f), Color.Transparent))))
                    Column(Modifier.align(Alignment.BottomCenter).padding(horizontal = 24.dp, vertical = 8.dp).reveal(0), horizontalAlignment = Alignment.CenterHorizontally) {
                        Text(title, style = Typo.largeTitle.copy(fontSize = 34.sp), fontFamily = DisplayFamily, color = Color.White, textAlign = TextAlign.Center, maxLines = 3, overflow = TextOverflow.Ellipsis)
                        Text(detail, style = Typo.rowSubtitle, color = Tone.secondary, textAlign = TextAlign.Center, modifier = Modifier.padding(top = 6.dp))
                    }
                }
            }
            item { PlayRow(tracks, playName, Modifier.padding(horizontal = 20.dp, vertical = 16.dp).reveal(1)) }
            content()
        }
        TopBar(title, list, 300.dp, nav.back) { Spacer(Modifier.width(44.dp)) }
    }
}

private fun LazyListScope.trackRows(tracks: List<Track>, name: String, nav: Nav, showCover: Boolean = true) =
    itemsIndexed(tracks) { i, t -> TrackRow(t, { PlayerManager.play(tracks, i, name) }, Modifier.reveal(minOf(i, 6) + 1), number = if (showCover) null else i + 1, showCover = showCover, onArtist = nav::artist) }

private fun LazyListScope.shelf(title: String, releases: List<ExclusiveRelease>, nav: Nav) {
    if (releases.isEmpty()) return
    item { SectionTitle(title) }
    item {
        LazyRow(contentPadding = PaddingValues(horizontal = 20.dp), horizontalArrangement = Arrangement.spacedBy(14.dp)) {
            items(releases) { r -> Tile(r.title, r.year ?: count(r.tracks.size, "titre"), r.coverUrl, width = 150.dp, zoomKey = Dest.ExclusiveAlbum(r).zoomKey()) { nav.release(r) } }
        }
    }
}

/** Un artiste qui n'existe que dans les exclus (Zecki, Strano…) ou qui y a plusieurs noms (PNL). */
@Composable
fun ExclusiveArtistScreen(key: String, nav: Nav) {
    val state by load(key) { ExclusiveGroups.find(ExclusiveStore.all(), key) }
    Loaded(state) { g ->
        if (g == null) { Column(Modifier.statusBarsPadding()) { PageTitleBar("Exclus", nav); EmptyState("Page indisponible", "Cet artiste n'a pas d'exclu, ou n'en a plus.") }; return@Loaded }
        ExclusivePage(g.label, "Exclus · ${count(g.tracks.size, "titre")}", g.cover, g.tracks, g.label, nav) {
            trackRows(g.tracks, g.label, nav)
            shelf("Sorties", g.releases, nav)
        }
    }
}

@Composable
fun ExclusiveAlbumScreen(r: ExclusiveRelease, nav: Nav) =
    ExclusivePage(r.title, listOfNotNull(r.artist, r.year, count(r.tracks.size, "titre")).joinToString(" · "), r.coverUrl, r.tracks, r.title, nav) { trackRows(r.tracks, r.title, nav, showCover = false) }

/** Artiste à identités (« FEMTO », archives) : une identité à la fois, ses sorties, puis ses titres. */
@Composable
fun ArchiveScreen(source: String, id: String, known: List<String>, nav: Nav) {
    val state by load(source to id) { SonaApi.archive(source, id) }
    Loaded(state) { archive ->
        val names = archive.personas.ifEmpty { known }
        var persona by rememberSaveable { mutableStateOf(names.firstOrNull().orEmpty()) }
        val releases = archive.releases.filter { it.persona == persona }
        val tracks = releases.flatMap { it.tracks }
        val name = "$ARCHIVE_NAME · $persona"
        fun kind(test: (ArchiveRelease) -> Boolean) = releases.filter(test).map { ExclusiveRelease(it.album, it.persona, it.year, it.coverUrl, it.tracks) }
        ExclusivePage(ARCHIVE_NAME, "Archives · ${count(archive.releases.sumOf { it.tracks.size }, "titre")}", releases.firstNotNullOfOrNull { it.coverUrl }, tracks, name, nav) {
            item { Pills(names.map { it to it }, persona) { persona = it } }
            shelf("Albums", kind { it.kind != "ep" && it.kind != "single" }, nav)
            shelf("EP", kind { it.kind == "ep" }, nav)
            shelf("Singles", kind { it.kind == "single" }, nav)
            if (tracks.isEmpty()) item { Text("Aucune sortie de $persona pour l'instant.", style = Typo.body, color = Tone.secondary, modifier = Modifier.padding(20.dp)) }
            else { item { SectionTitle("Tous les titres") }; trackRows(tracks, name, nav) }
        }
    }
}
