package fr.sona.tv

import android.app.Application
import android.content.Intent
import android.net.Uri
import android.view.KeyEvent
import androidx.core.graphics.drawable.toBitmap
import androidx.palette.graphics.Palette
import coil.imageLoader
import coil.request.ImageRequest
import coil.request.SuccessResult
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.datasource.DataSource
import androidx.media3.datasource.DefaultHttpDataSource
import androidx.media3.exoplayer.DefaultLoadControl
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.net.URLEncoder

/**
 * Tout ce que l'app sait de la lecture : file, titre en cours, paroles, appareils Sona Connect.
 * Vit tant que le processus vit ; le service de lecture (PlaybackService) le garde éveillé.
 */
object Hub {
    lateinit var app: Application
        private set
    lateinit var settings: Settings
        private set
    lateinit var api: Api
        private set

    val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    val loggedIn = MutableStateFlow(false)
    val queue = MutableStateFlow<List<Track>>(emptyList())
    val index = MutableStateFlow(0)
    val queueName = MutableStateFlow("")
    val playing = MutableStateFlow(false)
    val buffering = MutableStateFlow(false)
    val positionMs = MutableStateFlow(0L)
    val durationMs = MutableStateFlow(0L)
    val shuffle = MutableStateFlow(false)
    val repeat = MutableStateFlow(Player.REPEAT_MODE_OFF)
    val lyrics = MutableStateFlow<LyricsOut?>(null)
    val devices = MutableStateFlow<List<ConnectDevice>>(emptyList())
    val activeDeviceId = MutableStateFlow<String?>(null)
    val session = MutableStateFlow<SessionOut?>(null)
    val message = MutableStateFlow<String?>(null)

    /** Les titres aimés (`source:id`), pour le cœur du lecteur. */
    val liked = MutableStateFlow<Set<String>>(emptySet())

    /** Couleur dominante (sombre) de la pochette en cours : fond du lecteur, comme dans Musique. */
    val coverColor = MutableStateFlow<Int?>(null)

    /** Écran gardé allumé tant que la musique joue (réglage). */
    val keepScreenOn = MutableStateFlow(true)

    /** Fin du minuteur de sommeil (ms), s'il est réglé. */
    val sleepEndsAt = MutableStateFlow<Long?>(null)

    /** Le clip du titre en cours, s'il en a un : son bouton n'apparaît qu'alors. */
    val clip = MutableStateFlow<ClipInfo?>(null)

    /** Le titre dont le menu (ou l'ajout à une playlist) est ouvert. */
    val menuFor = MutableStateFlow<Track?>(null)
    val playlistFor = MutableStateFlow<Track?>(null)

    private var player: ExoPlayer? = null
    private var clipJob: Job? = null
    private var aheadJob: Job? = null
    /** Titre déjà relancé une fois après une coupure. */
    private var retried: String? = null
    private var lyricsJob: Job? = null
    private var featsJob: Job? = null
    private var connectJob: Job? = null
    private var tickerJob: Job? = null
    private var coverJob: Job? = null
    private var sleepJob: Job? = null
    private var likedJob: Job? = null

    /** Titres illisibles d'affilée : au-delà de quelques-uns, on arrête au lieu de défiler toute la file. */
    private var failures = 0

    /** « Je viens de lancer la lecture ici » : les autres appareils se mettent en pause. */
    private var claimNext = false

    /** Réveille la boucle Sona Connect pour qu'elle publie tout de suite l'état. */
    private val kick = Channel<Unit>(Channel.CONFLATED)

    val current: Track? get() = queue.value.getOrNull(index.value)

    fun init(application: Application) {
        if (this::app.isInitialized) return
        app = application
        settings = Settings(application)
        api = Api(settings)
        loggedIn.value = settings.token.isNotBlank()
        keepScreenOn.value = settings.keepScreenOn
        if (loggedIn.value) loadLiked()
    }

    fun setKeepScreenOn(keep: Boolean) {
        settings.keepScreenOn = keep
        keepScreenOn.value = keep
    }

    // ── Lecteur ──────────────────────────────────────────────────────────────

    /** Accès au serveur pour les lecteurs (musique et clips). Le jeton est relu à chaque requête : une reconnexion n'oblige pas à tout reconstruire. */
    fun dataSource(): DataSource.Factory {
        val http = DefaultHttpDataSource.Factory()
            .setConnectTimeoutMs(30_000)
            .setReadTimeoutMs(60_000)
            .setAllowCrossProtocolRedirects(true)
        return DataSource.Factory {
            http.createDataSource().also { it.setRequestProperty("Authorization", "Bearer ${settings.token}") }
        }
    }

