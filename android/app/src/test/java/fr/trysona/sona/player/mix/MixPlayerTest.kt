package fr.trysona.sona.player.mix

import android.app.Application
import android.content.Context
import android.net.Uri
import android.os.Handler
import androidx.media3.common.C
import androidx.media3.common.Format
import androidx.media3.common.MediaItem
import androidx.media3.common.MimeTypes
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.util.Clock
import androidx.media3.common.util.ParsableByteArray
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.FileDataSource
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.extractor.DefaultExtractorsFactory
import androidx.media3.extractor.Extractor
import androidx.media3.extractor.ExtractorInput
import androidx.media3.extractor.ExtractorOutput
import androidx.media3.extractor.ExtractorsFactory
import androidx.media3.extractor.PositionHolder
import androidx.media3.extractor.SeekMap
import androidx.media3.extractor.SeekPoint
import androidx.media3.extractor.TrackOutput
import androidx.media3.test.utils.FakeClock
import androidx.media3.test.utils.robolectric.RobolectricUtil
import androidx.media3.test.utils.robolectric.ShadowMediaCodecConfig
import androidx.test.core.app.ApplicationProvider
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.CompletableFuture
import java.util.concurrent.TimeUnit
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.sin

/** Un vrai ExoPlayer, notre sortie et le cœur C++ : seul le téléphone (haut-parleur, décodeur) est simulé. On écoute ce qui sort. */
@UnstableApi
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], application = Application::class)
class MixPlayerTest {
    @get:Rule val codecs: ShadowMediaCodecConfig = ShadowMediaCodecConfig.withCodecs(listOf(ShadowMediaCodecConfig.CODEC_INFO_FLAC), emptyList())

    private val context: Context get() = ApplicationProvider.getApplicationContext()
    private val clock = FakeClock(true)
    private val folder = File(System.getProperty("sona.automix.vectors") ?: "../../automix/tests/vectors")
    private lateinit var out: Speaker
    private lateinit var renderers: MixRenderers
    private lateinit var player: ExoPlayer
    private val events = mutableListOf<String>()
    private val json = Json { ignoreUnknownKeys = true }

    @Before fun open() = needCore()
    @After fun close() { if (::player.isInitialized) player.release() }

    private fun build(coded: Boolean) {
        out = Speaker(context, clock); renderers = MixRenderers(context, out) { true }
        val sources = DefaultMediaSourceFactory(FileDataSource.Factory(), if (coded) ExtractorsFactory { arrayOf(PackedWav()) } else DefaultExtractorsFactory())
        player = ExoPlayer.Builder(context, renderers).setClock(clock).setMediaSourceFactory(sources).build()
        player.addListener(object : Player.Listener {
            override fun onMediaItemTransition(item: MediaItem?, reason: Int) { events += "titre ${player.currentMediaItemIndex} raison $reason" }
            override fun onPlayerError(error: PlaybackException) { events += "erreur $error ${error.cause}" }
        })
    }

    private val planned by lazy {
        val a = File(folder, "dnb1.json").readBytes(); val b = File(folder, "dnb2.json").readBytes()
        val native = MixCore.plan(a, b, File(folder, "dnb1-dnb2-normal.request.json").readBytes())
        native to json.decodeFromString<MixPlan>(MixCore.planJson(native)!!.decodeToString())
    }

    private fun <T> playback(block: (MixSink) -> T): T {
        val done = CompletableFuture<T>()
        Handler(player.playbackLooper).post { try { done.complete(block(renderers.sink)) } catch (e: Throwable) { done.completeExceptionally(e) } }
        return done.get(5, TimeUnit.SECONDS)
    }

    private fun until(ms: Long = 8_000, test: () -> Boolean) = try { RobolectricUtil.runMainLooperUntil({ Thread.sleep(1); test() }, ms, Clock.DEFAULT) } catch (e: java.util.concurrent.TimeoutException) {
        throw AssertionError("bloqué : titre ${player.currentMediaItemIndex} à ${player.currentPosition} ms, état ${player.playbackState}, joue ${player.isPlaying}, mix ${renderers.sink.state}, horloge ${clock.elapsedRealtime()}, ${out.describe()}, $events", e)
    }

