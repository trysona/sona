package fr.trysona.sona.ui

import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.material.icons.automirrored.rounded.PlaylistPlay
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.automirrored.rounded.PlaylistAdd
import androidx.compose.material.icons.rounded.DownloadDone
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.Share
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.Album
import androidx.compose.material.icons.rounded.Delete
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.MusicNote
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import coil3.compose.AsyncImage
import fr.trysona.sona.net.ApiError
import fr.trysona.sona.net.SonaApi
import fr.trysona.sona.net.Track
import fr.trysona.sona.player.DownloadManager
import fr.trysona.sona.player.Likes
import fr.trysona.sona.player.PlayerManager
import kotlinx.coroutines.launch
import androidx.compose.runtime.rememberCoroutineScope

/** Chargement d'un écran : en cours, en erreur (avec message du serveur) ou prêt. */
sealed interface Load<out T> {
    data object Loading : Load<Nothing>
    data class Failed(val message: String) : Load<Nothing>
    data class Done<T>(val value: T) : Load<T>
}

@Composable
fun <T> load(key: Any?, block: suspend () -> T): State<Load<T>> = produceState<Load<T>>(Load.Loading, key) {
    value = Load.Loading
    value = try { Load.Done(block()) } catch (e: ApiError) { Load.Failed(e.message ?: "Erreur") } catch (e: kotlinx.coroutines.CancellationException) { throw e } catch (e: Exception) { Load.Failed(e.message ?: "Erreur") }
}

/** Comme [load], mais ce qui est affiché le reste pendant qu'on relit (suivi d'un import) : seule la première lecture montre l'attente. */
@Composable
fun <T> loadKeeping(key: Any?, refresh: Any?, block: suspend () -> T): State<Load<T>> {
    val state = remember(key) { mutableStateOf<Load<T>>(Load.Loading) }
    LaunchedEffect(key, refresh) {
        try { state.value = Load.Done(block()) } catch (e: kotlinx.coroutines.CancellationException) { throw e } catch (e: Exception) {
            // Une coupure de réseau n'efface pas l'écran ; une page disparue, si (import sans résultat).
            if (state.value !is Load.Done || (e as? ApiError.Server)?.status == 404) state.value = Load.Failed(e.message ?: "Erreur")
        }
    }
    return state
}

@Composable
fun <T> Loaded(state: Load<T>, content: @Composable (T) -> Unit) = when (state) {
    Load.Loading -> Skeleton()
    is Load.Failed -> EmptyState("Impossible de charger", state.message)
    is Load.Done -> content(state.value)
}

@Composable
fun EmptyState(title: String, detail: String? = null) {
    Column(Modifier.fillMaxSize().padding(32.dp), Arrangement.Center, Alignment.CenterHorizontally) {
        Text(title, style = Typo.title, color = Tone.primary, textAlign = TextAlign.Center)
        detail?.let { Text(it, style = Typo.rowSubtitle, color = Tone.secondary, textAlign = TextAlign.Center, modifier = Modifier.padding(top = 8.dp)) }
    }
}

