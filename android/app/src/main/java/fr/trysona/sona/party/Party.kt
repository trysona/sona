package fr.trysona.sona.party

import fr.trysona.sona.net.Api
import fr.trysona.sona.net.SonaApi
import fr.trysona.sona.net.Track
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
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlin.math.abs

@Serializable data class PartyMember(val name: String = "", @SerialName("avatar_url") val avatarUrl: String? = null, @SerialName("is_host") val isHost: Boolean = false)
@Serializable data class PartyQueueItem(val id: Int, val track: Track, val by: String = "", val votes: Int? = null, val voted: Boolean? = null)
@Serializable data class PartyReaction(val id: Int, val emoji: String = "", val by: String = "", val age: Double = 0.0)

@Serializable
data class PartyState(
    val code: String,
    @SerialName("is_host") val isHost: Boolean = false,
    @SerialName("host_name") val hostName: String? = null,
    val members: List<PartyMember> = emptyList(),
    val track: Track? = null,
    val paused: Boolean = false,
    val position: Double = 0.0,
    @SerialName("server_time") val serverTime: Double = 0.0,
    val queue: List<PartyQueueItem> = emptyList(),
    val reactions: List<PartyReaction> = emptyList(),
    val version: Int = 0,
    /** `host`, `moderator` ou `listener`. */
    val role: String? = null,
)

@Serializable data class PartyInvite(val code: String, val from: String = "", @SerialName("avatar_url") val avatarUrl: String? = null)

@Serializable
data class PartySummary(
    val code: String, @SerialName("host_name") val hostName: String? = null,
    @SerialName("host_avatar_url") val hostAvatarUrl: String? = null,
    val members: Int = 0, val track: Track? = null, val joined: Boolean = false,
)

/**
 * « Écoute ensemble » côté appli (comme `PartyManager.swift`), toutes les deux secondes :
 * l'hôte envoie ce qu'il joue et reprend les titres proposés ; un invité cale son lecteur sur l'état (titre, position à ~2,5 s près, pause).
 */
object PartyManager {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val _state = MutableStateFlow<PartyState?>(null)
    val state: StateFlow<PartyState?> = _state
    val error = MutableStateFlow<String?>(null)
    private var job: Job? = null
    private var lastSent: Triple<String?, Boolean, Long>? = null
    /** Pause demandée par Sona Connect : chez soi seulement, la session continue. */
    @Volatile var held = false
    private val seenReactions = mutableSetOf<Int>()

    suspend fun active(): List<PartySummary> = Api.get("/party/active")
    suspend fun invites(): List<PartyInvite> = Api.get("/party/invites")
    suspend fun invite(code: String, accountId: Int) { Api.post<kotlinx.serialization.json.JsonObject>("/party/$code/invite-friend", Api.json.encodeToString(buildJsonObject { put("account_id", accountId) })) }
    suspend fun decline(code: String) { Api.post<kotlinx.serialization.json.JsonObject>("/party/$code/decline") }

    fun create() = enter { Api.post("/party") }
    fun join(code: String) = enter { Api.post("/party/${code.trim().uppercase()}/join") }

    private fun enter(call: suspend () -> PartyState) {
        scope.launch {
            try { error.value = null; start(call()) } catch (e: Exception) { error.value = e.message }
        }
    }

    private fun start(initial: PartyState) {
        _state.value = initial; lastSent = null; held = false
        job?.cancel()
        job = scope.launch {
            while (true) {
                delay(2000)
                val code = _state.value?.code ?: break
                try {
                    val s: PartyState = Api.get("/party/$code")
                    _state.value = s
                    if (s.isHost) hostTick(s) else guestTick(s)
                } catch (e: Exception) { /* réseau coupé : on réessaie au prochain tour */ }
            }
        }
    }

    private suspend fun hostTick(s: PartyState) {
        val p = PlayerManager.state.value
        val cur = p.current
        val paused = !p.playing && !p.buffering
        val key = Triple(cur?.id, paused, PlayerManager.positionMs() / 5000)
        if (key != lastSent) {
            lastSent = key
            push(s.code, cur, PlayerManager.positionMs() / 1000.0, paused)
        }
        // Titres proposés par les autres : repris dans la file de l'hôte.
        if (s.queue.isNotEmpty()) {
            PlayerManager.playLater(s.queue.sortedByDescending { it.votes ?: 0 }.map { it.track })
            val body = Api.json.encodeToString(buildJsonObject { put("ids", kotlinx.serialization.json.JsonArray(s.queue.map { kotlinx.serialization.json.JsonPrimitive(it.id) })) })
            runCatching { _state.value = Api.post("/party/${s.code}/queue/consume", body) }
        }
    }

    private suspend fun push(code: String, track: Track?, position: Double, paused: Boolean) {
        val body = Api.json.encodeToString(buildJsonObject {
            put("track", if (track == null) kotlinx.serialization.json.JsonNull else Api.json.encodeToJsonElement(Track.serializer(), track))
            put("position", position); put("paused", paused)
        })
        runCatching { _state.value = Api.post("/party/$code/state", body) }
    }

    private fun guestTick(s: PartyState) {
        val track = s.track ?: return
        val p = PlayerManager.state.value
        if (p.current?.id != track.id) { PlayerManager.play(listOf(track), 0, "Écoute ensemble · ${s.hostName ?: ""}", here = true); if (held) PlayerManager.player.pause(); return }
        if (s.paused && p.playing) PlayerManager.player.pause()
        if (!s.paused && !p.playing && !held) PlayerManager.player.play()
        val drift = PlayerManager.positionMs() / 1000.0 - s.position
        if (!s.paused && abs(drift) > 2.5) PlayerManager.seekTo((s.position * 1000).toLong())
    }

    fun react(emoji: String) { val c = _state.value?.code ?: return; scope.launch { runCatching { _state.value = Api.post("/party/$c/react", Api.json.encodeToString(mapOf("emoji" to emoji))) } } }
    fun propose(track: Track) { val c = _state.value?.code ?: return; scope.launch { runCatching { _state.value = Api.post("/party/$c/queue", Api.json.encodeToString(buildJsonObject { put("track", Api.json.encodeToJsonElement(Track.serializer(), track)) })) } } }
    fun vote(itemId: Int) { val c = _state.value?.code ?: return; scope.launch { runCatching { _state.value = Api.post("/party/$c/queue/$itemId/vote") } } }

    fun leave() {
        val c = _state.value?.code
        job?.cancel(); _state.value = null
        if (c != null) scope.launch { runCatching { Api.send("/party/$c/leave", "POST") } }
    }

    /** Réactions pas encore affichées. */
    fun freshReactions(s: PartyState): List<PartyReaction> = s.reactions.filter { seenReactions.add(it.id) }
}
