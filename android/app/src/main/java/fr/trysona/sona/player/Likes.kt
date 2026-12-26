package fr.trysona.sona.player

import fr.trysona.sona.net.SonaApi
import fr.trysona.sona.net.Track
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** Les titres de la bibliothèque (le cœur). Lus une fois, puis tenus à jour ici : le cœur répond tout de suite. */
object Likes {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val _ids = MutableStateFlow<Set<String>>(emptySet())
    val ids: StateFlow<Set<String>> = _ids
    private var at = 0L

    fun refresh() {
        val now = System.currentTimeMillis()
        if (now - at < 5 * 60_000L) return
        at = now
        scope.launch {
            runCatching {
                val all = mutableSetOf<String>()
                var read = 0
                do {
                    val page = SonaApi.library("track", read, 200)
                    page.items.mapTo(all) { "${it.source}:${it.sourceId}" }
                    read += page.items.size
                } while (page.items.isNotEmpty() && read < page.total)
                all
            }.onSuccess { _ids.value = it }.onFailure { at = 0L }
        }
    }

    fun toggle(track: Track) {
        val add = track.id !in _ids.value
        fun set(on: Boolean) = _ids.update { if (on) it + track.id else it - track.id }
        set(add)
        scope.launch {
            runCatching { if (add) SonaApi.addToLibrary("track", track.source, track.sourceId) else SonaApi.removeFromLibrary("track", track.source, track.sourceId) }
                .onFailure { set(!add); PlayerManager.say("Impossible pour le moment.") }
        }
    }

    /** Retiré depuis la bibliothèque. */
    fun removed(id: String) = _ids.update { it - id }

    fun clear() { _ids.value = emptySet(); at = 0L }
}