@Composable
fun Artwork(url: String?, size: Dp, modifier: Modifier = Modifier, corner: Dp = 8.dp, circle: Boolean = false) {
    val shape = if (circle) CircleShape else RoundedCornerShape(corner)
    Box(modifier.size(size).clip(shape).background(Tone.surfaceStrong), Alignment.Center) {
        if (url.isNullOrBlank()) Icon(Icons.Filled.MusicNote, null, tint = Tone.tertiary)
        else AsyncImage(url, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
    }
}

@Composable
fun SectionTitle(text: String, modifier: Modifier = Modifier) =
    Text(text, style = Typo.title, color = Tone.primary, modifier = modifier.padding(start = 20.dp, end = 20.dp, top = 28.dp, bottom = 12.dp))

@Composable
fun ScreenTitle(text: String) = ScreenHeader(text)

/** Une entrée de plus dans le menu d'un titre (celles du lecteur). */
class MenuExtra(val icon: ImageVector, val label: String, val action: () -> Unit)

/** Actions d'un titre (menu ⋯ ou appui long) : une feuille qui monte du bas, le titre en tête. */
@OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
@Composable
fun TrackMenu(track: Track, onArtist: ((Track) -> Unit)? = null, onAlbum: ((Track) -> Unit)? = null, onRemove: (() -> Unit)? = null, extras: List<MenuExtra> = emptyList(), content: @Composable (open: () -> Unit) -> Unit) {
    var open by remember { mutableStateOf(false) }
    var addToList by remember { mutableStateOf(false) }
    val context = androidx.compose.ui.platform.LocalContext.current
    val scope = rememberCoroutineScope()
    content { open = true }
    if (addToList) AddToPlaylistDialog(listOf(track)) { addToList = false }
    if (open) ModalBottomSheet({ open = false }, sheetState = androidx.compose.material3.rememberModalBottomSheetState(skipPartiallyExpanded = true), containerColor = Color(0xFF141416)) {
        Column(Modifier.verticalScroll(rememberScrollState()).padding(bottom = 12.dp)) {
            Row(Modifier.padding(horizontal = 20.dp).padding(bottom = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                Artwork(track.coverUrl, 56.dp)
                Column(Modifier.padding(start = 14.dp)) {
                    Text(track.shownTitle, style = Typo.headline, color = Color.White, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(track.artistLine, style = Typo.rowSubtitle, color = Tone.secondary, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
            HorizontalDivider(color = Tone.separator)
            @Composable fun item(icon: ImageVector, label: String, color: Color = Color.White, action: () -> Unit) =
                Row(Modifier.fillMaxWidth().clickable { open = false; action() }.padding(horizontal = 24.dp, vertical = 15.dp), verticalAlignment = Alignment.CenterVertically) {
                    Icon(icon, null, tint = color)
                    Text(label, style = Typo.body, color = color, modifier = Modifier.padding(start = 18.dp))
                }
            item(Icons.AutoMirrored.Rounded.PlaylistPlay, "Lire ensuite") { PlayerManager.playNext(listOf(track)); PlayerManager.say("Lu juste après") }
            item(Icons.AutoMirrored.Rounded.QueueMusic, "Ajouter à la file d'attente") { PlayerManager.playLater(listOf(track)); PlayerManager.say("Ajouté à la file") }
            item(Icons.AutoMirrored.Rounded.PlaylistAdd, "Ajouter à une playlist") { addToList = true }
            if (DownloadManager.isDownloaded(track)) item(Icons.Rounded.DownloadDone, "Supprimer le téléchargement") { DownloadManager.remove(track) }
            else item(Icons.Rounded.Download, "Télécharger") { DownloadManager.enqueue(listOf(track)) }
            val liked = track.id in Likes.ids.collectAsStateCompat().value
            androidx.compose.runtime.LaunchedEffect(Unit) { Likes.refresh() }
            item(if (liked) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder, if (liked) "Retirer de ma bibliothèque" else "Ajouter à ma bibliothèque") { Likes.toggle(track) }
            item(Icons.Rounded.Share, "Partager") { createAndShare(scope, context, "track", track.source, track.sourceId) }
            extras.forEach { item(it.icon, it.label, action = it.action) }
            if (onArtist != null && track.artistSourceId != null) item(Icons.Rounded.Person, "Voir l'artiste") { onArtist(track) }
            if (onAlbum != null && track.albumSourceId != null && track.source != "exclusive") item(Icons.Rounded.Album, "Voir l'album") { onAlbum(track) }
            if (onRemove != null) item(Icons.Rounded.Delete, "Retirer", Tone.danger, onRemove)
        }
    }
}

/** Faux dans une rangée qui défile de côté : glisser y montre la suite, « Lire ensuite » reste dans le menu de la ligne. */
val LocalRowSwipes = androidx.compose.runtime.compositionLocalOf { true }

/** Glisser une ligne vers la gauche : « Lire ensuite ». Elle suit le doigt, accroche passé le seuil, puis revient. */
@Composable
private fun SwipeToNext(track: Track, enabled: Boolean, modifier: Modifier, content: @Composable () -> Unit) {
    val scope = rememberCoroutineScope()
    val haptic by androidx.compose.runtime.rememberUpdatedState(rememberHaptic())
    val x = remember { androidx.compose.animation.core.Animatable(0f) }
    var pulling by remember { mutableStateOf(false) }
    var armed by remember { mutableStateOf(false) }
    val limit = with(androidx.compose.ui.platform.LocalDensity.current) { 84.dp.toPx() }
    val grow by androidx.compose.animation.core.animateFloatAsState(if (armed) 1.15f else 0.85f, Motion.bouncy(), label = "swipe")
    fun back() { pulling = false; armed = false; scope.launch { x.animateTo(0f, Motion.snappy()) } }
    Box(
        modifier.fillMaxWidth().pointerInput(track.id, enabled) {
            if (enabled) detectHorizontalDragGestures(
                onDragStart = { pulling = true },
                onDragEnd = { if (armed) { PlayerManager.playNext(listOf(track)); PlayerManager.say("Lu juste après") }; back() },
                onDragCancel = ::back,
            ) { _, d ->
                // Passé le seuil, la ligne résiste.
                val to = (x.value + if (x.value < -limit && d < 0) d / 4 else d).coerceAtMost(0f)
                scope.launch { x.snapTo(to) }
                if ((to <= -limit) != armed) { armed = !armed; haptic() }
            }
        },
    ) {
        if (pulling || x.value < 0f) Box(Modifier.matchParentSize().background(if (armed) Color.White.copy(alpha = 0.22f) else Tone.surface).padding(end = 28.dp), Alignment.CenterEnd) {
            Icon(Icons.AutoMirrored.Rounded.PlaylistPlay, null, Modifier.size(28.dp).graphicsLayer { scaleX = grow; scaleY = grow }, tint = Color.White)
        }
        Box(Modifier.graphicsLayer { translationX = x.value }) { content() }
    }
}

/** Le haut d'une page est le plus probable : le serveur cherche déjà son adresse. */
@Composable
fun AnnounceTop(tracks: List<Track>) = androidx.compose.runtime.LaunchedEffect(tracks.firstOrNull()?.id) {
    kotlinx.coroutines.delay(700)
    fr.trysona.sona.player.Ahead.announce(tracks.take(2))
}

@Composable
fun TrackRow(
    track: Track, onClick: () -> Unit, modifier: Modifier = Modifier, number: Int? = null, showCover: Boolean = true,
    onArtist: ((Track) -> Unit)? = null, onAlbum: ((Track) -> Unit)? = null, onRemove: (() -> Unit)? = null,
) {
    val s = PlayerManager.state.collectAsStateCompat().value
    val playing = s.current?.id == track.id
    val enabled = track.isReleased
    val accent = LocalThemeMode.current.accent()
    TrackMenu(track, onArtist, onAlbum, onRemove) { open ->
        SwipeToNext(track, enabled && LocalRowSwipes.current, modifier) { Row(
            Modifier.fillMaxWidth().combinedClickable(enabled = enabled, onClick = onClick, onLongClick = open).padding(start = 20.dp, end = 8.dp, top = 7.dp, bottom = 7.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (number != null) Box(Modifier.width(30.dp)) {
                if (playing) EqualizerBars(s.playing, Modifier.size(14.dp), accent) else Text("$number", style = Typo.rowSubtitle, color = Tone.tertiary)
            }
            if (showCover) {
                Box(Modifier.size(52.dp), Alignment.Center) {
                    Artwork(track.coverUrl, 52.dp)
                    if (playing && number == null) Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.55f), RoundedCornerShape(8.dp)), Alignment.Center) { EqualizerBars(s.playing, Modifier.size(18.dp), accent) }
                }
                Spacer(Modifier.width(14.dp))
            }
            Column(Modifier.weight(1f)) {
                Text(track.shownTitle, style = Typo.rowTitle, color = if (!enabled) Tone.tertiary else if (playing) accent else Tone.primary, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(
                    listOfNotNull(track.artistLine.takeIf { it.isNotBlank() }, track.tag).joinToString(" · "),
                    style = Typo.rowSubtitle, color = Tone.secondary, maxLines = 1, overflow = TextOverflow.Ellipsis,
                )
            }
            if (DownloadManager.isDownloaded(track)) Icon(Icons.Rounded.DownloadDone, "Téléchargé", Modifier.padding(start = 8.dp).size(14.dp), tint = Tone.tertiary)
            Text(track.durationLabel, style = Typo.rowSubtitle.copy(fontFeatureSettings = "tnum"), color = Tone.tertiary, modifier = Modifier.padding(start = 8.dp))
            IconButton(open) { Icon(Icons.Rounded.MoreVert, "Plus d'actions", tint = Tone.tertiary) }
        } }
    }
}

@Composable
fun <T> kotlinx.coroutines.flow.StateFlow<T>.collectAsStateCompat(): State<T> = collectAsState()

@Composable
fun CardRow(title: String, subtitle: String?, imageUrl: String?, circle: Boolean = false, zoomKey: String? = null, onLongClick: (() -> Unit)? = null, onClick: () -> Unit) {
    Row(Modifier.fillMaxWidth().combinedClickable(onLongClick = onLongClick, onClick = onClick).padding(horizontal = 20.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        Artwork(imageUrl, 60.dp, if (zoomKey != null) Modifier.zoom(zoomKey) else Modifier, circle = circle, corner = 10.dp)
        Column(Modifier.weight(1f).padding(horizontal = 14.dp)) {
            Text(title, style = Typo.rowTitle, color = Tone.primary, maxLines = 1, overflow = TextOverflow.Ellipsis)
            subtitle?.takeIf { it.isNotBlank() }?.let { Text(it, style = Typo.rowSubtitle, color = Tone.secondary, maxLines = 1, overflow = TextOverflow.Ellipsis) }
        }
        Icon(Icons.Rounded.ChevronRight, null, tint = Tone.tertiary)
    }
}

/** Vignette carrée sous un titre, pour les rangées horizontales. */
@Composable
fun Tile(title: String, subtitle: String?, imageUrl: String?, circle: Boolean = false, width: Dp = 140.dp, zoomKey: String? = null, onClick: () -> Unit) {
    Column(Modifier.carouselItem().width(width).pressable(onClick = onClick), horizontalAlignment = if (circle) Alignment.CenterHorizontally else Alignment.Start) {
        Artwork(imageUrl, width, if (zoomKey != null) Modifier.zoom(zoomKey) else Modifier, corner = 12.dp, circle = circle)
        Text(title, style = Typo.rowTitle, color = Tone.primary, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 8.dp))
        subtitle?.takeIf { it.isNotBlank() }?.let { Text(it, style = Typo.rowSubtitle, color = Tone.secondary, maxLines = 1, overflow = TextOverflow.Ellipsis) }
    }
}
