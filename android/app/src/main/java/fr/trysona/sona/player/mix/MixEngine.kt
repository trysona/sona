package fr.trysona.sona.player.mix

import android.content.Context
import android.net.Uri
import android.os.Handler
import androidx.annotation.OptIn
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.audio.AudioSink
import fr.trysona.sona.net.Api
import fr.trysona.sona.net.Prefs
import fr.trysona.sona.net.Track
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import java.io.File

/**
 * Le nouvel AutoMix (équivalent de `MixEngine.swift`) : décide et prépare le passage d'un titre au suivant. Le son lui-même se
 * fait dans [MixSink], à l'échantillon près : ici, rien ne dépend d'une minuterie. Tout s'appelle depuis le fil principal.
 */
@OptIn(UnstableApi::class)
object MixEngine {
    enum class Style(val id: String, val title: String, val detail: String) {
        SOFT("soft", "Doux", "Fondus et échanges de basses, sans aucun effet."),
        NORMAL("normal", "Normal", "Des transitions calées, avec des effets discrets quand ils servent la musique."),
        ENERGETIC("energetic", "Énergique", "Plus de calages et de coupes franches, comme en soirée."),
    }

    // MARK: Réglages

    private val _on = MutableStateFlow(false)
    /** AutoMix, nouveau moteur. */
    val on: StateFlow<Boolean> = _on
    @Volatile private var wanted = false
    val available: Boolean get() = MixCore.available
    var style: Style
        get() = Style.entries.firstOrNull { it.id == Prefs.getString("mix.style", "normal") } ?: Style.NORMAL
        set(v) = Prefs.putString("mix.style", v.id)
    var mixAlbums: Boolean
        get() = Prefs.getBool("mix.albums", false)
        set(v) = Prefs.putBool("mix.albums", v)

    fun setOn(value: Boolean) {
        val v = value && available
        if (_on.value == v) return
        Prefs.putBool("mix.on", v); _on.value = v; wanted = v; SoundStore.on = v
        if (!v) { cancel(); SoundStore.clear() }
        // La sortie change de mode au prochain saut : on en fait un, sur place.
        if ((player?.mediaItemCount ?: 0) > 0) reread()
    }

    /** Relit le titre depuis sa position. Le lecteur ignore un saut sur place : on recule d'un rien. */
    private fun reread() { val p = player ?: return; val at = p.currentPosition; p.seekTo(if (at > 40) at - 40 else at + 40) }

    private val _playing = MutableStateFlow<MixPlan?>(null)
    /** Transition qu'on entend en ce moment (affichée dans le lecteur). */
    val playing: StateFlow<MixPlan?> = _playing

    // MARK: Branchement

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private var player: ExoPlayer? = null
    private var renderers: MixRenderers? = null
    private var thread: Handler? = null
    private val sink: MixSink? get() = renderers?.takeIf { it.isReady }?.sink

    internal fun renderers(context: Context, output: AudioSink? = null): MixRenderers {
        wanted = Prefs.getBool("mix.on", false) && available; _on.value = wanted
        SoundStore.on = wanted; SoundStore.init(context.cacheDir); MixStudio.init(context)
        return MixRenderers(context, output) { wanted }.also { renderers = it }
    }

    internal fun attach(player: ExoPlayer) { this.player = player; thread = Handler(player.playbackLooper) }

    /** Exécute sur le fil de lecture et attend le résultat. */
    private suspend fun <T : Any> ask(block: (MixSink) -> T): T? {
        val s = sink ?: return null
        val answer = CompletableDeferred<T?>()
        if (thread?.post { answer.complete(runCatching { block(s) }.getOrNull()) } != true) return null
        return withTimeoutOrNull(3_000) { answer.await() }
    }

    // MARK: Ce que le lecteur donne à chaque battement

    /** [uid] : identité du titre dans la file du lecteur (change si sa source est remplacée). */
    class Side(val track: Track, val uid: Any, val uri: Uri)
    class Scene(val a: Side, val b: Side, val sameAlbum: Boolean)

    private class Work(val key: String, val scene: Scene) {
        var job: Job? = null
        var plan: MixPlan? = null
        var armed = false
    }
    private class Tail(val uid: Any, val end: Double)

    private var work: Work? = null
    private var tail: Tail? = null
    /** Enchaînement auquel on a renoncé : on ne réessaie pas en boucle. */
    private var abandoned: String? = null
    private var retries = "" to 0
    private var last = ""

    /** Un mix est prêt et attend son heure (tests). */
    internal val ready: Boolean get() = work?.armed == true
    internal val outputRate: Int get() = sink?.rate ?: 0
    internal val outputState: Int get() = sink?.state ?: 0

    private fun now() = (player?.currentPosition ?: 0) / 1000.0

