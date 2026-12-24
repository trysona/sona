package fr.trysona.sona.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import fr.trysona.sona.net.Announcement
import fr.trysona.sona.net.News
import fr.trysona.sona.system.Updater
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first

private const val EVERY = 15 * 60_000L
private var checkedAt = 0L

/** À l'ouverture de l'appli : la plus récente, une seule fois. Rien par-dessus un autre écran ([busy]). */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun AnnouncementSheet(busy: Boolean, go: (Announcement) -> Unit) {
    var news by remember { mutableStateOf<Announcement?>(null) }
    val update by Updater.state.collectAsState()
    val postponed by Updater.postponed.collectAsState()
    val occupied by rememberUpdatedState(busy || Updater.offer(update, postponed) != null)
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(Unit) {
        // Après l'intro et la page d'accueil.
        delay(INTRO_MILLIS + EXIT_MILLIS)
        lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) {
            delay(800)
            if (news != null || System.currentTimeMillis() - checkedAt < EVERY) return@repeatOnLifecycle
            val found = try { News.next() } catch (e: CancellationException) { throw e } catch (e: Exception) { return@repeatOnLifecycle } // hors ligne : au prochain retour
            snapshotFlow { occupied }.first { !it }
            checkedAt = System.currentTimeMillis()
            news = found
        }
    }
    val shown = news ?: return
    LaunchedEffect(shown.id) { News.markSeen(shown) }
    ModalBottomSheet(
        onDismissRequest = { news = null }, containerColor = Color(0xFF1C1C1E),
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
    ) {
        Column(Modifier.fillMaxWidth().navigationBarsPadding().padding(start = 24.dp, end = 24.dp, bottom = 16.dp), Arrangement.spacedBy(14.dp)) {
            if (shown.style == "sonadump") Text("SONADUMP 26", style = Typo.hero, color = Color.White)
            if (shown.style == "changelog") Text("Nouveautés", style = Typo.caption, color = Tone.tertiary)
            Text(shown.title, style = Typo.title, color = Color.White, modifier = Modifier.semantics { heading() })
            Column(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState()), Arrangement.spacedBy(12.dp)) {
                if (shown.style == "changelog") News.sections(shown.body).forEach { section ->
                    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        if (section.title.isNotEmpty()) Text(section.title, style = Typo.headline, color = Color.White)
                        section.items.forEach { Text("•  $it", style = Typo.body, color = Tone.secondary) }
                    }
                } else if (shown.body.isNotEmpty()) Text(shown.body, style = Typo.body, color = Tone.secondary)
            }
            val action = when { shown.style == "sonadump" -> "Découvrir mon Sonadump"; shown.link.isNotEmpty() -> "Voir"; else -> null }
            if (action != null) PillButton(action, { news = null; go(shown) })
            PillButton(if (action == null) "C'est noté" else "Plus tard", { news = null }, secondary = action != null)
        }
    }
}