    /** Lance A six secondes avant le mix, B derrière, et arme. */
    private fun start(coded: Boolean, rateB: Int = 44_100, arm: Boolean = true) {
        build(coded)
        val plan = planned.second
        player.setMediaItems(listOf(MediaItem.fromUri(Uri.fromFile(songA)), MediaItem.fromUri(Uri.fromFile(if (rateB == 44_100) songB else songB48)), MediaItem.fromUri(Uri.fromFile(songC))))
        player.seekTo(0, ((plan.aLead - 6) * 1000).toLong()); player.prepare()
        until { player.playbackState == Player.STATE_READY && player.currentTimeline.windowCount == 3 }
        until { MixEngine.uid(player, 1) != null && renderers.sink.rate > 0 }
        if (!arm) return
        val rate = renderers.sink.rate
        var tail = 0L
        assertTrue(runBlocking { MixStudio.passage(songA, MixCore.planStart(planned.first) - 1, MixCore.planEnd(planned.first) + 1, rate) { tail = it } })
        var head = 0L
        assertTrue(runBlocking { MixStudio.passage(songB, MixCore.planFromB(planned.first), MixCore.planToB(planned.first), rate) { head = it } })
        var far = 0L
        val farFrom = MixCore.planFarFromB(planned.first); val farTo = MixCore.planFarToB(planned.first)
        if (farTo > farFrom) assertTrue(runBlocking { MixStudio.passage(songB, farFrom, farTo, rate) { far = it } })
        val session = MixCore.session(planned.first, tail, head, far, rate.toDouble(), 0.0, 0.0)
        assertNotEquals(0L, session)
        val a = MixEngine.uid(player, 0)!!; val b = MixEngine.uid(player, 1)!!
        assertTrue(playback { it.arm(session, planned.first, a, b, 0.0, rate) })
        MixCore.sessionFree(session); MixCore.readerFree(tail); MixCore.readerFree(head)
    }

    private fun mixes(coded: Boolean, rateB: Int) {
        start(coded, rateB)
        val plan = planned.second; val seen = mutableListOf<Pair<Int, Long>>()
        val from = player.currentPosition / 1000.0
        player.play()
        // Le dernier écho dure 3,2 s : on attend qu'il soit éteint.
        until { seen += player.currentMediaItemIndex to player.currentPosition; player.currentMediaItemIndex == 1 && player.currentPosition > (plan.origin + plan.length) * 1000 + 3600 }
        // Un seul changement de titre, sans saut ni réouverture du haut-parleur.
        assertEquals(listOf("titre 0 raison 3", "titre 1 raison 1"), events)
        assertEquals(1, out.configured); assertEquals(1, out.starts)
        assertEquals(MixSink.State.FINISHED, renderers.sink.state)
        // La position n'a jamais reculé, et le second titre commence à son vrai point d'entrée.
        for ((x, y) in seen.zipWithNext()) assertTrue("$x puis $y", y.first > x.first || (y.first == x.first && y.second >= x.second - 2))
        val entered = seen.first { it.first == 1 }.second / 1000.0
        assertTrue("entrée à $entered", entered in plan.into - 0.01..plan.into + 0.6)
        // Le son : continu, sans clic, et le second titre intact à la fin.
        val x = out.samples(); val r = 44_100; val entry = entry(x, from, coded)
        assertTrue(rough(x, 0, entry - 40) < 100); assertTrue("entrée ${rough(x, entry - 60, entry + 60)}", rough(x, entry - 60, entry + 60) < 400); assertTrue("suite ${rough(x, entry + 60, x.size / 2)}", rough(x, entry + 60, x.size / 2) < 120)
        val end = x.size / 2; var peak = 0; for (i in end - r / 4 until end) peak = maxOf(peak, abs(x[2 * i].toInt()))
        assertEquals(9000.0, peak.toDouble(), 60.0)
        // Ce qu'on entend à la fin est bien l'instant de B que la position annonce (sinus : phase connue).
        // (les temps du plan lu ici sont arrondis au dixième de milliseconde, d'où la marge).
        val gap = shift(x, end - 2000, 210.0, plan.origin * r + end - 2000 - entry, if (rateB == r) 6.0 else 60.0)
        assertTrue("décalage de $gap échantillons", abs(gap) <= 8)
        if (coded) { player.audioDecoderCounters!!.ensureUpdated(); assertTrue("fin de A sautée : ${player.audioDecoderCounters!!.skippedInputBufferCount}", player.audioDecoderCounters!!.skippedInputBufferCount > 100) }
    }

    @Test fun mix() = mixes(coded = false, rateB = 44_100)
    @Test fun mixDecoded() = mixes(coded = true, rateB = 44_100)
    @Test fun mixOtherRate() = mixes(coded = true, rateB = 48_000)