    fun player(): ExoPlayer {
        player?.let { return it }
        val p = ExoPlayer.Builder(app)
            .setMediaSourceFactory(DefaultMediaSourceFactory(app).setDataSourceFactory(dataSource()))
            // Le son part dès une demi-seconde d'avance (2,5 s d'origine) ; la suite se charge bien plus vite qu'on ne l'écoute.
            .setLoadControl(DefaultLoadControl.Builder().setBufferDurationsMs(50_000, 50_000, 500, 2_000).build())
            .setAudioAttributes(musicAttributes(), true)
            .setHandleAudioBecomingNoisy(true)
            .setWakeMode(C.WAKE_MODE_NETWORK)
            .build()
        p.addListener(object : Player.Listener {
            override fun onIsPlayingChanged(isPlaying: Boolean) {
                playing.value = isPlaying
                if (isPlaying) failures = 0
                kick.trySend(Unit)
            }

            override fun onMediaItemTransition(mediaItem: MediaItem?, reason: Int) {
                if (p.mediaItemCount > 0) index.value = p.currentMediaItemIndex
                loadLyrics()
                loadCoverColor()
                loadFeats()
                loadClip()
                if (current?.key != retried) retried = null
                announceUpcoming()
                kick.trySend(Unit)
            }

            override fun onPlaybackStateChanged(state: Int) {
                buffering.value = state == Player.STATE_BUFFERING
                kick.trySend(Unit)
            }

            override fun onShuffleModeEnabledChanged(shuffleModeEnabled: Boolean) {
                shuffle.value = shuffleModeEnabled
                kick.trySend(Unit)
            }

            override fun onRepeatModeChanged(repeatMode: Int) {
                repeat.value = repeatMode
                kick.trySend(Unit)
            }

            override fun onPlayerError(error: PlaybackException) {
                // Une coupure de passage : le même titre repart une fois d'où il en était, avant de passer au suivant.
                val key = current?.key
                if (key != null && retried != key && error.errorCode in 2000..2999) {
                    retried = key
                    p.prepare()
                    return
                }
                // Sans réseau, tous les titres échouent : avec la répétition, on tournerait sans fin.
                if (++failures >= 3 || !p.hasNextMediaItem()) {
                    message.value = "Lecture impossible : vérifie la connexion, puis appuie sur lecture."
                    p.pause()
                    return
                }
                message.value = "Ce titre ne se lit pas, je passe au suivant."
                p.seekToNextMediaItem()
                p.prepare()
            }
        })
        player = p
        // Le système avait coupé le service en arrière-plan : la file affichée reprend là où elle en était.
        if (queue.value.isNotEmpty()) p.setMediaItems(queue.value.map(::mediaItem), index.value.coerceIn(0, queue.value.lastIndex), positionMs.value)
        startTicker()
        return p
    }

    fun releasePlayer() {
        tickerJob?.cancel()
        player?.release()
        player = null
        playing.value = false
    }

    private fun musicAttributes() = AudioAttributes.Builder()
        .setUsage(C.USAGE_MEDIA)
        .setContentType(C.AUDIO_CONTENT_TYPE_MUSIC)
        .build()

    /** La position à l'instant (et non au dernier battement) : pour les paroles mot par mot. */
    fun preciseMs(): Long = player?.takeIf { it.mediaItemCount > 0 }?.currentPosition ?: positionMs.value

    private fun startTicker() {
        tickerJob?.cancel()
        tickerJob = scope.launch {
            while (isActive) {
                player?.let { p ->
                    positionMs.value = p.currentPosition
                    val d = p.duration
                    durationMs.value = if (d == C.TIME_UNSET || d <= 0) {
                        (current?.durationSeconds ?: 0) * 1000L
                    } else d
                }
                delay(250)
            }
        }
    }

    /** Sona revient à l'écran. Le système arrête le service peu après qu'on a quitté l'app, sans fermer l'écran : au retour,
     * la TV n'était plus joignable (« Éteint » sur le téléphone) et montrait la dernière lecture connue. */
    fun onShown() {
        ensureService()
        startConnect()
        kick.trySend(Unit)
    }

    /** Démarre le service de lecture (notification, session média, Sona Connect). */
    fun ensureService() {
        try {
            app.startService(Intent(app, PlaybackService::class.java))
        } catch (_: IllegalStateException) {
            // App en arrière-plan : le service tourne déjà ou démarrera à la prochaine ouverture.
        }
    }

