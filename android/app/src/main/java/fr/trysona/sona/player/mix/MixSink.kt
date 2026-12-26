package fr.trysona.sona.player.mix

import android.content.Context
import android.os.Handler
import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.Format
import androidx.media3.common.MimeTypes
import androidx.media3.common.util.UnstableApi
import androidx.media3.common.util.Util
import androidx.media3.decoder.DecoderInputBuffer
import androidx.media3.exoplayer.DefaultRenderersFactory
import androidx.media3.exoplayer.Renderer
import androidx.media3.exoplayer.audio.AudioRendererEventListener
import androidx.media3.exoplayer.audio.AudioSink
import androidx.media3.exoplayer.audio.ForwardingAudioSink
import androidx.media3.exoplayer.audio.MediaCodecAudioRenderer
import androidx.media3.exoplayer.mediacodec.MediaCodecSelector
import androidx.media3.exoplayer.source.MediaSource
import java.nio.ByteBuffer
import java.nio.ByteOrder

/**
 * Sortie audio du lecteur. Les titres y passent l'un après l'autre dans un flux qui ne s'arrête jamais (cœur C++, `Line`) :
 * au point de mix, le premier titre s'arrête, le second commence aussitôt et porte la fin du premier, rendue d'avance.
 * Un seul lecteur, une seule session média : notification, écran verrouillé et Bluetooth ne voient qu'un changement de titre.
 *
 * Tout s'appelle depuis le fil de lecture, sauf ce qui est marqué `@Volatile`.
 */
@OptIn(UnstableApi::class)
internal class MixSink(private val inner: AudioSink, private val wanted: () -> Boolean) : ForwardingAudioSink(inner) {
    object State { const val IDLE = 0; const val ARMED = 1; const val GLIDING = 2; const val MIXING = 3; const val FINISHED = 4; const val DROPPED = 5 }
    private class Config(val format: Format, val size: Int, val channels: IntArray?)

    @Volatile var state = State.IDLE; private set
    /** Cadence de sortie ; 0 quand le son passe sans nous. */
    @Volatile var rate = 0; private set

    private var line = 0L
    private var lineRate = 0
    /** Le son va droit au téléphone (AutoMix coupé, format non pris en charge). */
    private var direct = true
    private var config: Config? = null
    /** Réglage à transmettre quand tout ce qui précède sera sorti. */
    private var waiting: Config? = null
    /** Rien reçu depuis le dernier saut : la cadence et le mode peuvent changer sans que rien ne s'entende. */
    private var fresh = true
    private var frameBytes = 4
    private var pending: ByteBuffer = EMPTY
    private var pendingUs = 0L
    private var copy: ByteBuffer = EMPTY

    // Qui est qui : chaque titre de la file a une identité stable, et une place dans le temps du lecteur.
    private val names = object : LinkedHashMap<Any, Long>(64, 0.75f, true) { override fun removeEldestEntry(eldest: MutableMap.MutableEntry<Any, Long>) = size > 300 }
    private val streams = ArrayDeque<Pair<Long, Long>>()
    private var stream = -1L
    private var offsetUs = 0L

    private var armedA = -1L
    private var armedB = -1L
    private var armedLag = 0.0
    /** La fin du premier titre n'a pas été décodée : sans mix, il faudrait la relire. */
    private var skipped = false
    /** Titre à relire depuis sa position : le mix est abandonné et sa fin manque. */
    @Volatile var hole: Any? = null; private set
    private var armedUid: Any? = null

    // MARK: Titres

    private fun name(uid: Any): Long = names.getOrPut(uid) { next++ }
    private var next = 1L

    /** Un titre va arriver, à cette place dans le temps du lecteur. */
    fun announce(offsetUs: Long, uid: Any) { streams.removeAll { it.first == offsetUs }; streams.addLast(offsetUs to name(uid)); while (streams.size > 16) streams.removeFirst() }
    private fun streamAt(offsetUs: Long) = streams.lastOrNull { it.first == offsetUs }?.second ?: -1L

    override fun setOutputStreamOffsetUs(outputStreamOffsetUs: Long) {
        inner.setOutputStreamOffsetUs(outputStreamOffsetUs)
        offsetUs = outputStreamOffsetUs; stream = streamAt(offsetUs)
        if (line != 0L) MixCore.lineStream(line, stream, offsetUs / 1e6)
        publish()
    }

    /** Vrai si cet échantillon encodé ne s'entendra pas : inutile de le décoder. */
    fun discard(timeUs: Long, streamOffsetUs: Long): Boolean {
        if (direct || line == 0L || armedA < 0) return false
        val cut = MixCore.lineCut(line); val who = streamAt(streamOffsetUs); val at = (timeUs - streamOffsetUs) / 1e6
        if (cut < 0) return false
        // Ni la fin du premier titre, ni le début du second quand il est déjà dans le mix : son décodeur serait en retard au relais.
        if (!(who == armedA && at >= cut + armedLag + 0.35) && !(who == armedB && at < MixCore.lineInto(line) - 0.35)) return false
        skipped = true
        return true
    }

    // MARK: Format