    /** Sans mix : enchaînement exact, à l'échantillon près. */
    @Test fun gapless() {
        start(coded = true, arm = false)
        player.seekTo(0, 86_000); player.play()
        until { player.currentMediaItemIndex == 1 && player.currentPosition > 3000 }
        val x = out.samples(); val joint = (LENGTH_A * 44_100).toInt() - first(x, 86.0, true)
        val a = first(x, 86.0, true)
        for (i in 0 until joint step 97) assertEquals(9000 * sin(2 * PI * 150 * (a + i) / 44_100), x[2 * i].toDouble(), 1.0)
        for (i in 0 until 100_000 step 97) assertEquals(9000 * sin(2 * PI * 210 * i / 44_100), x[2 * (joint + i)].toDouble(), 1.0)
        assertEquals(1, out.configured)
    }

    /** « Suivant » pendant le glissement : B commence à son début, sans mix. */
    @Test fun skipWhileGliding() {
        start(coded = true); val plan = planned.second; player.play()
        until { player.currentPosition > plan.aLead * 1000 + 300 }
        player.seekToNextMediaItem()
        until { player.currentMediaItemIndex == 1 && player.currentPosition > 1500 }
        val x = out.samples()
        assertEquals(MixSink.State.DROPPED, renderers.sink.state)
        assertEquals(9000 * sin(2 * PI * 210 * 0.5), x[2 * 22_050].toDouble(), 5.0); assertTrue(rough(x, 0, x.size / 2) < 100)
    }

    /** Pause et reprise en plein mix : rien ne se perd. */
    @Test fun pauseInMix() {
        start(coded = true); val plan = planned.second; val from = player.currentPosition / 1000.0; player.play()
        until { player.currentMediaItemIndex == 1 && player.currentPosition > plan.into * 1000 + 1000 }
        player.pause(); val at = player.currentPosition; val mark = out.samples().size
        until { clock.elapsedRealtime().let { true } }
        player.play(); until { player.currentPosition > (plan.origin + plan.length) * 1000 + 1500 }
        assertTrue(at > 0 && mark > 0); val x = out.samples(); val entry = entry(x, from, true)
        assertTrue(rough(x, entry + 60, x.size / 2) < 120); assertEquals(1, out.starts)
    }

    /** Retour en arrière en plein mix : A reprend normalement et peut être mixé de nouveau. */
    @Test fun backInMix() {
        start(coded = true); val plan = planned.second; player.play()
        until { player.currentMediaItemIndex == 1 && player.currentPosition > plan.into * 1000 + 1000 }
        player.seekTo(0, 20_000)
        until { player.currentMediaItemIndex == 0 && player.currentPosition > 22_000 }
        val x = out.samples()
        val first = first(x, 20.0, true)
        for (i in 0 until 80_000 step 97) assertEquals(9000 * sin(2 * PI * 150 * (first + i) / 44_100), x[2 * i].toDouble(), 4.0)
        assertEquals(MixSink.State.DROPPED, renderers.sink.state)
    }

    /** Le titre suivant est retiré de la file pendant le glissement : A continue jusqu'au bout, puis C. */
    @Test fun nextRemoved() {
        start(coded = true); val plan = planned.second; player.play()
        until { player.currentPosition > (plan.aLead + plan.lead) * 1000 - 700 }
        player.removeMediaItem(1)
        if (playback { it.disarm() }) player.seekTo(player.currentPosition)
        until { player.currentMediaItemIndex == 1 && player.currentPosition > 1000 }
        val x = out.samples()
        // C (sinus à 330 Hz) commence après la vraie fin de A.
        assertEquals(1, player.currentMediaItemIndex); assertTrue(events.none { it.startsWith("erreur") })
        val left = x.size / 2 / 44_100.0; assertTrue("restait $left s", left > LENGTH_A - (plan.aLead + plan.lead) - 1.2)
    }

    /** Le mix est abandonné avant son début, loin du point : rien ne change. */
    @Test fun disarmedEarly() {
        start(coded = true); val plan = planned.second; assertFalse(playback { it.disarm() })
        player.play(); until { player.currentMediaItemIndex == 1 && player.currentPosition > 1000 }
        val x = out.samples(); assertTrue(x.size / 2 / 44_100.0 > LENGTH_A - plan.aLead + 6); assertEquals(MixSink.State.IDLE, renderers.sink.state)
        val joint = ((LENGTH_A - plan.aLead + 6) * 44_100).toInt(); assertTrue(rough(x, 0, joint - 60) < 100)
    }

