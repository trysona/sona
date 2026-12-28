package fr.trysona.sona.player

import fr.trysona.sona.connect.ConnectManager
import android.content.Context
import androidx.annotation.OptIn
import androidx.core.net.toUri
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DataSpec
import androidx.media3.datasource.ResolvingDataSource
import androidx.media3.datasource.okhttp.OkHttpDataSource
import androidx.media3.exoplayer.DefaultLoadControl
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.exoplayer.upstream.DefaultLoadErrorHandlingPolicy
import fr.trysona.sona.auth.SupabaseAuth
import fr.trysona.sona.net.Api
import fr.trysona.sona.net.Prefs
import fr.trysona.sona.net.SonaApi
import fr.trysona.sona.net.Track
import fr.trysona.sona.net.credits
import fr.trysona.sona.party.PartyManager
import fr.trysona.sona.player.mix.MixEngine
import fr.trysona.sona.player.mix.MixStudio
import fr.trysona.sona.player.mix.SoundSource
import fr.trysona.sona.player.mix.SoundStore
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import okhttp3.OkHttpClient
import java.time.Instant
import java.util.concurrent.TimeUnit

/** Source d'une radio sans fin : redemande un tirage au serveur quand « À suivre » s'épuise. */
typealias Refill = suspend (alreadyPlayed: List<String>) -> List<Track>

data class SleepTimer(val endsAtMillis: Long?, val endOfTrack: Boolean)

data class PlayerState(
    val queue: List<Track> = emptyList(),
    val index: Int = -1,
    val playing: Boolean = false,
    val buffering: Boolean = false,
    val shuffle: Boolean = false,
    val repeat: Int = Player.REPEAT_MODE_OFF,
    val durationMs: Long = 0,
    val error: String? = null,
    val contextName: String? = null,
    val sleep: SleepTimer? = null,
) {
    val current: Track? get() = queue.getOrNull(index)
    val upNext: List<Track> get() = if (index in queue.indices) queue.drop(index + 1) else emptyList()
}

/**
 * Lecteur de Sona (équivalent de `PlayerManager.swift`, étape 2 : file d'attente, radios sans fin, aléatoire/répétition,
 * minuteur, écoutes envoyées au serveur). La lecture elle-même est un ExoPlayer partagé avec le service média
 * ([PlaybackService]) : notification, écran verrouillé et boutons Bluetooth viennent de la MediaSession.
 */
@OptIn(UnstableApi::class)
object PlayerManager {
    lateinit var player: ExoPlayer
        private set
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val _state = MutableStateFlow(PlayerState())
    val state: StateFlow<PlayerState> = _state

    private var refill: Refill? = null
    private var refilling = false
    private var played = mutableListOf<String>()
    private var originalUpNext: List<Track>? = null
    private var sleepJob: Job? = null
    private var failures = 0
    /** Titre déjà relancé après une coupure de réseau. */
    private var retried: String? = null

    // Écoute en cours, pour l'enregistrer quand elle se termine.
    private var listenTrack: Track? = null
    private var listenStart: Instant = Instant.now()
    private var listened = 0.0
    private var lastTick = 0L

    var quality: String
        get() = Prefs.getString("quality", "best")
        set(v) = Prefs.putString("quality", v)

