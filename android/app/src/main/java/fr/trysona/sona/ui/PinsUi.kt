package fr.trysona.sona.ui

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.PushPin
import androidx.compose.material.icons.rounded.PushPin
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import fr.trysona.sona.player.Pin
import fr.trysona.sona.player.Pins

@Composable
fun rememberPinned(pin: Pin): Boolean {
    val all by Pins.all.collectAsStateCompat()
    return all.any { it.key == pin.key }
}

@Composable
fun PinButton(pin: Pin) {
    val on = rememberPinned(pin)
    CircleButton(if (on) Icons.Rounded.PushPin else Icons.Outlined.PushPin, if (on) "Désépingler" else "Épingler", { Pins.toggle(pin) })
}

/** Les épinglés, en haut de la bibliothèque ; appui long pour en retirer un. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun PinnedRow(nav: Nav) {
    val all by Pins.all.collectAsStateCompat()
    val pins = remember(all) { Pins.shown(all) }
    if (pins.isEmpty()) return
    LazyRow(contentPadding = PaddingValues(horizontal = 20.dp, vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(14.dp)) {
        items(pins, key = { it.key }) { pin ->
            var menu by remember { mutableStateOf(false) }
            Box(Modifier.animateItem()) {
                Column(Modifier.width(100.dp).combinedClickable(onLongClickLabel = "Désépingler", onLongClick = { menu = true }) { nav.open(pin) }, horizontalAlignment = Alignment.CenterHorizontally) {
                    Artwork(pin.cover, 100.dp, corner = 12.dp, circle = pin.isArtist)
                    Text(pin.title, style = Typo.rowSubtitle, color = Tone.primary, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 6.dp))
                }
                DropdownMenu(menu, { menu = false }) { DropdownMenuItem({ Text("Désépingler") }, { menu = false; Pins.toggle(pin) }) }
            }
        }
    }
}

private fun Nav.open(pin: Pin) {
    val p = pin.place
    when (p.firstOrNull()) {
        "playlist" -> userPlaylist(p[1].toInt())
        "dplaylist" -> playlist(p[1], p[2])
        "album" -> album(p[1], p[2])
        "artist" -> artist(p[1], p[2])
    }
}
