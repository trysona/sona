package fr.trysona.sona.player

import android.media.MediaPlayer
import android.speech.tts.TextToSpeech
import android.util.Base64
import fr.trysona.sona.net.Api
import fr.trysona.sona.net.Prefs
import fr.trysona.sona.net.Track
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import java.io.File
import java.util.Locale
import java.util.TimeZone

/**
 * DJ vocal (comme `DJVoice.swift`) : entre deux titres, une voix annonce ce qui arrive, la musique baisse le temps de
 * l'annonce. Texte écrit par le serveur, lu par une voix neuronale (MP3) ; à défaut, par la synthèse vocale du téléphone.
 */
object DjVoice {
    @Serializable private data class Intro(val text: String = "", val audio: String? = null)

    val voices = listOf("remy" to "Rémy", "vivienne" to "Vivienne", "henri" to "Henri", "denise" to "Denise")
    var enabled: Boolean
        get() = Prefs.getBool("djVoice", false)
        set(v) { Prefs.putBool("djVoice", v); if (!v) stop() }
    var voice: String
        get() = Prefs.getString("djVoiceName", "remy")
        set(v) = Prefs.putString("djVoiceName", v)

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private var pending: Job? = null
    private var lastId: String? = null
    private var previous: Track? = null
    private var media: MediaPlayer? = null
    private var tts: TextToSpeech? = null

    fun trackStarted(track: Track) {
        if (track.id == lastId) return
        lastId = track.id
        val before = previous; previous = track
        pending?.cancel()
        if (!enabled || before == null) return
        pending = scope.launch {
            val intro = runCatching { fetch(track, before) }.getOrNull()
            // Lue une fois le fondu d'entrée passé, par-dessus l'intro, comme à la radio.
            delay(1500)
            if (PlayerManager.state.value.current?.id != track.id) return@launch
            val audio = intro?.audio?.let { runCatching { Base64.decode(it, Base64.DEFAULT) }.getOrNull() }
            if (audio == null || !play(audio)) speak(intro?.text?.ifBlank { null } ?: "On enchaîne avec ${track.title}, de ${track.artist}.")
        }
    }

    /** « Essayer la voix » : annonce du titre en cours, tout de suite. */
    fun preview() {
        val track = PlayerManager.state.value.current ?: return
        stop()
        pending = scope.launch {
            val intro = runCatching { fetch(track, null) }.getOrNull()
            val audio = intro?.audio?.let { runCatching { Base64.decode(it, Base64.DEFAULT) }.getOrNull() }
            if (audio == null || !play(audio)) speak(intro?.text?.ifBlank { null } ?: "Tu écoutes ${track.title}, de ${track.artist}.")
        }
    }

    private suspend fun fetch(track: Track, prev: Track?): Intro = Api.get(
        "/dj/intro", buildMap {
            put("title", track.title); put("artist", track.artist); put("voice", voice); put("tz", TimeZone.getDefault().id)
            prev?.let { put("prev_title", it.title); put("prev_artist", it.artist) }
            track.year?.take(4)?.toIntOrNull()?.let { put("year", it.toString()) }
        },
    )

    fun stop() {
        pending?.cancel()
        media?.release(); media = null
        tts?.stop()
        PlayerManager.setDucked(false)
    }

    private suspend fun play(data: ByteArray): Boolean = withContext(Dispatchers.IO) {
        try {
            val file = File.createTempFile("dj", ".mp3", PlayerManager.appContext.cacheDir).apply { writeBytes(data); deleteOnExit() }
            withContext(Dispatchers.Main) {
                val mp = MediaPlayer()
                mp.setDataSource(file.path); mp.prepare()
                mp.setOnCompletionListener { it.release(); media = null; PlayerManager.setDucked(false); file.delete() }
                media = mp
                PlayerManager.setDucked(true)
                mp.start()
            }
            true
        } catch (e: Exception) { PlayerManager.setDucked(false); false }
    }

    private fun speak(text: String) {
        PlayerManager.setDucked(true)
        val engine = tts ?: TextToSpeech(PlayerManager.appContext) { status ->
            if (status == TextToSpeech.SUCCESS) { tts?.language = Locale.FRANCE; tts?.speak(text, TextToSpeech.QUEUE_FLUSH, null, "dj") } else PlayerManager.setDucked(false)
        }.also {
            it.setOnUtteranceProgressListener(object : android.speech.tts.UtteranceProgressListener() {
                override fun onStart(utteranceId: String?) {}
                override fun onDone(utteranceId: String?) { PlayerManager.setDucked(false) }
                @Deprecated("Deprecated in Java") override fun onError(utteranceId: String?) { PlayerManager.setDucked(false) }
            })
            tts = it
            return
        }
        engine.speak(text, TextToSpeech.QUEUE_FLUSH, null, "dj")
    }
}