    fun init(context: Context) {
        val client: OkHttpClient = Api.http.newBuilder().readTimeout(180, TimeUnit.SECONDS).build()
        // Jeton frais à chaque ouverture de flux : celui du compte est court.
        val network = ResolvingDataSource.Factory(OkHttpDataSource.Factory(client)) { spec: DataSpec ->
            val token = runBlocking { try { SupabaseAuth.freshAccessToken() } catch (e: java.io.IOException) { null } } ?: Prefs.bearer
            spec.withAdditionalHeaders(mapOf("Authorization" to "Bearer $token"))
        }
        // Titres téléchargés lus sur place ; les autres gardés au passage, pour qu'AutoMix étudie exactement ce qu'on entend.
        val factory = SoundSource.Factory(network)
        MixStudio.http = network
        player = ExoPlayer.Builder(context, MixEngine.renderers(context))
            // Changement de réseau en route (Wi-Fi quitté, écran éteint) : on insiste avant de déclarer le titre illisible.
            .setMediaSourceFactory(DefaultMediaSourceFactory(context).setDataSourceFactory(factory).setLoadErrorHandlingPolicy(DefaultLoadErrorHandlingPolicy(8)))
            .setAudioAttributes(AudioAttributes.Builder().setUsage(C.USAGE_MEDIA).setContentType(C.AUDIO_CONTENT_TYPE_MUSIC).build(), true)
            .setHandleAudioBecomingNoisy(true)
            .setWakeMode(C.WAKE_MODE_NETWORK)
            // Le son part dès une demi-seconde d'avance ; le titre et le suivant se chargent ensuite d'une traite : écran éteint,
            // l'enchaînement ne dépend plus du réseau.
            .setLoadControl(
                DefaultLoadControl.Builder().setBufferDurationsMs(600_000, 900_000, 500, 1_500)
                    .setTargetBufferBytes(BUFFER_BYTES).setPrioritizeTimeOverSizeThresholds(false).build(),
            )
            .build()
        // Un « suivant » avant la fin du chargement : ses dix premières secondes sont déjà là.
        player.preloadConfiguration = ExoPlayer.PreloadConfiguration(10_000_000L)
        player.addListener(Listener())
        MixEngine.attach(player)
        dataFactory = factory
        appContext = context.applicationContext
        scope.launch { while (true) { delay(200); tickFade(); tickMix() } }
    }

    /** Deux ou trois titres en AAC ; un sans-perte entier. */
    private const val BUFFER_BYTES = 48 * 1024 * 1024

    fun uriFor(t: Track) = DownloadManager.file(t)?.toUri() ?: SonaApi.streamUrl(t.source, t.sourceId, quality).toUri()

    private fun item(t: Track): MediaItem = MediaItem.Builder()
        .setMediaId(t.id)
        .setUri(DownloadManager.file(t)?.toUri() ?: SonaApi.streamUrl(t.source, t.sourceId, quality).toUri())
        .setMediaMetadata(card(t)).build()

    /** La fiche de l'écran verrouillé, invités compris. */
    private fun card(t: Track) = MediaMetadata.Builder().setTitle(t.shownTitle).setArtist(t.artistLine).setAlbumTitle(t.album).setArtworkUri(t.coverUrl?.toUri()).build()

    // MARK: - Lancer

    /** Joue [tracks] à partir de [index]. [refill] : radio sans fin (tirage demandé quand la file s'épuise). */
    /** [here] : sur ce téléphone quoi qu'il arrive ; sinon, sur l'appareil piloté s'il y en a un (Sona Connect). */
    fun play(tracks: List<Track>, index: Int = 0, name: String? = null, refill: Refill? = null, here: Boolean = false) {
        // Le même titre deux fois (playlist) ferait revenir « suivant » en arrière.
        val playable = tracks.filter { it.isReleased }.distinctBy { it.id }
        if (playable.isEmpty()) return
        val start = tracks.getOrNull(index)?.let { s -> playable.indexOfFirst { it.id == s.id } }?.coerceAtLeast(0) ?: 0
        if (!here) ConnectManager.chosen?.let { ConnectManager.play(playable, start, name, it); return }
        this.refill = refill
        failures = 0; retried = null
        played = mutableListOf()
        originalUpNext = null
        _state.update { it.copy(queue = playable, index = start, shuffle = false, error = null, contextName = name) }
        player.setMediaItems(playable.map(::item), start, 0)
        player.prepare(); player.play()
    }

    fun play(track: Track, context: List<Track> = emptyList(), name: String? = null) {
        val list = if (context.any { it.id == track.id }) context else listOf(track) + context
        play(list, list.indexOfFirst { it.id == track.id }, name)
    }

    fun playShuffled(tracks: List<Track>, name: String? = null) = play(tracks.shuffled(), 0, name)

    /** Radio : un premier tirage, puis d'autres tant que la file s'épuise. */
    suspend fun playStation(name: String?, fetch: Refill) {
        val first = fetch(emptyList())
        if (first.isEmpty()) error("Cette station n'a rien renvoyé.")
        play(first, 0, name, fetch)
    }


    fun playNext(tracks: List<Track>) = insert(tracks, atNext = true)
    fun playLater(tracks: List<Track>) = insert(tracks, atNext = false)

