package fr.trysona.sona.connect

import android.content.Context
import android.media.AudioManager
import androidx.media3.common.Player
import fr.trysona.sona.net.Api
import fr.trysona.sona.net.Prefs
import fr.trysona.sona.net.SonaApi
import fr.trysona.sona.net.Track
import fr.trysona.sona.net.connectQueue
import fr.trysona.sona.party.PartyManager
import fr.trysona.sona.player.PlayerManager
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import java.util.UUID

@Serializable
data class ConnectDevice(
    val id: String, val name: String = "", val kind: String = "",
    @SerialName("is_me") val isMe: Boolean = false, val playing: Boolean = false, val track: Track? = null,
    val volume: Double? = null, val position: Double? = null, val shuffle: Boolean? = null,
    @SerialName("repeat") val repeatMode: String? = null, val liked: Boolean? = null,
)

@Serializable
data class ConnectSession(
    @SerialName("device_id") val deviceId: String, @SerialName("device_name") val deviceName: String = "",
    val queue: List<Track> = emptyList(), val index: Int = 0, val name: String? = null,
    val track: Track, val position: Double = 0.0, val paused: Boolean = false,
    @SerialName("age_seconds") val ageSeconds: Double = 0.0,
)

@Serializable
data class ConnectCommand(
    val action: String, val from: String? = null, val position: Double? = null, val volume: Double? = null,
    val queue: List<Track>? = null, val index: Int? = null, val name: String? = null,
)

@Serializable
data class DeviceLoginRequest(@SerialName("user_code") val userCode: String, val name: String = "", @SerialName("expires_in") val expiresIn: Int? = null)

@Serializable
data class ConnectSyncResponse(
    val devices: List<ConnectDevice> = emptyList(),
    @SerialName("active_device_id") val activeDeviceId: String? = null,
    val session: ConnectSession? = null,
    val commands: List<ConnectCommand> = emptyList(),
    @SerialName("login_requests") val loginRequests: List<DeviceLoginRequest>? = null,
)

@Serializable
data class ConnectPlayback(
    val queue: List<Track>, val index: Int, val position: Double, val paused: Boolean,
    val volume: Double? = null, val name: String? = null, val shuffle: Boolean? = null, @SerialName("repeat") val repeatMode: String? = null,
)

/**
 * Sona Connect (comme `SonaConnect.swift`) : un seul lecteur pour tous les appareils du compte. Le téléphone se signale au serveur
 * (`/connect/sync`, attente longue de 25 s tant que l'appli est ouverte ou joue) et exécute les commandes reçues.
 */
object ConnectManager {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private lateinit var context: Context
    val devices = MutableStateFlow<List<ConnectDevice>>(emptyList())
    val session = MutableStateFlow<ConnectSession?>(null)
    val activeDeviceId = MutableStateFlow<String?>(null)
    val loginRequest = MutableStateFlow<DeviceLoginRequest?>(null)
    val message = MutableStateFlow<String?>(null)
    /** Appareil piloté depuis ce téléphone (mini-télécommande), gardé d'un lancement à l'autre. */
    val remoteTarget = MutableStateFlow(Prefs.getString("connect.target").ifEmpty { null })
    fun setRemote(id: String?) { remoteTarget.value = id; Prefs.putString("connect.target", id ?: "") }
    @Volatile var foreground = false
    private var loop: Job? = null
    private val answered = mutableSetOf<String>()
    /** Lecture lancée sur ce téléphone, pas encore signalée : les autres appareils se mettront en pause. */
    private var claimPending = false
    /** Invité d'une écoute ensemble : suivre n'est pas « lancer la lecture ici ». */
    private val guest get() = PartyManager.state.value?.isHost == false

    val deviceId: String
        get() = Prefs.getString("connectDeviceId").ifEmpty { UUID.randomUUID().toString().also { Prefs.putString("connectDeviceId", it) } }
    private val deviceName get() = android.os.Build.MODEL ?: "Android"

    fun start(ctx: Context) {
        context = ctx.applicationContext
        if (loop?.isActive == true) return
        PlayerManager.player.addListener(object : Player.Listener {
            override fun onPlayWhenReadyChanged(playWhenReady: Boolean, reason: Int) {
                if (reason != Player.PLAY_WHEN_READY_CHANGE_REASON_USER_REQUEST) return
                claimPending = playWhenReady && !guest
                scope.launch { delay(150); sync() }  // les autres le savent tout de suite
            }
        })
        loop = scope.launch {
            while (true) {
                if (!Prefs.hasCredentials) { delay(5000); continue }
                val listening = foreground || PlayerManager.state.value.playing
                if (listening) { if (!sync(25.0)) delay(3000) } else { sync(0.0); delay(20_000) }
            }
        }
    }

