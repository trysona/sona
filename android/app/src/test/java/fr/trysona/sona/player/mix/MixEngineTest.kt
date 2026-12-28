package fr.trysona.sona.player.mix

import android.app.Application
import android.content.Context
import android.net.Uri
import androidx.media3.common.MediaItem
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.FileDataSource
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.test.utils.FakeClock
import androidx.test.core.app.ApplicationProvider
import fr.trysona.sona.net.Prefs
import fr.trysona.sona.net.Track
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import java.io.File
import java.time.Duration
import kotlin.math.PI
import kotlin.math.exp
import kotlin.math.sin

/** La chaîne entière comme dans l'appli : analyse des deux fichiers, calage à l'oreille, plan, rendu, mix, journal. */
@UnstableApi
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], application = Application::class)
class MixEngineTest {
    private val context: Context get() = ApplicationProvider.getApplicationContext()
    private val clock = FakeClock(false)
    private lateinit var out: Speaker
    private lateinit var player: ExoPlayer
    private val a = Track(source = "test", sourceId = "a", title = "A", artist = "Un")
    private val b = Track(source = "test", sourceId = "b", title = "B", artist = "Deux")
    private var allowed = true

    @Before fun open() {
        needCore()
        Prefs.init(context); Prefs.baseUrl = "http://127.0.0.1:1"; Prefs.putBool("mix.on", true); MixJournal.clear()
        out = Speaker(context, clock)
        player = ExoPlayer.Builder(context, MixEngine.renderers(context, out)).setClock(clock)
            .setMediaSourceFactory(DefaultMediaSourceFactory(SoundSource.Factory(FileDataSource.Factory()))).build()
        MixEngine.attach(player)
        player.addListener(object : Player.Listener {
            override fun onPositionDiscontinuity(old: Player.PositionInfo, new: Player.PositionInfo, reason: Int) { if (reason == Player.DISCONTINUITY_REASON_SEEK) MixEngine.sought() }
        })
        player.setMediaItems(listOf(MediaItem.fromUri(Uri.fromFile(songA)), MediaItem.fromUri(Uri.fromFile(songB))))
        player.seekTo(0, 14_000); player.prepare(); player.play()
    }

    @After fun close() { if (::player.isInitialized) { MixEngine.reset(); player.release() } }

    /** Le temps avance bien plus vite que le vrai (moins pendant l'analyse, qui prend un vrai temps), pareil pour le lecteur et pour l'interface. */
    private fun until(seconds: Int = 150, test: () -> Boolean) {
        repeat(seconds * 33) {
            if (test()) return
            clock.advanceTime(30); shadowOf(android.os.Looper.getMainLooper()).idleFor(Duration.ofMillis(30)); Thread.sleep(if (MixEngine.ready) 1 else 4)
            if (it % 10 == 0) tick()
        }
        throw AssertionError("bloqué : titre ${player.currentMediaItemIndex} à ${player.currentPosition} ms, ${out.describe()}, journal :\n${MixJournal.text}")
    }

    /** Bien entré dans le second titre, et le journal écrit (au battement qui suit l'entrée, où le lecteur peut déjà être loin). */
    private fun inSecond() = player.currentMediaItemIndex == 1 && player.currentPosition > 12_000 && !MixJournal.entries.value.isNullOrEmpty()

    private fun tick() {
        val i = player.currentMediaItemIndex; val here = MixEngine.uid(player, i); val there = MixEngine.uid(player, i + 1)
        val scene = if (allowed && i == 0 && here != null && there != null) MixEngine.Scene(MixEngine.Side(a, here, Uri.fromFile(songA)), MixEngine.Side(b, there, Uri.fromFile(songB)), false) else null
        MixEngine.tick(scene, here)
    }

    @Test fun wholeChain() {
        var shown = false
        until { shown = shown || MixEngine.playing.value != null; player.currentMediaItemIndex == 1 && player.currentPosition > 26_000 && MixEngine.playing.value == null }
        assertTrue("indicateur resté allumé", player.currentPosition < 45_000)  // le mix peut durer trente secondes
        val entry = MixJournal.entries.value!!.first()
        assertEquals(MixJournal.text, "Joué", entry.outcome)
        val plan = entry.plan!!
        assertTrue(entry.text, plan.beatMatched && plan.length > 8)
        assertTrue(shown); assertEquals(null, MixEngine.playing.value)
        assertEquals(1, out.starts); assertEquals(1, out.configured)
        assertTrue(entry.summary, "·" in entry.summary)
    }

    /** Karaoké, répétition ou minuteur demandés quand tout est prêt : le titre va au bout. */
    @Test fun calledOff() {
        until { MixEngine.ready }
        allowed = false
        until { player.currentMediaItemIndex == 1 }
        assertFalse(MixJournal.entries.value!!.any { it.outcome == "Joué" })
        assertEquals(null, MixEngine.playing.value)
    }

