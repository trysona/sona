package fr.trysona.sona.player.mix

import android.content.Context
import android.media.MediaCodec
import android.media.MediaFormat
import android.net.Uri
import android.os.Process
import androidx.annotation.OptIn
import androidx.media3.common.MimeTypes
import androidx.media3.common.util.UnstableApi
import androidx.media3.common.util.Util
import androidx.media3.datasource.FileDataSource
import androidx.media3.exoplayer.MediaExtractorCompat
import androidx.media3.extractor.DefaultExtractorsFactory
import fr.trysona.sona.net.Api
import fr.trysona.sona.net.Lyrics
import fr.trysona.sona.net.SonaApi
import fr.trysona.sona.net.Track
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.async
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.isActive
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.Executors
import kotlin.coroutines.coroutineContext

/** Ligne de paroles : où l'on chante, et combien de lettres (0 : plus rien). */
@Serializable data class MixLine(val time: Double, val length: Int)

/** Façon d'enchaîner choisie par le cœur. Mêmes noms que `Plan::json` (docs/AUTOMIX_SPEC.md). */
@Serializable data class MixPlan(
    val technique: String, val label: String = "", val style: String = "normal", val beatMatched: Boolean = false, val score: Double = 0.0,
    val aLead: Double = 0.0, val aEntry: Double = 0.0, val bStart: Double = 0.0, val lead: Double = 0.0, val length: Double = 0.0,
    val swap: Double = 0.0, val tempo: Double = 1.0, val bars: Double = 0.0, val scores: Map<String, Double> = emptyMap(),
    val reasons: List<String> = emptyList(), val others: List<Other> = emptyList(),
    /** Le début du second titre est rendu avec la fin du premier jusqu'à l'instant [hand] ; il prend alors la suite à la seconde [bHand]. */
    val hand: Double? = null, val bHand: Double? = null, val headTempo: Double = 1.0, val introBars: Double = 0.0, val introTimes: Double = 0.0, val loopBars: Double = 0.0,
) {
    @Serializable data class Other(val technique: String, val score: Double)
    val mixes: Boolean get() = technique != "none"
    /** Place où le second titre commence à être lu, et sa seconde (à vitesse normale) à l'instant 0 du mix. */
    val into: Double get() = bHand ?: bStart
    val origin: Double get() = if (hand != null && bHand != null) bHand - hand else bStart
}

/** Ce que l'app demande au cœur. */
@Serializable data class MixRequest(
    val style: String, val sameAlbum: Boolean = false, val mixAlbums: Boolean = false, val from: Double = 0.0,
    val gainA: Double = 0.0, val gainB: Double = 0.0, val last: String = "", val lastLength: Double = 0.0,
    val lyricsA: List<MixLine> = emptyList(), val lyricsB: List<MixLine> = emptyList(),
    val instrumentalA: Boolean = false, val instrumentalB: Boolean = false,
)

/**
 * L'atelier (équivalent de `MixStudio.swift`) : décode les fichiers, analyse les titres (une seule fois, gardé sur le téléphone)
 * et rend la fin des morceaux. Un seul fil de travail, moins prioritaire que l'interface et que le son.
 */
@OptIn(UnstableApi::class)
internal object MixStudio {
    class Study(val json: ByteArray, val loudness: Double, val duration: Double, val lyrics: List<MixLine>, val instrumental: Boolean)
    @Serializable private data class Summary(val loudness: Double, val duration: Double)
    @Serializable private data class Words(val lines: List<MixLine> = emptyList(), val instrumental: Boolean = false)

    private lateinit var dir: File
    private lateinit var context: Context
    private val worker = Executors.newSingleThreadExecutor { r -> Thread({ runCatching { Process.setThreadPriority(5) }; r.run() }, "sona-automix") }.asCoroutineDispatcher()
    private val scope = CoroutineScope(SupervisorJob() + worker)
    private val studies = object : LinkedHashMap<String, Study>(32, 0.75f, true) { override fun removeEldestEntry(eldest: MutableMap.MutableEntry<String, Study>) = size > 40 }
    private val running = HashMap<String, Deferred<Study?>>()
    private const val MAX_FILES = 4000

    fun init(context: Context) { this.context = context.applicationContext; dir = File(context.noBackupFilesDir, "automix").apply { mkdirs() } }

    /** Le modèle de voix livré avec l'appli, chargé au premier besoin et gardé. */
    private val voice: Long by lazy { runCatching { MixCore.voiceLoad(context.assets.open("yamnet-voice.bin").use { it.readBytes() }) }.getOrDefault(0L) }

    /** Analyse déjà faite, sinon la fait. À appeler du fil principal ; deux demandes pour le même titre n'en font qu'une. */
    suspend fun study(track: Track, file: File): Study? {
        val key = "${track.id}|${file.length()}"
        studies[key]?.let { return it }
        // Lancée à part : un saut de titre n'interrompt pas une analyse presque finie, elle servira plus tard.
        val job = running.getOrPut(key) { scope.async { runCatching { make(track, key, file) }.getOrNull() } }
        val study = try { job.await() } finally { if (job.isCompleted) running.remove(key) }
        if (study != null) studies[key] = study
        return study
    }