    private fun playback(): ConnectPlayback? {
        val s = PlayerManager.state.value
        val cur = s.current ?: return null
        val repeat = when (s.repeat) { androidx.media3.common.Player.REPEAT_MODE_ONE -> "one"; androidx.media3.common.Player.REPEAT_MODE_ALL -> "all"; else -> "off" }
        val vol = (context.getSystemService(Context.AUDIO_SERVICE) as AudioManager).let { it.getStreamVolume(AudioManager.STREAM_MUSIC).toDouble() / it.getStreamMaxVolume(AudioManager.STREAM_MUSIC) }
        return ConnectPlayback(s.queue, s.index, PlayerManager.positionMs() / 1000.0, !s.playing, vol, s.contextName, s.shuffle, repeat).takeIf { cur.id.isNotEmpty() }
    }

    suspend fun sync(wait: Double = 0.0): Boolean {
        val claim = claimPending && PlayerManager.state.value.playing
        if (claim) claimPending = false
        val body = Api.json.encodeToString(buildJsonObject {
            put("device_id", deviceId); put("name", deviceName); put("kind", "iphone"); put("claim", claim); put("wait", wait)
            val st = playback()
            put("state", if (st == null) JsonNull else Api.json.encodeToJsonElement(ConnectPlayback.serializer(), st))
        })
        val response = try { Api.json.decodeFromString<ConnectSyncResponse>(Api.send("/connect/sync", "POST", body = body)) } catch (e: Exception) { null }
        if (response == null) { if (claim) claimPending = true; return false }  // la demande repartira
        devices.value = response.devices; session.value = response.session; activeDeviceId.value = response.activeDeviceId
        if (loginRequest.value == null) loginRequest.value = response.loginRequests?.firstOrNull { it.userCode !in answered }
        response.commands.forEach(::run)
        return true
    }


    private fun run(c: ConnectCommand) {
        val p = PlayerManager
        when (c.action) {
            // Écoute ensemble : sans `held`, le direct relançait la lecture deux secondes après.
            "play" -> { PartyManager.held = false; p.player.play() }
            "pause" -> { PartyManager.held = true; p.player.pause() }
            "toggle" -> { PartyManager.held = p.player.isPlaying; p.togglePlayPause() }
            "next" -> p.next()
            "previous" -> p.previous()
            "seek" -> c.position?.let { p.seekTo((it * 1000).toLong()) }
            "volume" -> c.volume?.let { v -> (context.getSystemService(Context.AUDIO_SERVICE) as AudioManager).let { am -> am.setStreamVolume(AudioManager.STREAM_MUSIC, (v * am.getStreamMaxVolume(AudioManager.STREAM_MUSIC)).toInt(), 0) } }
            "shuffle" -> p.toggleShuffle()
            "repeat" -> p.cycleRepeat()
            "play_tracks", "transfer" -> c.queue?.takeIf { it.isNotEmpty() }?.let { q ->
                if (guest) PartyManager.leave()  // sinon la session reprenait la main
                p.play(q, (c.index ?: 0).coerceIn(0, q.size - 1), c.name, here = true)
                if (c.action == "transfer") (c.position ?: 0.0).takeIf { it > 0 }?.let { pos -> p.player.seekTo(p.player.currentMediaItemIndex, (pos * 1000).toLong()) }
                c.from?.let { message.value = (if (c.action == "transfer") "Musique reprise depuis " else "Lancé depuis ") + it }
            }
            "play_index" -> c.index?.let(p::skipTo)
        }
    }

    fun command(target: String, action: String, position: Double? = null, volume: Double? = null, index: Int? = null, queue: List<Track>? = null, name: String? = null, done: () -> Unit = {}) {
        scope.launch {
            try {
                Api.send("/connect/command", "POST", body = Api.json.encodeToString(buildJsonObject {
                    put("device_id", deviceId); put("target", target); put("action", action)
                    position?.let { put("position", it) }; volume?.let { put("volume", it) }; index?.let { put("index", it) }; name?.let { put("name", it) }
                    queue?.let { put("queue", Api.json.encodeToJsonElement(ListSerializer(Track.serializer()), it)) }
                }))
                // Position et volume choisis restent à l'écran : le curseur ne revient pas en arrière.
                devices.value = devices.value.map {
                    if (it.id == target) it.copy(position = position ?: it.position, volume = volume ?: it.volume, playing = when (action) { "play" -> true; "pause" -> false; else -> it.playing }) else it
                }
                done()
            } catch (e: Exception) {
                message.value = if (action == "transfer") e.message else "${devices.value.firstOrNull { it.id == target }?.name ?: "L'appareil"} ne répond pas"
            }
            delay(200); sync()
        }
    }

    /** L'appareil sur lequel partent les titres touchés ici : celui qu'on pilote, s'il est toujours là. */
    val chosen: ConnectDevice? get() = remoteTarget.value?.let { id -> devices.value.firstOrNull { it.id == id && !it.isMe } }

