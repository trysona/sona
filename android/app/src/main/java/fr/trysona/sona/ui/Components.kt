package fr.trysona.sona.ui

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
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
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

@Composable
fun <T> Loaded(state: Load<T>, content: @Composable (T) -> Unit) = when (state) {
    Load.Loading -> Box(Modifier.fillMaxSize(), Alignment.Center) { CircularProgressIndicator(color = Color.White) }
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
    Text(text, style = Typo.title, color = Tone.primary, modifier = modifier.padding(horizontal = 20.dp, vertical = 12.dp))

@Composable
fun ScreenTitle(text: String) = Text(text, style = Typo.largeTitle, color = if (LocalThemeMode.current == ThemeMode.Gta) GtaColor.pink else Tone.primary, fontFamily = if (LocalThemeMode.current == ThemeMode.Gta) PricedownFamily else null, modifier = Modifier.padding(start = 20.dp, top = 12.dp, bottom = 8.dp))

/** Actions d'un titre (menu ⋯ ou appui long), comme le menu contextuel iOS. */
@Composable
fun TrackMenu(track: Track, onArtist: ((Track) -> Unit)? = null, onAlbum: ((Track) -> Unit)? = null, onRemove: (() -> Unit)? = null, content: @Composable (open: () -> Unit) -> Unit) {
    var open by remember { mutableStateOf(false) }
    var addToList by remember { mutableStateOf(false) }
    val context = androidx.compose.ui.platform.LocalContext.current
    val scope = rememberCoroutineScope()
    Box {
        content { open = true }
        if (addToList) AddToPlaylistDialog(listOf(track)) { addToList = false }
        DropdownMenu(open, { open = false }, containerColor = Color(0xFF1C1C1E)) {
            @Composable fun item(label: String, action: () -> Unit) = DropdownMenuItem(text = { Text(label, color = Color.White) }, onClick = { open = false; action() })
            item("Lire ensuite") { PlayerManager.playNext(listOf(track)) }
            item("Ajouter à la file d'attente") { PlayerManager.playLater(listOf(track)) }
            item("Ajouter à une playlist") { addToList = true }
            if (DownloadManager.isDownloaded(track)) item("Supprimer le téléchargement") { DownloadManager.remove(track) } else item("Télécharger") { DownloadManager.enqueue(listOf(track)) }
            item("Partager") { createAndShare(scope, context, "track", track.source, track.sourceId) }
            item("Ajouter à ma bibliothèque") { scope.launch { runCatching { SonaApi.addToLibrary("track", track.source, track.sourceId) } } }
            item("Lancer la radio du titre") { scope.launch { runCatching { PlayerManager.playDjRadio(track) } } }
            if (onArtist != null && track.artistSourceId != null) item("Voir l'artiste") { onArtist(track) }
            if (onAlbum != null && track.albumSourceId != null) item("Voir l'album") { onAlbum(track) }
            if (onRemove != null) item("Retirer", onRemove)
        }
    }
}

@Composable
fun TrackRow(
    track: Track, onClick: () -> Unit, modifier: Modifier = Modifier, number: Int? = null, showCover: Boolean = true,
    onArtist: ((Track) -> Unit)? = null, onAlbum: ((Track) -> Unit)? = null, onRemove: (() -> Unit)? = null,
) {
    val current = PlayerManager.state.collectAsStateCompat().value.current
    val playing = current?.id == track.id
    val enabled = track.isReleased
    TrackMenu(track, onArtist, onAlbum, onRemove) { open ->
        Row(
            modifier.fillMaxWidth().combinedClickable(enabled = enabled, onClick = onClick, onLongClick = open).padding(horizontal = 20.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (number != null) Text("$number", style = Typo.rowSubtitle, color = if (playing) Color.White else Tone.tertiary, modifier = Modifier.width(28.dp))
            if (showCover) { Artwork(track.coverUrl, 48.dp); Spacer(Modifier.width(12.dp)) }
            Column(Modifier.weight(1f)) {
                Text(track.title, style = Typo.rowTitle, color = if (!enabled) Tone.tertiary else Tone.primary, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(
                    listOfNotNull(track.artist.takeIf { it.isNotBlank() }, track.tag).joinToString(" · "),
                    style = Typo.rowSubtitle, color = Tone.secondary, maxLines = 1, overflow = TextOverflow.Ellipsis,
                )
            }
            Text(track.durationLabel, style = Typo.rowSubtitle, color = Tone.tertiary, modifier = Modifier.padding(horizontal = 8.dp))
            IconButton(open) { Icon(Icons.Filled.MoreVert, "Plus", tint = Tone.tertiary) }
        }
    }
}

@Composable
fun <T> kotlinx.coroutines.flow.StateFlow<T>.collectAsStateCompat(): State<T> = collectAsState()

@Composable
fun CardRow(title: String, subtitle: String?, imageUrl: String?, circle: Boolean = false, onClick: () -> Unit) {
    Row(Modifier.fillMaxWidth().clickable(onClick = onClick).padding(horizontal = 20.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        Artwork(imageUrl, 56.dp, circle = circle)
        Spacer(Modifier.width(14.dp))
        Column(Modifier.weight(1f)) {
            Text(title, style = Typo.rowTitle, color = Tone.primary, maxLines = 1, overflow = TextOverflow.Ellipsis)
            subtitle?.takeIf { it.isNotBlank() }?.let { Text(it, style = Typo.rowSubtitle, color = Tone.secondary, maxLines = 1, overflow = TextOverflow.Ellipsis) }
        }
    }
}

/** Vignette carrée sous un titre, pour les rangées horizontales. */
@Composable
fun Tile(title: String, subtitle: String?, imageUrl: String?, circle: Boolean = false, width: Dp = 140.dp, onClick: () -> Unit) {
    Column(Modifier.width(width).clickable(onClick = onClick), horizontalAlignment = if (circle) Alignment.CenterHorizontally else Alignment.Start) {
        Artwork(imageUrl, width, corner = 10.dp, circle = circle)
        Text(title, style = Typo.rowTitle, color = Tone.primary, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 6.dp))
        subtitle?.takeIf { it.isNotBlank() }?.let { Text(it, style = Typo.rowSubtitle, color = Tone.secondary, maxLines = 1, overflow = TextOverflow.Ellipsis) }
    }
}
