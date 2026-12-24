package fr.sona.tv

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Intent
import android.speech.RecognizerIntent
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Mic
import androidx.compose.material.icons.rounded.Backspace
import androidx.compose.material.icons.rounded.SpaceBar
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.key.utf16CodePoint
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext

private data class SearchResults(val query: String, val tracks: List<Track>, val artists: List<Artist>, val albums: List<Album>, val exclusives: List<Track>)

private const val LETTERS = "abcdefghijklmnopqrstuvwxyz1234567890"
private const val COLUMNS = 6

@Composable
fun SearchScreen() {
    var q by rememberSaveable { mutableStateOf("") }
    var results by remember { mutableStateOf(DataCache.get<SearchResults>("search")) }
    var loading by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var attempt by remember { mutableStateOf(0) }
    var recents by remember { mutableStateOf(Hub.settings.recentSearches) }

    // La recherche part toute seule pendant qu'on tape, sans bouton à aller chercher.
    LaunchedEffect(q.trim(), attempt) {
        val text = q.trim()
        error = null
        if (text.length < 2) {
            results = null
            loading = false
            return@LaunchedEffect
        }
        if (results?.query == text) return@LaunchedEffect
        loading = true
        delay(500)
        val found = withContext(Dispatchers.IO) {
            coroutineScope {
                val tracks = async { runCatching { Hub.api.search(text) } }
                val artists = async { runCatching { Hub.api.searchArtists(text) }.getOrDefault(emptyList()) }
                val exclusives = async {
                    runCatching { ExclusiveGroups.search(DataCache.get<List<Track>>("exclusives") ?: Hub.api.exclusives().also { DataCache.put("exclusives", it) }, text) }.getOrDefault(emptyList())
                }
                val albums = async { runCatching { Hub.api.searchAlbums(text) }.getOrDefault(emptyList()) }
                tracks.await().map { SearchResults(text, it, artists.await(), albums.await(), exclusives.await()) }
            }
        }
        found.onSuccess {
            results = it
            DataCache.put("search", it)
        }.onFailure { error = it.message ?: "La recherche n'a pas abouti" }
        loading = false
    }

    /** Une recherche est « retenue » quand on a ouvert quelque chose dedans. */
    fun keep() {
        val text = results?.query ?: return
        recents = (listOf(text) + recents.filterNot { it.equals(text, true) }).take(8)
        Hub.settings.recentSearches = recents
    }

    Row(
        Modifier
            .fillMaxSize()
            .padding(start = 20.dp, top = 22.dp)
            // Un clavier branché à la télé écrit aussi.
            .onKeyEvent { e ->
                if (e.type != KeyEventType.KeyDown) return@onKeyEvent false
                val code = e.utf16CodePoint
                when {
                    e.key == Key.Backspace -> { q = q.dropLast(1); true }
                    code >= 32 && (Character.isLetterOrDigit(code) || code == ' '.code || code == '\''.code || code == '-'.code) -> {
                        q += String(Character.toChars(code)); true
                    }
                    else -> false
                }
            },
        horizontalArrangement = Arrangement.spacedBy(22.dp),
    ) {
        Keyboard(q) { q = it }
        Box(Modifier.weight(1f).fillMaxHeight()) {
            val r = results
            when {
                error != null -> Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    SonaText(error!!, 17.sp, tone = 1)
                    PillButton("Réessayer", { attempt++ }, Modifier.focusKey("retry"), primary = false)
                }
                r == null && loading -> Box(Modifier.fillMaxSize(), Alignment.Center) {
                    CircularProgressIndicator(color = LocalLook.current.accent, strokeWidth = 3.dp)
                }
                r == null -> Suggestions(recents) { q = it }
                r.tracks.isEmpty() && r.artists.isEmpty() && r.albums.isEmpty() && r.exclusives.isEmpty() ->
                    SonaText("Rien trouvé pour « ${r.query} ».", 18.sp, tone = 1, modifier = Modifier.padding(16.dp))
                else -> Results(r, ::keep)
            }
        }
    }
}

