package fr.trysona.sona.player.mix

import android.content.Context
import androidx.media3.common.C
import androidx.media3.common.Format
import androidx.media3.common.PlaybackParameters
import androidx.media3.common.util.Clock
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.audio.AudioSink
import androidx.media3.exoplayer.audio.DefaultAudioSink
import androidx.media3.exoplayer.audio.ForwardingAudioSink
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.abs

/** Saute le test si le cœur n'a pas pu être compilé ici ; sur GitHub, c'est un échec. */
internal fun needCore() { if (System.getenv("CI") != null) check(MixCore.available) { "cœur AutoMix absent" } else org.junit.Assume.assumeTrue(MixCore.available) }

/** Un WAV stéréo 16 bits, effacé à la fin des tests. */
internal fun wavFile(rate: Int, frames: Int, sample: (Int) -> Double): File {
    val b = ByteBuffer.allocate(44 + frames * 4).order(ByteOrder.LITTLE_ENDIAN)
    b.put("RIFF".toByteArray()).putInt(36 + frames * 4).put("WAVEfmt ".toByteArray()).putInt(16).putShort(1).putShort(2).putInt(rate).putInt(rate * 4).putShort(4).putShort(16).put("data".toByteArray()).putInt(frames * 4)
    for (i in 0 until frames) { val v = Math.round(sample(i)).toInt().toShort(); b.putShort(v).putShort(v) }
    return File.createTempFile("sona", ".wav").apply { deleteOnExit(); writeBytes(b.array()) }
}

/** Haut-parleur simulé : avance avec l'horloge du test et garde tout ce qu'il a reçu depuis le dernier vidage. */
@UnstableApi
internal class Speaker(context: Context, private val clock: Clock) : ForwardingAudioSink(DefaultAudioSink.Builder(context).build()) {
    var configured = 0; var starts = 0
    private var rate = 0; private var playing = false; private var since = 0L; private var before = 0.0; private var ended = false; private var origin = 0L
    private var bytes = ByteBuffer.allocate(1 shl 20).order(ByteOrder.LITTLE_ENDIAN); private var fresh = true
    private val written get() = bytes.position() / 4 / rate.coerceAtLeast(1).toDouble()
    private fun played() = minOf(written, before + if (playing) (clock.elapsedRealtime() - since) / 1000.0 else 0.0)
    @Synchronized fun describe() = "sorti $written s, joué ${played()} s, $configured réglages, joue $playing"
    @Synchronized fun samples(): ShortArray = ShortArray(bytes.position() / 2).also { bytes.duplicate().order(ByteOrder.LITTLE_ENDIAN).flip().let { b -> (b as ByteBuffer).order(ByteOrder.LITTLE_ENDIAN).asShortBuffer().get(it) } }
    @Synchronized override fun configure(inputFormat: Format, specifiedBufferSize: Int, outputChannels: IntArray?) { check(inputFormat.channelCount == 2 && inputFormat.pcmEncoding == C.ENCODING_PCM_16BIT); rate = inputFormat.sampleRate; configured++ }
    @Synchronized override fun handleBuffer(buffer: ByteBuffer, presentationTimeUs: Long, encodedAccessUnitCount: Int): Boolean {
        if (fresh) { fresh = false; starts++; since = clock.elapsedRealtime(); before = 0.0; origin = presentationTimeUs }
        if (abs((presentationTimeUs - origin) / 1e6 - written) > 0.002) throw AssertionError("trou : $presentationTimeUs au lieu de $written")
        // Le son s'est arrêté faute de données : l'horloge repart d'ici.
        if (written - played() > 0.5) return false
        if (bytes.remaining() < buffer.remaining()) bytes = ByteBuffer.allocate(bytes.capacity() * 2).order(ByteOrder.LITTLE_ENDIAN).put(bytes.flip() as ByteBuffer)
        bytes.put(buffer); return true
    }
    @Synchronized override fun play() { if (!playing) { playing = true; since = clock.elapsedRealtime() } }
    @Synchronized override fun pause() { if (playing) { before = played(); playing = false } }
    @Synchronized override fun flush() { bytes.clear(); before = 0.0; since = clock.elapsedRealtime(); fresh = true; ended = false; starts = 0 }
    @Synchronized override fun getCurrentPositionUs(sourceEnded: Boolean): Long = if (fresh) AudioSink.CURRENT_POSITION_NOT_SET else origin + (played() * 1e6).toLong()
    override fun playToEndOfStream() { ended = true }
    @Synchronized override fun isEnded() = fresh || (ended && played() >= written)
    @Synchronized override fun hasPendingData() = !fresh && played() < written
    override fun handleDiscontinuity() {}
    override fun reset() = flush()
    override fun release() {}
    override fun setVolume(volume: Float) {}
    override fun getPlaybackParameters(): PlaybackParameters = PlaybackParameters.DEFAULT
    override fun setPlaybackParameters(playbackParameters: PlaybackParameters) {}
}