    private fun mediaItem(t: Track): MediaItem {
        fun enc(s: String) = URLEncoder.encode(s, "UTF-8").replace("+", "%20")
        val meta = MediaMetadata.Builder()
            .setTitle(t.title)
            .setArtist(t.artistLine)
            .setAlbumTitle(t.album)
            .setArtworkUri(t.coverUrl?.let { Uri.parse(it) })
            .build()
        return MediaItem.Builder()
            .setMediaId("${t.source}:${t.sourceId}")
            .setUri("${settings.server}/stream/${enc(t.source)}/${enc(t.sourceId)}")
            .setMediaMetadata(meta)
            .build()
    }

    fun playQueue(
        tracks: List<Track>,
        start: Int = 0,
        name: String = "",
        positionSec: Double = 0.0,
        play: Boolean = true,
    ) {
        if (tracks.isEmpty()) return
        failures = 0
        ensureService()
        val p = player()
        // File plafonnée : une fenêtre autour du titre choisi (au-delà du 150ᵉ, un autre se lançait).
        val chosen = start.coerceIn(0, tracks.lastIndex)
        val first = (chosen - 20).coerceIn(0, maxOf(0, tracks.size - MAX_QUEUE))
        val list = tracks.subList(first, minOf(tracks.size, first + MAX_QUEUE)).toList()
        val from = chosen - first
        queue.value = list
        queueName.value = name
        index.value = from
        p.setMediaItems(list.map(::mediaItem), from, (positionSec * 1000).toLong())
        p.prepare()
        p.playWhenReady = play
        if (play) claimNext = true
        loadLyrics()
        loadCoverColor()
        kick.trySend(Unit)
    }

    /** « Lire ensuite » : juste après le titre en cours. */
    fun playNext(t: Track) = insert(t, (player?.currentMediaItemIndex ?: 0) + 1, "Lu juste après")

    /** « Ajouter à la file » : tout au bout. */
    fun playLater(t: Track) = insert(t, queue.value.size, "Ajouté à la file")

    private fun insert(t: Track, at: Int, done: String) {
        val p = player
        if (p == null || queue.value.isEmpty()) {
            playQueue(listOf(t))
            return
        }
        val place = at.coerceIn(0, queue.value.size)
        queue.value = queue.value.toMutableList().also { it.add(place, t) }
        p.addMediaItem(place, mediaItem(t))
        index.value = p.currentMediaItemIndex
        Ahead.announce(listOf(t))
        message.value = done
        kick.trySend(Unit)
    }

    /** Les trois titres suivants, annoncés une fois celui-ci lancé : il garde la priorité. */
    private fun announceUpcoming() {
        aheadJob?.cancel()
        aheadJob = scope.launch {
            delay(3_000)
            val p = player ?: return@launch
            val upcoming = mutableListOf<Track>()
            var i = p.currentMediaItemIndex
            while (upcoming.size < 3) {
                i = p.currentTimeline.getNextWindowIndex(i, Player.REPEAT_MODE_OFF, p.shuffleModeEnabled)
                if (i == C.INDEX_UNSET) break
                queue.value.getOrNull(i)?.let(upcoming::add)
            }
            Ahead.announce(upcoming)
        }
    }

    fun toggle() {
        val p = player ?: return
        // Après une erreur ou à la fin de la file, « lecture » doit repartir.
        if (p.playbackState == Player.STATE_IDLE) {
            failures = 0
            p.prepare()
            p.play()
            claimNext = true
            return
        }
        if (p.playbackState == Player.STATE_ENDED) {
            p.seekTo(0, 0)
            p.play()
            claimNext = true
            return
        }
        if (p.playWhenReady) p.pause() else {
            p.play()
            claimNext = true
        }
    }

    fun pause() { player?.pause() }

    fun resume() { player?.play() }

    fun next() { player?.takeIf { it.hasNextMediaItem() }?.seekToNextMediaItem() }

    fun previous() {
        val p = player ?: return
        if (p.currentPosition > 3000 || !p.hasPreviousMediaItem()) p.seekTo(0) else p.seekToPreviousMediaItem()
    }

    fun seekTo(seconds: Double) { player?.seekTo((seconds * 1000).toLong()) }