    private suspend fun make(track: Track, key: String, file: File): Study? {
        val name = key.replace(Regex("[^A-Za-z0-9]"), "_").takeLast(150)
        val analysis = File(dir, "$name.v${MixCore.version()}.json")
        val json = analysis.takeIf { it.exists() }?.readBytes() ?: (analyze(file) ?: return null).also { keep(analysis, it); prune() }
        val sum = runCatching { Api.json.decodeFromString<Summary>(json.decodeToString()) }.getOrElse { analysis.delete(); return null }
        val words = words(track, File(dir, "$name.paroles.json"))
        return Study(json, sum.loudness, sum.duration, words.lines, words.instrumental)
    }

    /** Jamais de fichier à moitié écrit. */
    private fun keep(file: File, bytes: ByteArray) { runCatching { val tmp = File(file.path + ".tmp"); tmp.writeBytes(bytes); tmp.renameTo(file) } }

    private suspend fun words(track: Track, file: File): Words {
        runCatching { if (file.exists()) return Api.json.decodeFromString(Words.serializer(), file.readText()) }
        // Un échec réseau n'est pas gardé ; « pas de paroles », si.
        val found = runCatching { SonaApi.lyrics(track) }.getOrElse { return Words() }
        // Synchro devinée : trop imprécise pour décider où couper.
        val words = Words(if (found != null && found.synced && found.approximate != true) lines(found) else emptyList(), found?.instrumental == true)
        keep(file, Api.json.encodeToString(Words.serializer(), words).encodeToByteArray())
        return words
    }

    fun lines(lyrics: Lyrics): List<MixLine> = buildList {
        lyrics.lines.forEachIndexed { i, line ->
            val time = line.time ?: return@forEachIndexed
            val text = line.text.trim()
            add(MixLine(time, if (text.any { it.isLetter() }) text.length else 0))
            val next = lyrics.lines.getOrNull(i + 1)?.time ?: Double.POSITIVE_INFINITY
            val end = line.end
            if (end != null && end > time && next - end > 1) add(MixLine(end, 0))
        }
    }

    private fun prune() {
        val files = dir.listFiles() ?: return
        if (files.size > MAX_FILES) files.sortedBy { it.lastModified() }.take(files.size - MAX_FILES * 3 / 4).forEach { it.delete() }
    }

    private fun duration(file: File): Double? = runCatching {
        val r = android.media.MediaMetadataRetriever()
        try { r.setDataSource(file.path); r.extractMetadata(android.media.MediaMetadataRetriever.METADATA_KEY_DURATION)?.toDouble()?.div(1000) } finally { r.release() }
    }.getOrNull()

    private suspend fun analyze(file: File): ByteArray? {
        val reader = MixCore.readerNew(voice, true, 0.0)
        if (reader == 0L) return null
        try {
            if (decode(file, reader, 0.0, Double.POSITIVE_INFINITY)) return MixCore.readerFinish(reader, false)
            // Un défaut dans les toutes dernières secondes ne prive pas le titre de son mix.
            val length = duration(file) ?: return null
            val json = MixCore.readerFinish(reader, false) ?: return null
            val end = Api.json.decodeFromString<Summary>(json.decodeToString()).duration
            return json.takeIf { end > 30 && end > length - 5 }
        } finally { MixCore.readerFree(reader) }
    }

    /**
     * Un passage du fichier, gardé en mémoire native et confié à [owner] avant de rendre la main : une annulation juste à la fin
     * ne perd rien. Faux s'il est illisible.
     */
    suspend fun passage(file: File, from: Double, to: Double, rate: Int, owner: (Long) -> Unit): Boolean = withContext(worker) {
        if (to - from > 200) return@withContext false
        val reader = MixCore.readerNew(0, false, rate.toDouble())
        if (reader == 0L) return@withContext false
        owner(reader)
        if (!decode(file, reader, from, to)) return@withContext false
        MixCore.readerFinish(reader, false)
        MixCore.readerEnd(reader) > from
    }

    /** D'où viennent les titres (posé par le lecteur). */
    var http: androidx.media3.datasource.DataSource.Factory? = null

    /** Termine le chargement d'un titre pris en route. Un échec n'est pas grave : il n'y aura pas de mix. */
    suspend fun complete(uri: Uri) = withContext(kotlinx.coroutines.Dispatchers.IO) {
        val job = coroutineContext
        runCatching { http?.let { SoundStore.complete(uri, it) { !job.isActive } } }
        Unit
    }

    /** Un travail court du cœur (plan, rendu) hors du fil principal. */
    suspend fun <T> work(block: () -> T): T = withContext(worker) { block() }