    private fun usable(c: Config) = MixCore.available && c.channels == null && c.format.sampleMimeType == MimeTypes.AUDIO_RAW &&
        c.format.channelCount in 1..8 && c.format.sampleRate in 8000..192_000 && c.format.pcmEncoding in ENCODINGS

    override fun configure(inputFormat: Format, specifiedBufferSize: Int, outputChannels: IntArray?) {
        val c = Config(inputFormat, specifiedBufferSize, outputChannels)
        config = c
        val mine = usable(c) && if (fresh) wanted() else !direct
        if (!mine) {
            if (direct) { inner.configure(inputFormat, specifiedBufferSize, outputChannels); return }
            // Le son déjà préparé sort d'abord.
            MixCore.lineFinish(line); direct = true; rate = 0
            if (drained()) inner.configure(inputFormat, specifiedBufferSize, outputChannels) else waiting = c
            publish(); return
        }
        val sr = inputFormat.sampleRate
        if (direct || line == 0L || (fresh && lineRate != sr && state != State.ARMED && state != State.GLIDING)) {
            if (line == 0L || lineRate != sr) {
                if (line != 0L) MixCore.lineFree(line)
                line = MixCore.lineNew(sr.toDouble()); lineRate = sr
                if (line == 0L) { direct = true; rate = 0; inner.configure(inputFormat, specifiedBufferSize, outputChannels); return }
            }
            for ((id, db) in gains) MixCore.lineGain(line, id, db)
            MixCore.lineStream(line, stream, offsetUs / 1e6)
            inner.configure(Util.getPcmFormat(C.ENCODING_PCM_16BIT, 2, lineRate), 0, null)
            direct = false; waiting = null
        }
        rate = lineRate
        frameBytes = Util.getPcmFrameSize(inputFormat.pcmEncoding, inputFormat.channelCount)
        MixCore.lineFormat(line, sr.toDouble(), inputFormat.channelCount, inputFormat.pcmEncoding, maxOf(0, inputFormat.encoderDelay), maxOf(0, inputFormat.encoderPadding))
        publish()
    }

    // MARK: Son

    override fun handleDiscontinuity() { if (direct) inner.handleDiscontinuity() }

    override fun handleBuffer(buffer: ByteBuffer, presentationTimeUs: Long, encodedAccessUnitCount: Int): Boolean {
        if (!drain()) return false
        waiting?.let { inner.configure(it.format, it.size, it.channels); waiting = null }
        fresh = false
        if (direct) return inner.handleBuffer(buffer, presentationTimeUs, encodedAccessUnitCount)
        val frames = buffer.remaining() / frameBytes
        if (frames > 0) {
            if (buffer.isDirect) MixCore.linePush(line, buffer, buffer.position(), frames, presentationTimeUs / 1e6)
            else {
                if (copy.capacity() < buffer.remaining()) copy = direct(buffer.remaining())
                copy.clear(); copy.put(buffer.duplicate()); MixCore.linePush(line, copy, 0, frames, presentationTimeUs / 1e6)
            }
        }
        buffer.position(buffer.limit())
        publish(); drain()
        return true
    }

    private fun drained() = !pending.hasRemaining() && (line == 0L || MixCore.lineReady(line) == 0)

    /** Donne au téléphone ce qui est prêt. Faux s'il n'en veut plus pour l'instant. */
    private fun drain(): Boolean {
        while (true) {
            if (pending.hasRemaining() && !inner.handleBuffer(pending, pendingUs, 1)) return false
            val bytes = if (line == 0L) 0 else MixCore.lineReady(line)
            if (bytes == 0) return true
            if (pending.capacity() < bytes) pending = direct(maxOf(bytes, 32_768))
            pendingUs = Math.round(MixCore.lineOutTime(line) * 1e6)
            MixCore.lineTake(line, pending)
            pending.position(0).limit(bytes)
        }
    }

    override fun playToEndOfStream() {
        if (!direct) MixCore.lineFinish(line)
        if (!drain()) return
        waiting?.let { inner.configure(it.format, it.size, it.channels); waiting = null }
        inner.playToEndOfStream()
    }

    override fun isEnded() = drained() && inner.isEnded
    override fun hasPendingData() = !drained() || inner.hasPendingData()

    override fun getCurrentPositionUs(sourceEnded: Boolean): Long {
        val p = inner.getCurrentPositionUs(sourceEnded)
        if (direct || p == AudioSink.CURRENT_POSITION_NOT_SET) return p
        return Math.round(MixCore.linePosition(line, p / 1e6) * 1e6)
    }

    override fun flush() { forget(); inner.flush(); settle() }
    override fun reset() { forget(); inner.reset() }
    override fun release() { inner.release(); if (line != 0L) MixCore.lineFree(line); line = 0L; direct = true; rate = 0; state = State.IDLE; pending = EMPTY }

    private fun forget() {
        pending = EMPTY; fresh = true; skipped = false
        if (line != 0L) MixCore.lineFlush(line)
        publish()
    }