    private fun insert(tracks: List<Track>, atNext: Boolean) {
        val s = _state.value
        if (s.queue.isEmpty()) { play(tracks); return }
        // Un titre ne figure jamais deux fois : il quitte sa place avant d'en prendre une nouvelle.
        val taken = (if (atNext) listOfNotNull(s.current) else listOfNotNull(s.current) + s.upNext).map { it.id }.toSet()
        val fresh = tracks.distinctBy { it.id }.filter { it.id !in taken }
        if (fresh.isEmpty()) return
        val ids = fresh.map { it.id }.toSet()
        for (i in s.queue.indices.reversed()) if (s.queue[i].id in ids) removeAt(i)
        val now = _state.value
        val at = if (atNext) now.index + 1 else now.queue.size
        _state.update { it.copy(queue = it.queue.toMutableList().apply { addAll(at, fresh) }) }
        player.addMediaItems(at, fresh.map(::item))
        if (atNext) Ahead.announce(fresh)
    }

    /** Petit message en bas de l'écran (« Lu juste après »). */
    fun say(text: String) = android.widget.Toast.makeText(appContext, text, android.widget.Toast.LENGTH_SHORT).show()

    // MARK: - Invités et titres suivants

    private var featsJob: Job? = null
    private var aheadJob: Job? = null

    /** Va chercher les invités du titre en cours, puis met à jour la file et l'écran verrouillé. */
    private fun loadFeats(track: Track) {
        featsJob?.cancel()
        if (!track.artists.isNullOrEmpty() || track.source !in setOf("deezer", "spotify")) return
        featsJob = scope.launch {
            val artists = runCatching { SonaApi.credits(track) }.getOrNull()?.takeIf { it.isNotEmpty() } ?: return@launch
            // La file a pu changer entre-temps.
            val at = _state.value.index
            if (_state.value.current != track || at != player.currentMediaItemIndex) return@launch
            val full = track.copy(artists = artists)
            _state.update { s -> s.copy(queue = s.queue.toMutableList().also { it[at] = full }) }
            // Même adresse (karaoké compris), seule la fiche change : la lecture continue sans coupure.
            if (full.artistLine != track.artistLine) player.replaceMediaItem(at, player.getMediaItemAt(at).buildUpon().setMediaMetadata(card(full)).build())
        }
    }

    /** Les trois titres suivants, annoncés une fois celui-ci lancé : il garde la priorité. */
    private fun announceUpcoming() {
        aheadJob?.cancel()
        aheadJob = scope.launch { delay(3_000); Ahead.announce(_state.value.upNext.take(3)) }
    }

    // MARK: - Commandes

    fun togglePlayPause() {
        if (player.isPlaying) { player.pause(); return }
        // Après une panne ou à la fin de la file, « lecture » doit repartir.
        failures = 0; retried = null
        if (player.playbackState == Player.STATE_IDLE) player.prepare()
        if (player.playbackState == Player.STATE_ENDED) player.seekToDefaultPosition()
        player.play()
    }
    fun next() { if (player.hasNextMediaItem()) player.seekToNextMediaItem() else maybeAppendThen { if (player.hasNextMediaItem()) player.seekToNextMediaItem() } }

    /** Comme Musique : plus de 3 s écoulées, « précédent » revient au début du titre. */
    fun previous() { if (player.currentPosition > 3000 || !player.hasPreviousMediaItem()) player.seekTo(0) else player.seekToPreviousMediaItem() }
    /** Le titre d'avant, même bien entamé (glissement du mini-lecteur) ; le début de celui-ci s'il n'y en a pas. */
    fun previousTrack() { if (player.hasPreviousMediaItem()) player.seekToPreviousMediaItem() else player.seekTo(0) }
    /** Y a-t-il un suivant ? En « répéter tout » ou en radio, toujours. */
    val canNext get() = _state.value.upNext.isNotEmpty() || _state.value.repeat == Player.REPEAT_MODE_ALL || refill != null

    /** Déconnexion : la musique s'arrête et la file est oubliée. */
    fun forgetAccount() {
        setSleepTimer(null)
        listenTrack = null
        featsJob?.cancel(); aheadJob?.cancel()
        fr.trysona.sona.net.ExclusiveStore.clear(); Likes.clear(); Pins.clear(); fr.trysona.sona.system.WidgetFeed.forget(); HomeStore.forget(); fr.trysona.sona.ui.HomeFeed.forget(); fr.trysona.sona.ui.forgetLibrary()
        refill = null; originalUpNext = null; played = mutableListOf()
        player.stop(); player.clearMediaItems()
        MixEngine.reset(); SoundStore.clear()
        _state.value = PlayerState(repeat = player.repeatMode)
    }