    /** Décode comme le lecteur : mêmes extracteurs, même décodeur, mêmes horodatages. */
    private suspend fun decode(file: File, reader: Long, from: Double, to: Double): Boolean {
        val extractor = MediaExtractorCompat(DefaultExtractorsFactory(), FileDataSource.Factory())
        var codec: MediaCodec? = null
        try {
            extractor.setDataSource(Uri.fromFile(file), 0)
            val index = (0 until extractor.trackCount).firstOrNull { MimeTypes.isAudio(extractor.getTrackFormat(it).getString(MediaFormat.KEY_MIME)) } ?: return false
            val format = extractor.getTrackFormat(index)
            val mime = format.getString(MediaFormat.KEY_MIME) ?: return false
            extractor.selectTrack(index)
            // MP3 : la position après un saut est approchée ; on lit depuis le début.
            if (from > 1 && mime != MimeTypes.AUDIO_MPEG) extractor.seekTo(((from - 0.5) * 1e6).toLong(), MediaExtractorCompat.SEEK_TO_PREVIOUS_SYNC)
            val trimStart = format.number("encoder-delay") ?: 0; val trimEnd = format.number("encoder-padding") ?: 0
            var channels = format.number(MediaFormat.KEY_CHANNEL_COUNT) ?: return false
            var encoding = format.number("pcm-encoding") ?: 2
            var frame = 0
            fun begin(rate: Int): Boolean { frame = Util.getPcmFrameSize(encoding, channels); return MixCore.readerFormat(reader, rate.toDouble(), channels, encoding, trimStart, trimEnd) }
            fun give(data: ByteBuffer, offset: Int, size: Int, timeUs: Long) {
                val frames = size / frame
                if (frames > 0 && (timeUs / 1e6 >= from - 0.25 || from <= 0)) MixCore.readerPush(reader, data, offset, frames, timeUs / 1e6)
            }
            if (mime == MimeTypes.AUDIO_RAW) {
                if (!begin(format.number(MediaFormat.KEY_SAMPLE_RATE) ?: return false)) return false
                var data = ByteBuffer.allocateDirect(1 shl 18).order(ByteOrder.nativeOrder())
                while (true) {
                    coroutineContext.ensureActive()
                    val size = extractor.sampleSize
                    if (size < 0 || extractor.sampleTime / 1e6 > to) return true
                    if (size > data.capacity()) data = ByteBuffer.allocateDirect(size.toInt()).order(ByteOrder.nativeOrder())
                    data.clear(); val n = extractor.readSampleData(data, 0); if (n < 0) return true
                    give(data, 0, n, extractor.sampleTime); extractor.advance()
                }
            }
            val c = MediaCodec.createDecoderByType(mime).also { codec = it }
            // Sans le remplissage annoncé : certains décodeurs le retireraient d'eux-mêmes, pas celui du lecteur.
            c.configure(MediaFormat.createAudioFormat(mime, format.number(MediaFormat.KEY_SAMPLE_RATE) ?: return false, channels).also { f ->
                for (i in 0..3) format.getByteBuffer("csd-$i")?.let { f.setByteBuffer("csd-$i", it) }
                format.number(MediaFormat.KEY_MAX_INPUT_SIZE)?.let { f.setInteger(MediaFormat.KEY_MAX_INPUT_SIZE, it) }
            }, null, null, 0)
            c.start()
            val info = MediaCodec.BufferInfo()
            var fed = false; var idle = 0
            while (true) {
                coroutineContext.ensureActive()
                if (!fed) {
                    val i = c.dequeueInputBuffer(0)
                    if (i >= 0) {
                        idle = 0
                        val n = extractor.sampleSize.takeIf { it >= 0 && extractor.sampleTime / 1e6 <= to + 0.2 }?.let { extractor.readSampleData(c.getInputBuffer(i)!!, 0) } ?: -1
                        if (n < 0) { c.queueInputBuffer(i, 0, 0, 0, MediaCodec.BUFFER_FLAG_END_OF_STREAM); fed = true }
                        else { c.queueInputBuffer(i, 0, n, extractor.sampleTime, 0); extractor.advance() }
                    }
                }
                val o = c.dequeueOutputBuffer(info, if (fed) 10_000 else 2_000)
                when {
                    o == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED -> {
                        val f = c.outputFormat
                        channels = f.number(MediaFormat.KEY_CHANNEL_COUNT) ?: channels; encoding = f.number(MediaFormat.KEY_PCM_ENCODING) ?: 2
                        if (!begin(f.number(MediaFormat.KEY_SAMPLE_RATE) ?: return false)) return false
                    }
                    o >= 0 -> {
                        idle = 0
                        if (info.size > 0 && frame > 0) give(c.getOutputBuffer(o)!!, info.offset, info.size, info.presentationTimeUs)
                        c.releaseOutputBuffer(o, false)
                        if (info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0) return true
                    }
                    // Un décodeur muet dix secondes ne répondra plus.
                    ++idle > 2_000 -> return false
                }
            }
        } catch (e: kotlinx.coroutines.CancellationException) { throw e } catch (_: Exception) { return false } finally {
            runCatching { codec?.stop() }; runCatching { codec?.release() }; extractor.release()
        }
    }

    private fun MediaFormat.number(key: String): Int? = if (containsKey(key)) runCatching { getInteger(key) }.getOrNull() else null
}