    /** Avance ou recule de `deltaMs` (flèches gauche/droite de la télécommande sur la barre de lecture). */
    fun seekBy(deltaMs: Long) {
        val p = player ?: return
        val end = p.duration.takeIf { it != C.TIME_UNSET && it > 0 } ?: Long.MAX_VALUE
        p.seekTo((p.currentPosition + deltaMs).coerceIn(0L, end))
    }

    /** Clip à l'écran : les touches média le pilotent. */
    var clipPlayer: ClipPlayer? = null

    /** Touches média de la télécommande (lecture/pause, suivant, précédent, avance/retour rapide). */
    fun mediaKey(keyCode: Int): Boolean {
        clipPlayer?.let { c ->
            when (keyCode) {
                KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE, KeyEvent.KEYCODE_HEADSETHOOK -> c.toggle()
                KeyEvent.KEYCODE_MEDIA_PLAY -> c.player.play()
                KeyEvent.KEYCODE_MEDIA_PAUSE, KeyEvent.KEYCODE_MEDIA_STOP -> c.player.pause()
                KeyEvent.KEYCODE_MEDIA_FAST_FORWARD, KeyEvent.KEYCODE_MEDIA_NEXT -> c.seekBy(15_000)
                KeyEvent.KEYCODE_MEDIA_REWIND, KeyEvent.KEYCODE_MEDIA_PREVIOUS -> c.seekBy(-15_000)
                else -> return false
            }
            return true
        }
        when (keyCode) {
            KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE, KeyEvent.KEYCODE_HEADSETHOOK -> toggle()
            KeyEvent.KEYCODE_MEDIA_PLAY -> if (player?.playWhenReady != true) toggle()
            KeyEvent.KEYCODE_MEDIA_PAUSE -> player?.pause()
            KeyEvent.KEYCODE_MEDIA_NEXT -> next()
            KeyEvent.KEYCODE_MEDIA_PREVIOUS -> previous()
            KeyEvent.KEYCODE_MEDIA_FAST_FORWARD -> seekBy(15_000)
            KeyEvent.KEYCODE_MEDIA_REWIND -> seekBy(-15_000)
            KeyEvent.KEYCODE_MEDIA_STOP -> player?.pause()
            else -> return false
        }
        return true
    }

    /** « À suivre » : lance le titre d'index `i` de la file. */
    fun jumpTo(i: Int) {
        val p = player ?: return
        if (i in 0 until p.mediaItemCount) {
            p.seekTo(i, 0)
            p.play()
            claimNext = true
        }
    }

    fun toggleShuffle() { player?.let { it.shuffleModeEnabled = !it.shuffleModeEnabled } }

    fun cycleRepeat() {
        val p = player ?: return
        p.repeatMode = when (p.repeatMode) {
            Player.REPEAT_MODE_OFF -> Player.REPEAT_MODE_ALL
            Player.REPEAT_MODE_ALL -> Player.REPEAT_MODE_ONE
            else -> Player.REPEAT_MODE_OFF
        }
    }

    // ── Paroles ──────────────────────────────────────────────────────────────

    private fun loadLyrics() {
        lyricsJob?.cancel()
        val track = current
        lyrics.value = null
        if (track == null) return
        lyricsJob = scope.launch {
            // Rien de trouvé (ou pas de réseau) : on le dit, au lieu de laisser tourner le chargement.
            lyrics.value = withContext(Dispatchers.IO) { runCatching { api.lyrics(track) }.getOrNull() } ?: LyricsOut()
        }
    }

    // ── Clip ─────────────────────────────────────────────────────────────────

    private val clipSources = setOf("deezer", "apple", "spotify", "youtube", "soundcloud")

    /** Le titre en cours a-t-il un clip ? Une panne passagère se retente ; les titres passés à la volée ne demandent rien. */
    private fun loadClip() {
        clipJob?.cancel()
        clip.value = null
        val track = current?.takeIf { it.source in clipSources } ?: return
        clipJob = scope.launch {
            repeat(3) { attempt ->
                delay(if (attempt == 0) 700 else 3_000)
                val info = withContext(Dispatchers.IO) { runCatching { api.clip(track) }.getOrNull() } ?: return@repeat
                clip.value = info.takeIf { it.available }
                return@launch
            }
        }
    }

    // ── Artistes invités ─────────────────────────────────────────────────────