    fun seekTo(ms: Long) = player.seekTo(ms)
    fun skipTo(index: Int) { if (index in _state.value.queue.indices) { player.seekToDefaultPosition(index); player.play() } }

    fun removeAt(index: Int) {
        val s = _state.value
        if (index !in s.queue.indices || index == s.index) return
        _state.update { it.copy(queue = it.queue.toMutableList().apply { removeAt(index) }, index = if (index < it.index) it.index - 1 else it.index) }
        player.removeMediaItem(index)
    }

    fun move(from: Int, to: Int) {
        val s = _state.value
        if (from == to || from !in s.queue.indices || to !in s.queue.indices || from == s.index || to <= s.index) return
        _state.update { st -> st.copy(queue = st.queue.toMutableList().apply { add(to, removeAt(from)) }) }
        player.moveMediaItem(from, to)
    }

    /** Aléatoire : mélange « À suivre » (l'ordre d'origine revient en le coupant), comme sur iOS. */
    fun toggleShuffle() {
        val s = _state.value
        if (s.index !in s.queue.indices) return
        val head = s.queue.take(s.index + 1)
        val upcoming = s.queue.drop(s.index + 1)
        val newUp = if (!s.shuffle) { originalUpNext = upcoming; upcoming.shuffled() } else {
            // Un titre retiré pendant l'aléatoire ne revient pas ; un titre ajouté reste, à la suite.
            val original = originalUpNext.orEmpty()
            original.filter { o -> upcoming.any { it.id == o.id } } + upcoming.filter { u -> original.none { it.id == u.id } }
        }
        _state.update { it.copy(queue = head + newUp, shuffle = !s.shuffle) }
        if (s.index + 1 < player.mediaItemCount) player.removeMediaItems(s.index + 1, player.mediaItemCount)
        player.addMediaItems(newUp.map(::item))
    }

    fun cycleRepeat() {
        val next = when (player.repeatMode) { Player.REPEAT_MODE_OFF -> Player.REPEAT_MODE_ALL; Player.REPEAT_MODE_ALL -> Player.REPEAT_MODE_ONE; else -> Player.REPEAT_MODE_OFF }
        player.repeatMode = next
        _state.update { it.copy(repeat = next) }
    }

    fun setSleepTimer(timer: SleepTimer?) {
        sleepJob?.cancel()
        _state.update { it.copy(sleep = timer) }
        val ends = timer?.endsAtMillis ?: return
        sleepJob = scope.launch {
            delay((ends - System.currentTimeMillis()).coerceAtLeast(0))
            player.pause(); _state.update { it.copy(sleep = null) }
        }
    }

    fun positionMs() = player.currentPosition

    // MARK: - AutoMix (voir `mix/MixEngine.kt`)

    private fun tickMix() {
        val s = _state.value
        // La durée du titre arrive parfois après son début : le lecteur ne prévient pas quand il enchaîne.
        val length = player.duration
        if (length > 0 && length != s.durationMs && player.currentMediaItemIndex == s.index) _state.update { it.copy(durationMs = length) }
        val i = player.currentMediaItemIndex
        val here = MixEngine.uid(player, i)
        MixEngine.tick(if (here == null) null else mixScene(s, i, here), here)
    }

    /** Les deux titres à enchaîner ; rien quand un mix n'a pas lieu d'être. */
    private fun mixScene(s: PlayerState, i: Int, here: Any): MixEngine.Scene? {
        if (!MixEngine.on.value || swapping || waking || Karaoke.on.value || s.index != i || s.sleep?.endOfTrack == true) return null
        if (s.repeat == Player.REPEAT_MODE_ONE || player.playbackState == Player.STATE_IDLE || PartyManager.state.value != null) return null
        val a = s.current ?: return null
        val b = s.queue.getOrNull(i + 1) ?: return null
        val there = MixEngine.uid(player, i + 1) ?: return null
        if (player.getMediaItemAt(i).mediaId != a.id || player.getMediaItemAt(i + 1).mediaId != b.id) return null
        fun side(t: Track, uid: Any, index: Int) = MixEngine.Side(t, uid, player.getMediaItemAt(index).localConfiguration?.uri ?: uriFor(t))
        return MixEngine.Scene(side(a, here, i), side(b, there, i + 1), inAlbumOrder(a, b, s.shuffle, s.contextName))
    }