    /** Après un saut : AutoMix vient peut-être d'être allumé ou coupé, ou la cadence a changé. */
    private fun settle() {
        val c = config ?: return
        val mine = usable(c) && wanted()
        if (waiting != null || mine == direct || (mine && lineRate != c.format.sampleRate)) { waiting = null; runCatching { configure(c.format, c.size, c.channels) } }
    }

    // MARK: Commandes du moteur (postées sur le fil de lecture)

    private val gains = LinkedHashMap<Long, Double>()

    /** Correction de sonie d'un titre (dB, jamais positive) : dès son début s'il n'a pas commencé, très progressive sinon. */
    fun gain(uid: Any, db: Double) {
        val id = name(uid); gains.remove(id); gains[id] = db; while (gains.size > 24) gains.remove(gains.keys.first())
        if (line != 0L) MixCore.lineGain(line, id, db)
    }

    /** Prépare le passage de [a] à [b]. Faux si la sortie a changé entre-temps. */
    fun arm(session: Long, plan: Long, a: Any, b: Any, lag: Double, rate: Int): Boolean {
        if (direct || line == 0L || rate != lineRate || state == State.MIXING || state == State.GLIDING) return false
        armedA = name(a); armedB = name(b); armedUid = a; armedLag = lag; skipped = false
        MixCore.lineArm(line, session, plan, armedA, armedB, lag)
        publish()
        return state == State.ARMED
    }

    /** Renonce au mix. Vrai si le premier titre doit être relu (sa fin n'avait pas été décodée). */
    fun disarm(): Boolean {
        if (line == 0L) return false
        val before = state
        MixCore.lineDisarm(line); publish()
        if (skipped && before == State.GLIDING) hole = armedUid
        return hole != null
    }

    fun listen() { if (line != 0L) MixCore.lineListen(line) }
    /** Seconde du début de l'extrait écouté, ou -1. */
    fun heard(): Double = if (line == 0L) -1.0 else MixCore.lineHeard(line)
    fun measure(reader: Long, window: Double): Double = if (line == 0L) Double.NaN else MixCore.lineMeasure(line, reader, window)

    private fun publish() {
        state = if (line == 0L || direct) State.IDLE else MixCore.lineState(line)
        if (state == State.MIXING || state == State.FINISHED) skipped = false
        hole = if (skipped && (state == State.IDLE || state == State.DROPPED)) armedUid else null
    }

    private companion object {
        val EMPTY: ByteBuffer = ByteBuffer.allocateDirect(0)
        val ENCODINGS = setOf(C.ENCODING_PCM_16BIT, C.ENCODING_PCM_8BIT, C.ENCODING_PCM_FLOAT, C.ENCODING_PCM_24BIT, C.ENCODING_PCM_32BIT)
        fun direct(bytes: Int): ByteBuffer = ByteBuffer.allocateDirect(bytes).order(ByteOrder.LITTLE_ENDIAN)
    }
}

/** Le décodeur habituel, qui dit à la sortie quel titre arrive et saute ce qui vient après le point de mix. */
@OptIn(UnstableApi::class)
internal class MixRenderer(
    context: Context, codecs: androidx.media3.exoplayer.mediacodec.MediaCodecAdapter.Factory, selector: MediaCodecSelector, fallback: Boolean,
    handler: Handler?, listener: AudioRendererEventListener?, private val out: MixSink,
) : MediaCodecAudioRenderer(context, codecs, selector, fallback, handler, listener, out) {
    override fun onStreamChanged(formats: Array<out Format>, startPositionUs: Long, offsetUs: Long, mediaPeriodId: MediaSource.MediaPeriodId) {
        out.announce(offsetUs, mediaPeriodId.periodUid)
        super.onStreamChanged(formats, startPositionUs, offsetUs, mediaPeriodId)
    }

    override fun shouldDiscardDecoderInputBuffer(buffer: DecoderInputBuffer): Boolean {
        if (!buffer.isEndOfStream && out.discard(buffer.timeUs, streamOffsetUs)) { buffer.clear(); decoderCounters.skippedInputBufferCount++; return true }
        return super.shouldDiscardDecoderInputBuffer(buffer)
    }
}

@OptIn(UnstableApi::class)
internal class MixRenderers(context: Context, private val output: AudioSink? = null, private val wanted: () -> Boolean) : DefaultRenderersFactory(context) {
    lateinit var sink: MixSink
        private set
    val isReady get() = ::sink.isInitialized

    override fun buildAudioSink(context: Context, enableFloatOutput: Boolean, enableAudioTrackPlaybackParams: Boolean): AudioSink? =
        (output ?: super.buildAudioSink(context, enableFloatOutput, enableAudioTrackPlaybackParams))?.let { MixSink(it, wanted).also { made -> sink = made } }

    override fun buildAudioRenderers(
        context: Context, extensionRendererMode: Int, mediaCodecSelector: MediaCodecSelector, enableDecoderFallback: Boolean,
        audioSink: AudioSink, eventHandler: Handler, eventListener: AudioRendererEventListener, out: ArrayList<Renderer>,
    ) {
        out.add(MixRenderer(context, codecAdapterFactory, mediaCodecSelector, enableDecoderFallback, eventHandler, eventListener, audioSink as MixSink))
    }
}