    /** Va chercher les invités du titre en cours, puis met à jour la file et la notification (écran verrouillé). */
    private fun loadFeats() {
        featsJob?.cancel()
        val track = current ?: return
        if (track.artists.isNotEmpty() || track.source !in setOf("deezer", "spotify")) return
        featsJob = scope.launch {
            val artists = withContext(Dispatchers.IO) { runCatching { api.credits(track).artists }.getOrNull() }
            if (artists.isNullOrEmpty()) return@launch
            val at = index.value
            val p = player ?: return@launch
            // La file a pu changer entre-temps.
            if (queue.value.getOrNull(at) != track || at >= p.mediaItemCount) return@launch
            val full = track.copy(artists = artists)
            queue.value = queue.value.toMutableList().also { it[at] = full }
            // Même adresse, seule la fiche change : la lecture continue sans coupure.
            if (full.artistLine != track.artistLine) p.replaceMediaItem(at, mediaItem(full))
        }
    }

    // ── Couleur de la pochette, minuteur de sommeil ──────────────────────────

    private fun loadCoverColor() {
        coverJob?.cancel()
        val url = current?.coverUrl
        if (url == null) {
            coverColor.value = null
            return
        }
        coverJob = scope.launch {
            coverColor.value = withContext(Dispatchers.IO) {
                runCatching {
                    val request = ImageRequest.Builder(app).data(url).allowHardware(false).size(96).build()
                    val bitmap = (app.imageLoader.execute(request) as? SuccessResult)?.drawable?.toBitmap()
                        ?: return@runCatching null
                    val palette = Palette.from(bitmap).maximumColorCount(12).generate()
                    palette.getDarkVibrantColor(palette.getDarkMutedColor(palette.getDominantColor(0xFF1C1C24.toInt())))
                }.getOrNull()
            }
        }
    }

    /** Volume d'avant le fondu du minuteur, à rendre ensuite (et pas le maximum). */
    private var fadedFrom: Float? = null

    private fun unfade() {
        fadedFrom?.let { player?.volume = it }
        fadedFrom = null
    }

    /** Éteint la musique après `minutes` (fondu sur les 10 dernières secondes) ; null : annule. */
    fun setSleepTimer(minutes: Int?) {
        sleepJob?.cancel()
        unfade()
        if (minutes == null) {
            sleepEndsAt.value = null
            return
        }
        val end = System.currentTimeMillis() + minutes * 60_000L
        sleepEndsAt.value = end
        sleepJob = scope.launch {
            while (isActive) {
                val left = end - System.currentTimeMillis()
                if (left <= 0) break
                if (left < 10_000) {
                    val base = fadedFrom ?: (player?.volume ?: 1f).also { fadedFrom = it }
                    player?.volume = base * (left / 10_000f).coerceIn(0f, 1f)
                }
                delay(500)
            }
            player?.pause()
            unfade()
            sleepEndsAt.value = null
        }
    }

    // ── Titres aimés ─────────────────────────────────────────────────────────

    fun likeKey(t: Track) = "${t.source}:${t.sourceId}"

    fun loadLiked() {
        likedJob?.cancel()
        likedJob = scope.launch {
            runCatching { withContext(Dispatchers.IO) { api.library("track", 500) } }
                .onSuccess { r -> liked.value = r.items.map { "${it.source}:${it.sourceId}" }.toSet() }
        }
    }

    fun toggleLike(t: Track) {
        val key = likeKey(t)
        val was = key in liked.value
        liked.value = if (was) liked.value - key else liked.value + key // le cœur répond tout de suite
        scope.launch {
            runCatching {
                withContext(Dispatchers.IO) {
                    if (was) api.libraryRemove("track", t.source, t.sourceId) else api.libraryAdd("track", t.source, t.sourceId)
                }
            }.onFailure {
                liked.value = if (was) liked.value + key else liked.value - key
                message.value = it.message ?: "Impossible pour le moment"
            }
        }
    }

    // ── Compte ───────────────────────────────────────────────────────────────

    fun login(token: String) {
        settings.token = token
        DataCache.clear()
        Nav.reset()
        loggedIn.value = true
        loadLiked()
        kick.trySend(Unit)
    }

    fun logout() {
        settings.token = ""
        loggedIn.value = false
        player?.run { stop(); clearMediaItems() }
        queue.value = emptyList()
        queueName.value = ""
        lyrics.value = null
        coverColor.value = null
        clip.value = null
        liked.value = emptySet()
        devices.value = emptyList()
        session.value = null
        DataCache.clear()
        Nav.reset()
    }

    // ── Sona Connect ─────────────────────────────────────────────────────────