    internal fun sameAlbum(a: Track, b: Track): Boolean {
        if (a.albumSourceId != null && b.albumSourceId != null) return a.albumSourceId == b.albumSourceId
        return a.album != null && a.album.equals(b.album, ignoreCase = true) && a.artist == b.artist
    }

    /** L'album lui-même est écouté ([list] porte son nom), dans l'ordre. Dans une playlist, deux titres du même album se mixent comme les autres. */
    internal fun inAlbumOrder(a: Track, b: Track, shuffled: Boolean, list: String?): Boolean {
        if (shuffled || !sameAlbum(a, b) || a.album.isNullOrBlank() || !a.album.trim().equals(list?.trim(), ignoreCase = true)) return false
        val from = a.trackNumber ?: return true; val to = b.trackNumber ?: return true
        val disc = a.discNumber ?: 1; val next = b.discNumber ?: 1
        return if (disc == next) to == from + 1 else next == disc + 1 && to == 1
    }

    // MARK: - Fondu enchaîné (ancien AutoMix), karaoké

    internal var dataFactory: androidx.media3.datasource.DataSource.Factory? = null
    internal lateinit var appContext: Context
    private var swapping = false

    /** Ancien fondu, en secondes (0 : coupé) : le titre s'efface puis le suivant monte. Sans effet quand AutoMix est allumé. */
    var fadeSeconds: Int
        get() = Prefs.getString("fadeSeconds", "0").toIntOrNull() ?: 0
        set(v) = Prefs.putString("fadeSeconds", v.toString())

    private var fadeFactor = 1f
    private fun applyVolume() { player.volume = fadeFactor.coerceIn(0f, 1f) }

    private fun tickFade() {
        if (waking) return
        val fade = if (MixEngine.on.value) 0L else fadeSeconds * 1000L
        var f = 1f
        val dur = player.duration
        if (fade > 0 && player.isPlaying && dur > 0 && !swapping) {
            val pos = player.currentPosition
            val out = if (player.hasNextMediaItem() || refill != null) ((dur - pos).toFloat() / fade).coerceIn(0f, 1f) else 1f
            val inn = (pos.toFloat() / fade).coerceIn(0f, 1f)
            f = minOf(out, inn).coerceAtLeast(0.08f)
        }
        if (f != fadeFactor) { fadeFactor = f; applyVolume() }
    }

    /** Remplace la source du titre en cours (pistes karaoké…) en gardant la position ; [uri] null : retour à l'original. */
    fun swapCurrentUri(uri: android.net.Uri?) {
        val s = _state.value
        val t = s.current ?: return
        val pos = player.currentPosition
        val wasPlaying = player.playWhenReady
        swapping = true
        val base = item(t)
        val item = if (uri == null) base else base.buildUpon().setUri(uri).build()
        player.replaceMediaItem(s.index, item)
        player.seekTo(s.index, pos)
        player.playWhenReady = wasPlaying
        scope.launch { delay(800); swapping = false }
    }

    /** Lecteur auxiliaire (piste de voix du karaoké), même source de données que le principal. */
    fun newAuxPlayer(): ExoPlayer = ExoPlayer.Builder(appContext)
        .setMediaSourceFactory(DefaultMediaSourceFactory(appContext).setDataSourceFactory(dataFactory!!)).build()

    /** Réveil : lance les titres en faisant monter le son sur une minute. */
    private var waking = false
    fun startWake(tracks: List<Track>) {
        if (tracks.isEmpty()) return
        play(tracks, 0, "Réveil", here = true); waking = true
        scope.launch {
            for (i in 1..60) { fadeFactor = i / 60f; applyVolume(); delay(1000) }
            fadeFactor = 1f; applyVolume(); waking = false
        }
    }

    // MARK: - File sans fin