    /** Plusieurs fois par seconde. [scene] nul quand un mix n'a pas lieu d'être (répétition, minuteur, karaoké…). */
    fun tick(scene: Scene?, current: Any?) {
        tail?.let { t -> if (current != t.uid || now() > t.end) { tail = null; _playing.value = null } }
        work?.let { w -> if (current != null && current == w.scene.b.uid) enter(w) }
        // Le second titre s'entend déjà, porté par la fin du premier.
        work?.let { w -> val p = w.plan; if (w.armed && p?.mixes == true && p.hand != null && now() >= p.aEntry && _playing.value == null) _playing.value = p }
        if (work?.armed != true && current != null && sink?.hole == current) reread()
        if (scene == null || !wanted) { cancel(); SoundStore.kept = emptySet(); return }
        SoundStore.kept = setOf(scene.a.uri.toString(), scene.b.uri.toString())
        val key = "${scene.a.uid.hashCode()}>${scene.b.uid.hashCode()}|${scene.a.track.id}>${scene.b.track.id}|${style.id}|$mixAlbums"
        if (work?.key == key || abandoned == key) return
        cancel()
        val made = Work(key, scene)
        work = made
        made.job = scope.launch { run(made) }
    }

    /** Saut dans le titre en cours : ce qui était prêt ne vaut plus. */
    fun sought() { tail = null; _playing.value = null; abandoned = null; cancel() }

    fun reset() { sought(); retries = "" to 0 }

    /** Le second titre vient de commencer. */
    private fun enter(w: Work) {
        work = null; w.job?.cancel()
        val plan = w.plan
        val mixed = plan?.mixes == true && w.armed && sink?.state.let { it == MixSink.State.MIXING || it == MixSink.State.FINISHED }
        if (plan != null) MixJournal.add(w.scene.a.track, w.scene.b.track, style.title, plan, if (mixed) "Joué" else if (plan.mixes) "Pas de mix : le titre a changé avant" else "Enchaîné sans mix")
        last = if (mixed) plan!!.technique else ""
        if (mixed) { tail = Tail(w.scene.b.uid, plan!!.origin + plan.length); _playing.value = plan }
    }

    private fun cancel() {
        val w = work ?: return
        work = null; w.job?.cancel()
        if (tail == null) _playing.value = null
        if (!w.armed) return
        val s = sink ?: return
        thread?.post {
            // La fin du titre en cours n'a pas été décodée : on la relit depuis ici.
            if (s.disarm()) scope.launch { val p = player ?: return@launch; if (uid(p, p.currentMediaItemIndex) == w.scene.a.uid) reread() }
        }
    }

    /** Identité d'un titre de la file pour le lecteur. */
    fun uid(p: ExoPlayer, index: Int): Any? {
        val t = p.currentTimeline
        if (index !in 0 until t.windowCount) return null
        return t.getUidOfPeriod(t.getWindow(index, androidx.media3.common.Timeline.Window()).firstPeriodIndex)
    }

    // MARK: Déroulé

    private class Stop(val reason: String?) : Exception()

    private suspend fun run(w: Work) {
        try { mix(w) } catch (e: Stop) {
            if (work !== w) return
            if (e.reason != null) {
                MixJournal.add(w.scene.a.track, w.scene.b.track, style.title, w.plan, "Pas de mix : ${e.reason}"); abandoned = w.key
            } else {
                // La position a changé : on refait un plan depuis là, quelques fois au plus.
                retries = if (retries.first == w.key) w.key to retries.second + 1 else w.key to 1
                if (retries.second > 4) abandoned = w.key
            }
            cancel()
        }
    }