    /** En pause au moment où l'on renonce, tout près du mix : la fin du titre est quand même jouée. */
    @Test fun calledOffWhilePaused() {
        until { MixEngine.playing.value != null || sinkState == MixSink.State.GLIDING }
        player.pause(); allowed = false; tick(); val at = player.currentPosition
        repeat(20) { clock.advanceTime(30); shadowOf(android.os.Looper.getMainLooper()).idleFor(Duration.ofMillis(30)); Thread.sleep(3) }
        player.play(); val mark = 80_000 - at
        until { player.currentMediaItemIndex == 1 && player.currentPosition > 1000 }
        val heard = out.samples().size / 2 / 44.1 - player.currentPosition
        assertTrue("restait $mark ms, entendu $heard ms", heard > mark - 700)
    }

    private val sinkState get() = MixEngine.outputState

    /** On recule après la préparation : un nouveau plan est prêt à temps. */
    @Test fun seekThenMix() {
        until { MixEngine.ready }
        player.seekTo(10_000)
        until { inSecond() }
        assertEquals(MixJournal.text, "Joué", MixJournal.entries.value!!.first().outcome)
    }

    /** AutoMix coupé puis rallumé en route : le son passe droit, puis de nouveau par le mélangeur. */
    @Test fun offAndOn() {
        until { player.currentPosition > 17_000 }
        MixEngine.setOn(false); until { player.currentPosition > 19_000 && player.isPlaying }
        assertEquals(0, MixEngine.outputRate)
        MixEngine.setOn(true); until { player.currentPosition > 21_000 && player.isPlaying }
        assertEquals(44_100, MixEngine.outputRate)
        until { inSecond() }
        assertEquals(MixJournal.text, "Joué", MixJournal.entries.value!!.first().outcome)
    }

    /** Quelqu'un d'impatient : sauts, pauses, titres changés et AutoMix coupé à n'importe quel moment de la préparation. Puis un mix normal. */
    @Test fun impatient() {
        val random = java.util.Random(7)
        repeat(70) {
            val before = clock.elapsedRealtime(); val rest = random.nextInt(4_000)
            until { clock.elapsedRealtime() - before > rest }
            when (random.nextInt(8)) {
                0, 1, 2 -> player.seekTo(player.currentMediaItemIndex, random.nextInt(75_000).toLong())
                3 -> player.seekToNext()
                4 -> player.seekTo(0, 60_000)
                5 -> if (player.isPlaying) player.pause() else player.play()
                6 -> MixEngine.setOn(!MixEngine.on.value)
                7 -> { allowed = !allowed; tick() }
            }
            if (player.playbackState == Player.STATE_ENDED) player.seekTo(0, 5_000)
            assertEquals(null, player.playerError)
        }
        allowed = true; MixEngine.setOn(true); player.play(); player.seekTo(0, 20_000)
        until { inSecond() }
        assertEquals(MixJournal.text, "Joué", MixJournal.entries.value!!.first().outcome)
        assertEquals(null, player.playerError)
    }

    private companion object {
        /** Un morceau simple : grosse caisse, charleston, basse et accords par phrases de huit mesures. */
        fun song(bpm: Double, root: Double, seconds: Double, seed: Int): File {
            val r = 44_100; val n = (seconds * r).toInt(); val x = FloatArray(n); val beat = 60 / bpm; val random = java.util.Random(seed.toLong())
            for (i in 0 until n) {
                val t = i / r.toDouble(); val k = (t / beat).toInt(); val p = t - k * beat; val bar = k / 4; val h = (t % (beat / 2))
                val chord = doubleArrayOf(1.0, 0.8, 0.667, 0.89)[bar % 4] * root; val full = bar / 8 % 3 != 0
                var v = 0.75 * exp(-p * 18) * sin(2 * PI * (45 * p + 6 * (1 - exp(-p * 40))))
                if (k % 4 == 1 || k % 4 == 3) v += 0.2 * exp(-p * 25) * random.nextGaussian()
                if (full) v += 0.06 * exp(-h * 60) * random.nextGaussian()
                v += 0.16 * sin(2 * PI * chord / 2 * t) + (if (full) 0.05 else 0.025) * (sin(2 * PI * chord * 2 * t) + sin(2 * PI * chord * 2.52 * t) + sin(2 * PI * chord * 3 * t))
                x[i] = (0.6 * v * minOf(1.0, (seconds - t) / 0.5)).toFloat()
            }
            return wavFile(r, n) { x[it].coerceIn(-1f, 1f) * 32767.0 }
        }
        val songA by lazy { song(120.0, 110.0, 80.0, 1) }
        val songB by lazy { song(122.0, 110.0, 80.0, 2) }
    }
}