    /** Remote : envoie une commande à un autre appareil du compte (ou à cette TV). */
    fun remote(target: String, action: String) {
        scope.launch {
            runCatching {
                withContext(Dispatchers.IO) {
                    api.command(CommandIn(deviceId = settings.deviceId, target = target, action = action))
                }
            }.onFailure { message.value = it.message }
            kick.trySend(Unit)
        }
    }

    fun startConnect() {
        if (connectJob?.isActive == true) return
        connectJob = scope.launch { connectLoop() }
    }

    fun stopConnect() {
        connectJob?.cancel()
        connectJob = null
    }

    private fun buildState(): PlaybackState? {
        val p = player ?: return null
        val q = queue.value
        if (q.isEmpty()) return null
        return PlaybackState(
            buffering = p.playbackState == Player.STATE_BUFFERING,
            queue = q,
            index = index.value.coerceIn(0, q.lastIndex),
            position = p.currentPosition / 1000.0,
            // Fin de file, lecture coupée : cette TV ne « joue » plus, elle ne doit pas garder la main.
            paused = !p.playWhenReady || p.playbackState == Player.STATE_ENDED || p.playbackState == Player.STATE_IDLE ||
                p.playbackSuppressionReason != Player.PLAYBACK_SUPPRESSION_REASON_NONE,
            volume = p.volume.toDouble(),
            name = queueName.value,
            shuffle = p.shuffleModeEnabled,
            repeat = when (p.repeatMode) {
                Player.REPEAT_MODE_ALL -> "all"
                Player.REPEAT_MODE_ONE -> "one"
                else -> "off"
            },
        )
    }

    private suspend fun connectLoop() {
        var backoff = 2_000L
        while (currentCoroutineContext().isActive) {
            if (!loggedIn.value) {
                delay(1_500)
                continue
            }
            val claim = claimNext
            claimNext = false
            try {
                val input = SyncIn(
                    deviceId = settings.deviceId,
                    name = settings.deviceName,
                    kind = "tv",
                    state = buildState(),
                    claim = claim,
                    // Long polling : la réponse arrive dès qu'une commande attend.
                    wait = if (playing.value) 12.0 else 25.0,
                )
                val out: SyncOut? = try {
                    coroutineScope {
                        val call = async(Dispatchers.IO) { api.sync(input) }
                        val interrupt = launch { kick.receive(); call.cancel() }
                        try { call.await() } finally { interrupt.cancel() }
                    }
                } catch (e: CancellationException) {
                    if (!currentCoroutineContext().isActive) throw e
                    null // interrompu par un changement local : on republie l'état
                }
                if (out != null) {
                    devices.value = out.devices
                    activeDeviceId.value = out.activeDeviceId
                    session.value = out.session
                    out.commands.forEach(::handle)
                    backoff = 2_000L
                } else if (claim) {
                    claimNext = true // requête interrompue avant de partir : la demande repart
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: ApiError) {
                if (claim) claimNext = true
                if (e.code == 401) {
                    message.value = "Session expirée : reconnecte-toi."
                    logout()
                } else {
                    message.value = e.message
                    delay(backoff)
                    backoff = (backoff * 2).coerceAtMost(15_000L)
                }
            } catch (e: Exception) {
                if (claim) claimNext = true
                delay(backoff)
                backoff = (backoff * 2).coerceAtMost(15_000L)
            }
        }
    }

    private fun handle(c: RemoteCommand) {
        val p = player()
        when (c.action) {
            "play" -> { p.play(); claimNext = true }
            "pause" -> { p.pause(); claimNext = false }
            "toggle" -> toggle()
            "next" -> next()
            "previous" -> previous()
            "seek" -> c.position?.let { seekTo(it) }
            "volume" -> c.volume?.let { p.volume = it.toFloat().coerceIn(0f, 1f) }
            "shuffle" -> toggleShuffle()
            "repeat" -> cycleRepeat()
            "play_index" -> c.index?.let { i ->
                if (i in 0 until p.mediaItemCount) {
                    p.seekTo(i, 0)
                    p.play()
                    claimNext = true
                }
            }
            "transfer", "play_tracks" -> c.queue?.let {
                playQueue(it, c.index ?: 0, c.name.orEmpty(), c.position ?: 0.0)
                if (it.isNotEmpty()) Nav.openPlayer() // envoyé depuis le téléphone : on montre ce qui joue
            }
            else -> Unit // « like » : géré par les autres appareils
        }
        kick.trySend(Unit)
    }

    private const val MAX_QUEUE = 150
}
