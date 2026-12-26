package fr.trysona.sona.player

import fr.trysona.sona.net.Api
import fr.trysona.sona.net.Prefs
import fr.trysona.sona.net.SonaApi
import fr.trysona.sona.net.Track
import fr.trysona.sona.net.userPlaylist
import fr.trysona.sona.system.WidgetFeed
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.serialization.Serializable

/** Un épinglé, au format du compte : la même liste que sur iPhone, le web et le PC. `href` : son adresse sur le web. */
@Serializable
data class Pin(
    val kind: String, val source: String = "", val id: String = "", val title: String = "",
    val subtitle: String? = null, val cover: String? = null, val round: Boolean? = null, val href: String? = null,
) {
    /** « #/album/deezer/9 » ; l'iPhone a longtemps envoyé des épinglés sans adresse. */
    val key: String get() = href ?: if (kind == "playlist") "#/playlist/$id" else "#/$kind/$source/$id"
    /** [album, deezer, 9], [playlist, 4]… ou vide : ce qu'Android ne sait pas ouvrir reste dans la liste, sans s'afficher. */
    val place: List<String> get() = key.removePrefix("#/").split("/").takeIf { p -> p.size == 3 && p[0] in setOf("album", "artist", "dplaylist") || p.size == 2 && p[0] == "playlist" && p[1].toIntOrNull() != null }.orEmpty()
    val isArtist: Boolean get() = place.firstOrNull() == "artist"

    suspend fun tracks(): List<Track> = place.let { p ->
        when (p.firstOrNull()) {
            "playlist" -> SonaApi.userPlaylist(p[1].toInt()).tracks
            "dplaylist" -> SonaApi.playlist(p[1], p[2]).tracks
            "album" -> SonaApi.album(p[1], p[2]).tracks
            "artist" -> SonaApi.artistTopTracks(p[1], p[2])
            else -> emptyList()
        }
    }

    companion object {
        fun album(source: String, id: String, title: String, artist: String, cover: String?) = Pin("album", source, id, title, artist, cover, false, "#/album/$source/$id")
        fun artist(source: String, id: String, name: String, cover: String?) = Pin("artist", source, id, name, null, cover, true, "#/artist/$source/$id")
        fun mine(id: Int, name: String, cover: String?) = Pin("playlist", "user", "$id", name, null, cover, false, "#/playlist/$id")
        /** Playlist de catalogue : notée comme le fait le web. */
        fun playlist(source: String, id: String, title: String, cover: String?) = "#/dplaylist/$source/$id".let { Pin("other", "", it, title, null, cover, false, it) }
    }
}

/** Les épinglés de la bibliothèque : gardés ici et partagés avec le compte, la dernière modification gagne (`PinStore` sur iPhone). */
object Pins {
    @Serializable private data class Answer(val value: List<Pin> = emptyList(), @kotlinx.serialization.SerialName("updated_at") val updatedAt: Long = 0)
    @Serializable private data class Items(val pins: Answer? = null)
    @Serializable private data class Account(val prefs: Items = Items())
    @Serializable private data class Body(val value: List<Pin>)

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val _all = MutableStateFlow<List<Pin>>(emptyList())
    /** Toute la liste du compte : elle est renvoyée entière à chaque modification. */
    val all: StateFlow<List<Pin>> = _all
    private var account = 0

    fun init() { _all.value = runCatching { Api.json.decodeFromString<List<Pin>>(Prefs.getString("pins", "[]")) }.getOrDefault(emptyList()) }

    fun shown(list: List<Pin> = _all.value) = list.filter { it.place.isNotEmpty() }

    fun toggle(pin: Pin) {
        set(_all.value.filter { it.key != pin.key }.let { if (it.size == _all.value.size) it + pin else it })
        Prefs.putString("pins.dirty", "1")
        scope.launch { push() }
    }

    private fun set(list: List<Pin>) {
        _all.value = list
        Prefs.putString("pins", Api.json.encodeToString(list))
        WidgetFeed.refresh()
    }

    private suspend fun push() {
        val sent = _all.value; val from = account
        // Hors ligne : renvoyé à la prochaine synchro.
        val done = runCatching { Api.json.decodeFromString<Answer>(Api.send("/prefs/pins", "PUT", body = Api.json.encodeToString(Body(sent)))) }.getOrNull() ?: return
        if (from != account) return
        Prefs.putString("pins.at", "${done.updatedAt}")
        if (sent == _all.value) Prefs.putString("pins.dirty", "")
    }

    /** Au lancement et au retour dans l'appli. */
    fun sync() {
        if (!Prefs.hasCredentials) return
        val from = account
        scope.launch {
            val remote = runCatching { Api.get<Account>("/prefs") }.getOrNull() ?: return@launch
            if (from != account) return@launch
            val dirty = Prefs.getString("pins.dirty", "").isNotEmpty()
            val theirs = remote.prefs.pins
            if (theirs != null && !dirty && theirs.updatedAt > (Prefs.getString("pins.at", "0").toLongOrNull() ?: 0)) {
                set(theirs.value)
                Prefs.putString("pins.at", "${theirs.updatedAt}")
            } else if (dirty || theirs == null && _all.value.isNotEmpty()) push()
        }
    }

    /** Déconnexion : rien de ce compte ne reste. */
    fun clear() {
        account++
        set(emptyList())
        Prefs.putString("pins.at", "0"); Prefs.putString("pins.dirty", "")
    }
}