    /** De combien d'échantillons la sortie s'écarte de l'instant [frame] du sinus, à partir de l'échantillon [i]. */
    private fun shift(x: ShortArray, i: Int, hz: Double, frame: Double, margin: Double): Double =
        (-400..400).map { it / 4.0 }.filter { d -> (0 until 300 step 7).all { abs(x[2 * (i + it)] - 9000 * sin(2 * PI * hz * (frame + d + it) / 44_100)) < margin + 80 } }
            .minByOrNull { d -> (0 until 300 step 7).sumOf { abs(x[2 * (i + it)] - 9000 * sin(2 * PI * hz * (frame + d + it) / 44_100)) } } ?: Double.NaN

    /** Échantillon de sortie où B entre : la phase du sinus de A dit exactement d'où la lecture est partie. */
    private fun entry(x: ShortArray, from: Double, coded: Boolean): Int {
        val first = first(x, from, coded)
        return kotlin.math.ceil((planned.second.aLead + planned.second.lead) * 44_100 - first).toInt()
    }

    /** Échantillon de A par lequel la sortie a commencé. */
    private fun first(x: ShortArray, from: Double, coded: Boolean): Int {
        val near = (from * 44_100).toInt()
        return (near - 1200..near + 1200).filter { f -> (!coded || f % 1152 == 0) && (0 until 300 step 7).all { abs(x[2 * it] - 9000 * sin(2 * PI * 150 * (f + it) / 44_100)) < 4 } }.minBy { abs(it - near) }
    }

    private fun rough(x: ShortArray, from: Int, to: Int): Int { var m = 0; for (i in maxOf(3, from) until minOf(to, x.size / 2)) m = maxOf(m, abs(x[2 * i] - 3 * x[2 * i - 2] + 3 * x[2 * i - 4] - x[2 * i - 6])); return m }

    /** Un WAV annoncé comme un format à décoder, par paquets de 1152 échantillons : passe par le décodeur (simulé, il recopie). */
    private class PackedWav : Extractor {
        private lateinit var track: TrackOutput; private lateinit var output: ExtractorOutput; private var rate = 0; private var size = 0L; private var at = 0L; private var ready = false
        override fun sniff(input: ExtractorInput) = true
        override fun init(output: ExtractorOutput) { this.output = output; track = output.track(0, C.TRACK_TYPE_AUDIO); output.endTracks() }
        override fun read(input: ExtractorInput, seekPosition: PositionHolder): Int {
            if (!ready) {
                val head = ByteArray(44); input.readFully(head, 0, 44); val b = ByteBuffer.wrap(head).order(ByteOrder.LITTLE_ENDIAN); rate = b.getInt(24); size = b.getInt(40).toLong(); ready = true
                track.format(Format.Builder().setSampleMimeType(MimeTypes.AUDIO_FLAC).setChannelCount(2).setSampleRate(rate).setMaxInputSize(PACK).build())
                output.seekMap(object : SeekMap {
                    override fun isSeekable() = true
                    override fun getDurationUs() = size / 4 * 1_000_000 / rate
                    override fun getSeekPoints(timeUs: Long): SeekMap.SeekPoints { val k = timeUs * rate / 1_000_000 * 4 / PACK; return SeekMap.SeekPoints(SeekPoint(k * PACK / 4 * 1_000_000 / rate, 44 + k * PACK)) }
                })
            }
            at = input.position - 44
            val n = minOf(PACK.toLong(), size - at).toInt(); if (n <= 0) return Extractor.RESULT_END_OF_INPUT
            val data = ByteArray(n); input.readFully(data, 0, n); track.sampleData(ParsableByteArray(data), n)
            track.sampleMetadata(at / 4 * 1_000_000 / rate, C.BUFFER_FLAG_KEY_FRAME, n, 0, null)
            return Extractor.RESULT_CONTINUE
        }
        override fun seek(position: Long, timeUs: Long) {}
        override fun release() {}
        private companion object { const val PACK = 1152 * 4 }
    }

    private companion object {
        const val LENGTH_A = 88.7
        fun wav(hz: Double, seconds: Double, rate: Int) = wavFile(rate, (seconds * rate).toInt()) { 9000 * sin(2 * PI * hz * it / rate) }
        val songA by lazy { wav(150.0, LENGTH_A, 44_100) }
        val songB by lazy { wav(210.0, 100.9, 44_100) }
        val songB48 by lazy { wav(210.0, 100.9, 48_000) }
        val songC by lazy { wav(330.0, 20.0, 44_100) }
    }
}
