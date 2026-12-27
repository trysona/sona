package fr.trysona.sona.player

import android.content.Context
import fr.trysona.sona.net.Album
import fr.trysona.sona.net.Api
import fr.trysona.sona.net.Mix
import fr.trysona.sona.net.SonaApi
import fr.trysona.sona.net.Track
import fr.trysona.sona.net.UserPlaylist
import fr.trysona.sona.net.LibraryItem
import fr.trysona.sona.net.discoverRadio
import fr.trysona.sona.net.words
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.serialization.KSerializer
import kotlinx.serialization.Serializable
import java.io.File

/** Un artiste de tes écoutes, avec une pochette pour l'illustrer. */
@Serializable
data class ArtistSummary(val source: String, val artistSourceId: String, val name: String, val coverUrl: String? = null) { val id get() = "$source:$artistSourceId" }

/** Écrit un fichier du cache deux secondes après la dernière demande, hors du fil d'affichage. */
private class LateFile<T>(private val scope: CoroutineScope, private val name: String, private val serializer: KSerializer<T>) {
    private var file: File? = null
    private var job: Job? = null
    fun open(context: Context): T? { file = File(context.cacheDir, name); return runCatching { Api.json.decodeFromString(serializer, file!!.readText()) }.getOrNull() }
    fun save(value: () -> T) {
        job?.cancel()
        job = scope.launch {
            delay(2_000)
            val v = value()
            launch(Dispatchers.IO) { runCatching { val f = file ?: return@launch; val part = File(f.path + ".part"); part.writeText(Api.json.encodeToString(serializer, v)); part.renameTo(f) } }
        }
    }
    fun delete() { job?.cancel(); file?.delete() }
}

/**
 * Les sélections affichées dans Accueil, Nouveautés et les genres. Gardées une heure sur le téléphone : les rangées s'affichent
 * tout de suite à l'ouverture, puis se mettent à jour (`DiscoverStore.swift`).
 */
object DiscoverStore {
    @Serializable
    private data class Kept(val date: Long, val album: Album)
    @Serializable
    private data class All(val kept: Map<String, Kept> = emptyMap())

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val file = LateFile(scope, "discover.json", All.serializer())
    private val _albums = MutableStateFlow<Map<String, Album>>(emptyMap())
    val albums: StateFlow<Map<String, Album>> = _albums
    private var kept = mapOf<String, Kept>()
    private val loading = mutableMapOf<String, Deferred<Unit>>()

    fun init(context: Context) { kept = file.open(context)?.kept.orEmpty(); _albums.value = kept.mapValues { it.value.album } }

    fun selection(id: String): Album? = _albums.value[id]

    /** Charge la sélection si elle manque ou date de plus d'une heure (une seule demande à la fois par sélection). */
    suspend fun load(id: String, force: Boolean = false) {
        if (!force && kept[id]?.let { System.currentTimeMillis() - it.date < 3_600_000 } == true) return
        val running = loading[id] ?: scope.async {
            try {
                val album = SonaApi.playlist("deezer", id)
                if (album.tracks.isNotEmpty()) {
                    kept = kept + (id to Kept(System.currentTimeMillis(), album))
                    _albums.update { it + (id to album) }
                    file.save { All(kept) }
                }
            } catch (e: CancellationException) { throw e } catch (_: Exception) {
            } finally { loading.remove(id) }
        }.also { if (it.isActive) loading[id] = it }
        running.await()
    }
}

/** Ce que l'accueil a montré la dernière fois : affiché tout de suite, puis mis à jour. */
@Serializable
data class HomeSnapshot(
    val recent: List<Track> = emptyList(), val mixes: List<Mix> = emptyList(), val library: List<LibraryItem> = emptyList(), val playlists: List<UserPlaylist> = emptyList(),
)

object HomeStore {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val file = LateFile(scope, "home.json", HomeSnapshot.serializer())
    private val _state = MutableStateFlow(HomeSnapshot())
    val state: StateFlow<HomeSnapshot> = _state

