package fr.sona.tv

import kotlinx.coroutines.flow.MutableStateFlow

/** Écrans de l'app : cinq onglets (la barre latérale), et des fiches (album, playlist, artiste, mix) empilées dessus. */
sealed interface Route {
    data object Home : Route
    data object Search : Route
    data object Library : Route
    data object Devices : Route
    data object Settings : Route
    /** Les titres aimés, en page (tuile de l'accueil). */
    data object Liked : Route
    data class AlbumPage(val source: String, val id: String, val title: String, val cover: String?) : Route
    data class PlaylistPage(val id: Int, val title: String) : Route
    data class ArtistPage(val source: String, val id: String, val name: String, val picture: String?) : Route
    data class MixPage(val mix: Mix) : Route
    data object Exclusives : Route
    /** Un artiste qui n'existe que dans les exclus. */
    data class ExclusiveArtist(val key: String, val name: String) : Route
    data class ExclusiveRelease(val title: String, val artist: String, val year: String?, val cover: String?, val tracks: List<Track>) : Route
}

/** Un écran dans la pile : sa position de défilement (par `id`) et l'élément sur lequel on était. */
class Entry(val route: Route) {
    val id: Int = ++count
    val focus = ScreenFocus()

    private companion object {
        var count = 0
    }
}

object Nav {
    /** La racine de chaque onglet est gardée : on le retrouve comme on l'a laissé. */
    private val roots = HashMap<Route, Entry>()

    private fun root(route: Route) = roots.getOrPut(route) { Entry(route) }

    val stack = MutableStateFlow(listOf(root(Route.Home)))

    /** Le lecteur plein écran passe par-dessus tout. */
    val playerOpen = MutableStateFlow(false)

    val current: Entry get() = stack.value.last()

    /** Changer d'onglet vide la pile : on repart de la racine de l'onglet, et le focus y entre. */
    fun tab(route: Route) {
        val entry = root(route)
        entry.focus.pending = true
        stack.value = listOf(entry)
    }

    fun go(route: Route) {
        stack.value = stack.value + Entry(route)
    }

    /** Retour ; false s'il ne reste que la racine. */
    fun back(): Boolean {
        if (playerOpen.value) {
            playerOpen.value = false
            return true
        }
        val s = stack.value
        if (s.size <= 1) return false
        s[s.size - 2].focus.pending = true // on revient sur la fiche qu'on avait ouverte
        stack.value = s.dropLast(1)
        return true
    }

    fun openPlayer() {
        playerOpen.value = true
    }

    /** Déconnexion : plus aucun écran de l'ancien compte. */
    fun reset() {
        roots.clear()
        playerOpen.value = false
        stack.value = listOf(root(Route.Home))
    }
}