    private suspend fun mix(w: Work) {
        val a = w.scene.a; val b = w.scene.b
        val fileA = wait(a)
        val studyA = MixStudio.study(a.track, fileA) ?: throw Stop("le titre en cours n'a pas pu être analysé")
        val gainA = level(studyA)
        ask { it.gain(a.uid, gainA) }
        val fileB = wait(b)
        val studyB = MixStudio.study(b.track, fileB) ?: throw Stop("le titre suivant n'a pas pu être analysé")
        val gainB = level(studyB)
        ask { it.gain(b.uid, gainB) }

        val lag = calibrate(fileA)
        val request = MixRequest(
            style.id, w.scene.sameAlbum, mixAlbums, now() + 8, gainA, gainB, last,
            studyA.lyrics, studyB.lyrics, studyA.instrumental, studyB.instrumental,
        )
        var native = 0L; var tailPcm = 0L; var headPcm = 0L; var session = 0L
        try {
            // Chaque objet natif est rangé depuis le fil de travail : annulé en plein milieu, il sera quand même libéré.
            MixStudio.work { native = MixCore.plan(studyA.json, studyB.json, Api.json.encodeToString(MixRequest.serializer(), request).encodeToByteArray()) }
            val plan = if (native == 0L) null else MixCore.planJson(native)?.let { runCatching { Api.json.decodeFromString(MixPlan.serializer(), it.decodeToString()) }.getOrNull() }
            w.plan = plan ?: throw Stop("analyse illisible")
            // Album, titres trop courts… : le lecteur enchaîne de lui-même, sans blanc.
            if (!plan.mixes) return
            while (plan.aLead - now() > 45) delay(1_000)
            while (sink?.state == MixSink.State.MIXING) delay(500)
            val rate = sink?.rate ?: 0
            if (rate <= 0) throw Stop("format audio non pris en charge")
            if (!MixStudio.passage(fileA, MixCore.planStart(native) - 1, MixCore.planEnd(native) + 1, rate) { tailPcm = it }) throw Stop("fin du titre illisible")
            if (!MixStudio.passage(fileB, MixCore.planFromB(native), MixCore.planToB(native), rate) { headPcm = it }) throw Stop("début du titre suivant illisible")
            MixStudio.work { session = MixCore.session(native, tailPcm, headPcm, rate.toDouble(), gainA, gainB) }
            if (session == 0L) throw Stop("rendu impossible")
            // Le lecteur prépare le son avec une bonne seconde d'avance ; trop tard, on ne force pas.
            if (now() > plan.aLead + lag - 2.5) throw Stop(null)
            w.armed = true
            if (ask { it.arm(session, native, a.uid, b.uid, lag, rate) } != true) { w.armed = false; throw Stop(null) }
        } finally {
            // La sortie garde ce dont elle a besoin.
            val s = session; val t = tailPcm; val h = headPcm; val n = native
            if (s != 0L || t != 0L || h != 0L || n != 0L) thread?.post { if (s != 0L) MixCore.sessionFree(s); if (t != 0L) MixCore.readerFree(t); if (h != 0L) MixCore.readerFree(h); if (n != 0L) MixCore.planFree(n) }
        }
        // Jusqu'à l'entrée du second titre (voir `enter`). Un saut ou un autre titre défait le mix : on recommence depuis là.
        while (true) { delay(200); if (sink?.state == MixSink.State.DROPPED) throw Stop(null) }
    }

    /** Correction de sonie, comme sur iOS : jamais plus fort que l'original. */
    private fun level(s: MixStudio.Study) = minOf(0.0, -10.0 - s.loudness)

    /** Attend que le son entier du titre soit sur le téléphone. */
    private suspend fun wait(side: Side): File {
        var tried = false; var still = 0
        while (true) {
            SoundStore.file(side.uri)?.let { return it }
            val p = player ?: throw Stop("lecteur arrêté")
            // Le lecteur ne charge plus rien, mais il en manque : titre pris en route, ou titre suivant trop gros pour ses réserves
            // (sans perte). On complète une fois ; le lecteur lira ensuite ce fichier-là, sans le redemander.
            val next = side.uri != work?.scene?.a?.uri
            still = if (!p.isLoading && p.duration > 0 && (next || p.bufferedPosition >= p.duration - 500)) still + 1 else 0
            if (!tried && still >= 3) {
                tried = true
                MixStudio.complete(side.uri)
                continue
            }
            delay(1_000)
        }
    }

    /**
     * Décalage entre ce que joue le lecteur et ce que lit l'atelier, mesuré sur un court extrait. Même décodeur et même fichier :
     * il est nul, sauf après un saut dans un MP3 (position approchée).
     */
    private suspend fun calibrate(file: File): Double {
        repeat(4) { turn ->
            while (player?.isPlaying != true) delay(500)
            ask { it.listen() }
            var from = -1.0
            for (i in 0 until 30) { delay(100); from = ask { it.heard() } ?: -1.0; if (from >= 0) break }
            if (from >= 0) {
                var passage = 0L
                try {
                    val rate = sink?.rate?.takeIf { it > 0 } ?: throw Stop("format audio non pris en charge")
                    if (MixStudio.passage(file, from - 1.5, from + 2, rate) { passage = it }) {
                        val lag = passage.let { pcm -> ask { it.measure(pcm, 0.6) } }
                        if (lag != null && !lag.isNaN()) return lag
                    }
                } finally {
                    // Libéré après la mesure, sur le même fil : un saut peut nous interrompre pendant qu'elle court encore.
                    val pcm = passage; if (pcm != 0L) thread?.post { MixCore.readerFree(pcm) }
                }
            }
            // Passage trop calme ou trop répétitif : un peu plus loin.
            if (turn < 3) delay(3_000)
        }
        throw Stop("le son du lecteur ne correspond pas au fichier")
    }
}