    fun init(context: Context) { file.open(context)?.let { _state.value = it; StationLauncher.artists = artists(it) } }

    fun keep(change: (HomeSnapshot) -> HomeSnapshot) {
        val next = change(_state.value)
        if (next == _state.value) return
        _state.value = next
        StationLauncher.artists = artists(next)
        file.save { _state.value }
    }

    /** Déconnexion : rien de ce compte ne reste. */
    fun forget() { _state.value = HomeSnapshot(); StationLauncher.artists = emptyList(); file.delete() }

    /** Tes artistes, du plus présent dans tes écoutes récentes au moins présent, puis ceux de ta bibliothèque. */
    private fun artists(s: HomeSnapshot): List<ArtistSummary> = artistsOf(s.recent + s.library.mapNotNull { it.track })
}

/** Les artistes de ces titres, les plus présents d'abord ; les exclus n'ont pas de station. */
fun artistsOf(tracks: List<Track>): List<ArtistSummary> = tracks
    .filter { it.source != "exclusive" && it.artistSourceId != null }
    .groupBy { "${it.artistRouteSource}:${it.artistSourceId}" }.values.sortedByDescending { it.size }
    .map { g -> g.first().let { t -> ArtistSummary(t.artistRouteSource, t.artistSourceId!!, t.artist, g.firstNotNullOfOrNull { it.coverUrl }) } }

/** Les albums de ces titres, sans doublon, dans l'ordre. [onePerArtist] : pas plus d'un album par artiste. */
fun List<Track>.albums(limit: Int = 16, onePerArtist: Boolean = false, without: Set<String> = emptySet()): List<Album> {
    val seen = without.toMutableSet(); val artists = mutableSetOf<String>(); val out = mutableListOf<Album>()
    for (t in this) {
        val id = t.albumSourceId
        if (t.source == "exclusive" || id == null || !seen.add("${t.source}:$id")) continue
        if (onePerArtist && !artists.add(words(t.artist))) continue
        out += Album(t.source, id, t.album ?: t.title, t.artist, t.artistSourceId, coverUrl = t.coverUrl)
        if (out.size == limit) break
    }
    return out
}

/** Lance les stations : une seule à la fois, avec son rond de chargement et son message en cas d'échec. */
object StationLauncher {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    /** La station qui se prépare. */
    val loadingId = MutableStateFlow<String?>(null)
    /** Tes artistes du moment (tenus par l'accueil) : la matière de « Ta station » et de « Découverte ». */
    var artists: List<ArtistSummary> = emptyList()

    fun start(station: Station) = launch(station.id, station.title) { draw(station.source) }

    fun launch(id: String, title: String, draw: suspend (List<String>) -> List<Track>) {
        if (loadingId.value != null) return
        loadingId.value = id
        scope.launch {
            try { PlayerManager.playStation(title, draw) } catch (e: Exception) { PlayerManager.say(e.message ?: "Impossible pour le moment.") } finally { loadingId.value = null }
        }
    }

    /** Un nouveau tirage, demandé aussi chaque fois que la file s'épuise. */
    private suspend fun draw(source: StationSource): List<Track> = when (source) {
        is StationSource.Radio -> SonaApi.radioTracks(source.id)
        is StationSource.Artist -> SonaApi.artistRadio(source.source, source.id)
        is StationSource.Selection -> {
            DiscoverStore.load(source.id)
            (DiscoverStore.selection(source.id) ?: SonaApi.playlist("deezer", source.id)).tracks.filter { it.isReleased }.shuffled()
        }
        StationSource.Mine, StationSource.Discovery -> {
            val seed = artists.filter { it.source == "deezer" }.take(8).randomOrNull() ?: error("Écoute d'abord quelques titres : cette station part de tes goûts.")
            if (source == StationSource.Mine) SonaApi.artistRadio(seed.source, seed.artistSourceId) else SonaApi.discoverRadio(seed.source, seed.artistSourceId, seed.name)
        }
    }
}

fun ArtistSummary.station() = Station("artist-$id", name, coverUrl = coverUrl, source = StationSource.Artist(source, artistSourceId))