    private fun maybeAppendThen(after: () -> Unit = {}) {
        val r = refill ?: return
        if (refilling) return
        refilling = true
        scope.launch {
            try {
                val more = r(played).filter { n -> _state.value.queue.none { it.id == n.id } }
                if (more.isNotEmpty()) { insert(more, atNext = false); after() }
            } catch (_: Exception) { /* on réessaiera au prochain titre */ } finally { refilling = false }
        }
    }

    // MARK: - Écoutes

    private fun closeListen() {
        val t = listenTrack ?: return
        accumulate()
        // Le lecteur est peut-être déjà passé au titre suivant : c'est la durée retenue pour celui-ci qui compte.
        Scrobbler.record(t, listenStart, listened, (_state.value.durationMs.takeIf { it > 0 && _state.value.current?.id == t.id } ?: ((t.durationSeconds ?: 0) * 1000L)) / 1000.0)
        listenTrack = null
    }

    private fun accumulate() {
        val now = System.currentTimeMillis()
        if (lastTick != 0L && player.isPlaying) listened += (now - lastTick) / 1000.0
        lastTick = if (player.isPlaying) now else 0L
    }

    private class Listener : Player.Listener {
        override fun onMediaItemTransition(mediaItem: MediaItem?, reason: Int) {
            if (swapping) { _state.update { it.copy(index = player.currentMediaItemIndex) }; return }
            closeListen()
            val idx = player.currentMediaItemIndex
            val track = _state.value.queue.getOrNull(idx)
            _state.update { it.copy(index = idx, durationMs = 0, error = null) }
            if (track != null) {
                listenTrack = track; listenStart = Instant.now(); listened = 0.0; lastTick = if (player.isPlaying) System.currentTimeMillis() else 0L
                played += track.id
                if (track.id != retried) retried = null
                loadFeats(track); announceUpcoming()
                scope.launch(Dispatchers.IO) { runCatching { SonaApi.nowPlaying(track, 0.0) } }
                if (_state.value.sleep?.endOfTrack == true && reason == Player.MEDIA_ITEM_TRANSITION_REASON_AUTO) {
                    player.pause(); _state.update { it.copy(sleep = null) }
                }
                if (_state.value.queue.size - idx <= 3) maybeAppendThen()
            }
        }

        override fun onPositionDiscontinuity(old: Player.PositionInfo, new: Player.PositionInfo, reason: Int) {
            if (reason == Player.DISCONTINUITY_REASON_SEEK || reason == Player.DISCONTINUITY_REASON_SEEK_ADJUSTMENT) MixEngine.sought()
        }

        override fun onIsPlayingChanged(isPlaying: Boolean) {
            accumulate()
            lastTick = if (isPlaying) System.currentTimeMillis() else 0L
            if (isPlaying) failures = 0
            _state.update { it.copy(playing = isPlaying, error = if (isPlaying) null else it.error) }
            val t = listenTrack ?: return
            // Pause : plus « en train d'écouter » pour les amis.
            scope.launch(Dispatchers.IO) { runCatching { if (isPlaying) SonaApi.nowPlaying(t, player.currentPosition / 1000.0) else SonaApi.stopNowPlaying() } }
        }

        override fun onPlaybackStateChanged(state: Int) {
            _state.update { it.copy(buffering = state == Player.STATE_BUFFERING, durationMs = player.duration.takeIf { d -> d > 0 } ?: it.durationMs) }
            if (state == Player.STATE_ENDED) {
                closeListen()
                // Fin de la file : si une radio est branchée, on continue ; sinon silence.
                maybeAppendThen { player.seekToNextMediaItem(); player.play() }
            }
        }

        override fun onPlayerError(error: PlaybackException) {
            // Une coupure de passage : le même titre repart une fois d'où il en était, avant de passer au suivant.
            val id = _state.value.current?.id
            if (id != null && retried != id && error.errorCode in 2000..2999) { retried = id; player.prepare(); return }
            // Sans réseau, tous les titres échouent : on s'arrête au lieu de vider la file.
            if (++failures >= 3 || !player.hasNextMediaItem()) {
                player.pause()
                _state.update { it.copy(error = "Lecture impossible : vérifie la connexion, puis appuie sur lecture.") }
                return
            }
            say("Ce titre ne se lit pas, je passe au suivant.")
            player.seekToNextMediaItem(); player.prepare(); player.play()
        }
    }
}