@Composable
private fun Keyboard(q: String, onChange: (String) -> Unit) {
    val look = LocalLook.current
    val speech = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { r ->
        val said = r.data?.getStringArrayListExtra(RecognizerIntent.EXTRA_RESULTS)?.firstOrNull()
        if (r.resultCode == Activity.RESULT_OK && !said.isNullOrBlank()) onChange(said)
    }
    fun listen() {
        try {
            speech.launch(
                Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH)
                    .putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
                    .putExtra(RecognizerIntent.EXTRA_PROMPT, "Que veux-tu écouter ?"),
            )
        } catch (_: ActivityNotFoundException) {
            Hub.message.value = "La recherche vocale n'est pas disponible sur cette TV."
        }
    }
    Column(Modifier.width(264.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Box(Modifier.fillMaxWidth().height(48.dp).glass(strong = true).padding(horizontal = 14.dp), Alignment.CenterStart) {
            if (q.isEmpty()) SonaText("Que veux-tu écouter ?", 17.sp, tone = 2, maxLines = 1)
            // Un long texte montre sa fin : c'est là qu'on tape.
            else SonaText(if (q.length > 22) "…" + q.takeLast(21) else q, 20.sp, FontWeight.SemiBold, maxLines = 1)
        }
        Box(Modifier.height(4.dp))
        LETTERS.chunked(COLUMNS).forEachIndexed { row, line ->
            Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                line.forEachIndexed { column, c ->
                    KeyCap(c.toString(), Modifier.focusKey("kb:$c", default = row == 0 && column == 0).width(40.dp)) { onChange(q + c) }
                }
            }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            KeyCap("Espace", Modifier.focusKey("kb:space").width(84.dp), Icons.Rounded.SpaceBar) { if (q.isNotEmpty()) onChange("$q ") }
            KeyCap("Supprimer la dernière lettre", Modifier.focusKey("kb:back").width(84.dp), Icons.Rounded.Backspace) { onChange(q.dropLast(1)) }
            KeyCap("Vider", Modifier.focusKey("kb:clear").width(88.dp)) { onChange("") }
        }
        PillButton("Recherche vocale", { listen() }, Modifier.padding(top = 4.dp).focusKey("kb:voice").fillMaxWidth().height(44.dp), primary = false, icon = Icons.Filled.Mic)
    }
}

@Composable
private fun KeyCap(label: String, modifier: Modifier, icon: ImageVector? = null, onClick: () -> Unit) {
    val look = LocalLook.current
    val shape = RoundedCornerShape(if (look.corner < 6.dp) look.corner else 8.dp)
    Box(
        modifier.pressable(shape, focusScale = 1.1f, onClick = onClick).height(36.dp).clip(shape).background(look.surfaceStrong),
        Alignment.Center,
    ) {
        if (icon != null) Icon(icon, label, tint = look.primary)
        else SonaText(label, 17.sp, FontWeight.SemiBold, maxLines = 1)
    }
}

@Composable
private fun Suggestions(recents: List<String>, pick: (String) -> Unit) {
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(start = 6.dp, end = 28.dp, bottom = 60.dp)) {
        item {
            SonaText("Un titre, un artiste, un album", 24.sp, FontWeight.Bold, title = true)
            SonaText("Tape avec le clavier à gauche : les résultats arrivent au fur et à mesure.", 16.sp, tone = 1)
        }
        if (recents.isNotEmpty()) {
            item { SectionHeader("Recherches récentes") }
            itemsIndexed(recents) { i, text ->
                val look = LocalLook.current
                val shape = RoundedCornerShape(look.corner)
                Box(Modifier.focusKey("recent:$i").fillMaxWidth().pressable(shape, focusScale = 1.015f) { pick(text) }.clip(shape).background(Color.Transparent).padding(horizontal = 14.dp, vertical = 11.dp)) {
                    SonaText(text, 18.sp, maxLines = 1)
                }
            }
        }
    }
}

@Composable
private fun Results(r: SearchResults, keep: () -> Unit) {
    fun playAt(i: Int) {
        keep()
        play(r.tracks, i, "Recherche : ${r.query}")
    }
    val first = r.tracks.take(4)
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(start = 4.dp, end = 24.dp, bottom = 80.dp)) {
        if (first.isNotEmpty()) item(key = "h:tracks") { SectionHeader("Titres", Modifier.padding(start = 4.dp)) }
        itemsIndexed(first) { i, t -> TrackItem(t, { playAt(i) }, Modifier.focusKey("t:$i"), current = isCurrent(t)) }
        if (r.exclusives.isNotEmpty()) {
            item(key = "h:exclus") { SectionHeader("Exclus", Modifier.padding(start = 4.dp)) }
            val found = r.exclusives.take(8)
            itemsIndexed(found) { i, t -> TrackItem(t, { keep(); play(found, i, "Exclus : ${r.query}") }, Modifier.focusKey("x:$i"), current = isCurrent(t)) }
        }
        shelf("artists", "Artistes", r.artists, { it.sourceId }) { a, m ->
            CoverCard(a.pictureUrl, a.name, "Artiste", { keep(); Nav.go(Route.ArtistPage(a.source, a.sourceId, a.name, a.pictureUrl)) }, m, size = 110.dp, round = true)
        }
        shelf("albums", "Albums", r.albums, { it.sourceId }) { a, m ->
            CoverCard(a.coverUrl, a.title, a.artist, { keep(); Nav.go(Route.AlbumPage(a.source, a.sourceId, a.title, a.coverUrl)) }, m, size = 130.dp)
        }
        if (r.tracks.size > first.size) item(key = "h:more") { SectionHeader("Autres titres", Modifier.padding(start = 4.dp)) }
        itemsIndexed(r.tracks.drop(first.size)) { i, t ->
            TrackItem(t, { playAt(i + first.size) }, Modifier.focusKey("t:${i + first.size}"), current = isCurrent(t))
        }
    }
}