    /** Lance [tracks] sur [device] ; ce qui joue ici s'arrête quand il joue vraiment (le serveur envoie alors la pause). */
    fun play(tracks: List<Track>, index: Int, name: String?, device: ConnectDevice) {
        // 150 titres au plus, autour du titre choisi (au-delà du 150e, un autre se lançait).
        val first = (index - 20).coerceAtMost(tracks.size - 150).coerceAtLeast(0)
        val queue = tracks.drop(first).take(150)
        val at = (index - first).coerceIn(queue.indices)
        message.value = "« ${queue[at].shownTitle} » part sur ${device.name}"
        command(device.id, "play_tracks", index = at, queue = queue, name = name) { confirm(device) }
    }

    /** L'autre appareil confirme en jouant ; sans réponse, on le dit. */
    private fun confirm(device: ConnectDevice) {
        scope.launch {
            delay(20_000); sync()
            // Entre-temps, on a pu se déconnecter de lui : plus rien à attendre.
            if (remoteTarget.value == device.id && session.value?.deviceId != device.id) message.value = "${device.name} ne répond pas"
        }
    }

    /** « Se déconnecter » : l'effet est immédiat, rien n'attend le serveur. L'appareil continue sa musique. */
    fun release() = setRemote(null)

    /** « Reprendre ici » : la session d'un autre appareil continue sur ce téléphone, à la même position. */
    fun takeOver(s: ConnectSession) {
        release()
        resume(s.queue.ifEmpty { listOf(s.track) }, s.index, s.position, s.name)
    }

    /** « Reprendre ici » depuis la télécommande : sa file entière, pas seulement le titre en cours. */
    fun listenHere(device: ConnectDevice) {
        release()  // sans attendre que le son ait chargé
        session.value?.takeIf { it.deviceId == device.id }?.let { takeOver(it); return }
        val track = device.track ?: return
        scope.launch {
            val queue = runCatching { SonaApi.connectQueue(device.id) }.getOrNull()?.takeIf { it.queue.isNotEmpty() }
            resume(queue?.queue ?: listOf(track), queue?.index ?: 0, device.position ?: 0.0, queue?.name)
        }
    }

    private fun resume(queue: List<Track>, index: Int, position: Double, name: String?) {
        if (guest) PartyManager.leave()
        PlayerManager.play(queue, index.coerceIn(0, (queue.size - 1).coerceAtLeast(0)), name, here = true)
        if (position > 0) PlayerManager.player.seekTo(PlayerManager.player.currentMediaItemIndex, (position * 1000).toLong())
        claimPending = true  // l'autre appareil s'arrête quand la musique joue ici, pas avant
    }

    /** « Envoyer vers » : la file en cours part sur l'appareil choisi ; ce téléphone s'arrête quand l'autre joue. */
    fun sendTo(device: ConnectDevice) {
        val s = PlayerManager.state.value
        if (s.queue.isEmpty()) return
        scope.launch {
            sync()  // position à jour avant l'envoi
            command(device.id, "transfer") {
                scope.launch {
                    delay(20000); sync()
                    if (session.value?.deviceId != device.id) message.value = "${device.name} ne répond pas"
                }
            }
        }
    }

    /** Déconnexion : rien du compte précédent ne reste à l'écran. */
    fun reset() {
        setRemote(null)
        devices.value = emptyList(); session.value = null; activeDeviceId.value = null; loginRequest.value = null; message.value = null
        claimPending = false
    }

    fun answerLogin(request: DeviceLoginRequest, approve: Boolean) {
        answered += request.userCode; loginRequest.value = null
        scope.launch { runCatching { Api.send("/auth/device/${if (approve) "approve" else "deny"}", "POST", body = Api.json.encodeToString(mapOf("user_code" to request.userCode))) } }
    }
}

// MARK: - TV / PS5

@Serializable data class TVScreen(@SerialName("screen_id") val screenId: String, val name: String = "")
@Serializable data class TVPlaying(val source: String = "", @SerialName("source_id") val sourceId: String = "")
@Serializable data class TVState(val connected: Boolean = false, val state: String = "", val position: Double = 0.0, val duration: Double = 0.0, val track: TVPlaying? = null, val volume: Int? = null)

object TvApi {
    suspend fun screens(): List<TVScreen> = Api.get("/tv")
    suspend fun pair(code: String): TVScreen = Api.post("/tv/pair", Api.json.encodeToString(mapOf("code" to code)))
    suspend fun unpair(id: String) { Api.send("/tv/$id", "DELETE") }
    suspend fun play(id: String, tracks: List<Track>) { Api.send("/tv/$id/play", "POST", body = Api.json.encodeToString(buildJsonObject { put("tracks", Api.json.encodeToJsonElement(ListSerializer(Track.serializer()), tracks)) })) }
    suspend fun control(id: String, action: String, seconds: Double? = null, volume: Int? = null) {
        Api.send("/tv/$id/control", "POST", body = Api.json.encodeToString(buildJsonObject { put("action", action); seconds?.let { put("seconds", it) }; volume?.let { put("volume", it) } }))
    }
    suspend fun state(id: String): TVState = Api.get("/tv/$id/state")
}
