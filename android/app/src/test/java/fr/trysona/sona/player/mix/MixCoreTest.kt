package fr.trysona.sona.player.mix

import fr.trysona.sona.net.Lyrics
import fr.trysona.sona.net.LyricsLine
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/** Mêmes vecteurs que les tests C++ et Swift : les deux applis prennent exactement les mêmes décisions. */
class MixCoreTest {
    @Serializable private data class Pair(val name: String, val a: String, val b: String, val request: String)

    private val json = Json { ignoreUnknownKeys = true; encodeDefaults = true }
    private val folder = File(System.getProperty("sona.automix.vectors") ?: "../../automix/tests/vectors")
    private fun bytes(name: String) = File(folder, "$name.json").readBytes()

    @Test fun albumOrder() {
        fun t(n: Int?, disc: Int? = null, album: String = "x") = fr.trysona.sona.net.Track(source = "s", sourceId = "$n", album = album, albumSourceId = album, trackNumber = n, discNumber = disc)
        fun check(expected: Boolean, a: fr.trysona.sona.net.Track, b: fr.trysona.sona.net.Track, shuffled: Boolean = false, list: String? = "X ") = org.junit.Assert.assertEquals(expected, fr.trysona.sona.player.PlayerManager.inAlbumOrder(a, b, shuffled, list))
        check(true, t(3), t(4)); check(false, t(4), t(3)); check(false, t(3), t(5)); check(true, t(12, 1), t(1, 2)); check(false, t(12, 1), t(13, 2))
        check(true, t(null), t(null)); check(false, t(null), t(null), shuffled = true); check(false, t(3), t(4, album = "y"))
        check(false, t(3), t(4), list = "Ma playlist"); check(false, t(3), t(4), list = null); check(false, t(3), t(4), shuffled = true)
    }

    @Test fun decisions() {
        needCore()
        val pairs = json.decodeFromString<List<Pair>>(bytes("pairs").decodeToString())
        assertTrue(pairs.size >= 30)
        for (p in pairs) {
            // La demande passe par nos propres classes, comme dans l'appli.
            val request = json.decodeFromString<MixRequest>(bytes(p.request).decodeToString())
            val plan = MixCore.plan(bytes(p.a), bytes(p.b), json.encodeToString(MixRequest.serializer(), request).encodeToByteArray())
            assertNotEquals(p.name, 0L, plan)
            assertEquals(p.name, json.decodeFromString<MixPlan>(bytes("${p.name}.plan").decodeToString()), json.decodeFromString<MixPlan>(MixCore.planJson(plan)!!.decodeToString()))
            MixCore.planFree(plan)
        }
    }

    @Test fun unreadable() {
        needCore()
        assertEquals(0L, MixCore.plan("{".toByteArray(), "{}".toByteArray(), "{}".toByteArray()))
        assertEquals(0L, MixCore.voiceLoad(ByteArray(10)))
    }

    @Test fun lyrics() {
        val l = Lyrics(synced = true, lines = listOf(LyricsLine(1.0, " Salut toi ", end = 3.0), LyricsLine(8.0, "♪"), LyricsLine(null, "x"), LyricsLine(12.0, "fin", end = 12.5)))
        assertEquals(listOf(MixLine(1.0, 9), MixLine(3.0, 0), MixLine(8.0, 0), MixLine(12.0, 3), MixLine(12.5, 0)), MixStudio.lines(l))
    }

    @Test fun spans() {
        fun join(vararg s: LongRange) = s.fold(emptyList<LongRange>()) { all, x -> SoundStore.join(all, x) }
        assertEquals(listOf(0L..9L), join(0L..4L, 5L..9L))
        assertEquals(listOf(0L..4L, 6L..9L), join(6L..9L, 0L..4L))
        assertEquals(listOf(0L..9L), join(6L..9L, 0L..4L, 5L..5L))
        assertEquals(listOf(0L..20L), join(0L..3L, 8L..9L, 15L..20L, 2L..16L))
        assertEquals(listOf(2L..7L), join(2L..7L, 3L..4L))
    }

    @Test fun store() {
        val dir = File.createTempFile("sona", "").let { it.delete(); File(it.path).apply { mkdirs() } }
        val file = File(dir, "a.son")
        val e = SoundStore.Entry(file)
        val data = ByteArray(100) { it.toByte() }
        // Fin d'abord, puis le début : comme un fichier dont l'en-tête est à la fin.
        e.begin(100, "v1"); e.write(60, data, 60, 40); assertEquals(null, e.whole()); assertEquals(0L to 60L, e.gap())
        e.write(0, data, 0, 60); assertEquals(null, e.gap()); assertTrue(e.whole()!!.readBytes().contentEquals(data))
        // Le serveur sert un autre fichier : on repart de rien.
        val f = SoundStore.Entry(File(dir, "b.son"))
        f.begin(100, null); f.write(0, data, 0, 50); f.begin(80, null); f.write(50, data, 50, 30); assertEquals(null, f.whole()); assertEquals(0L to 50L, f.gap())
        // Taille annoncée seulement à la fin.
        val g = SoundStore.Entry(File(dir, "c.son"))
        g.begin(-1, null); g.write(0, data, 0, 100); assertEquals(null, g.whole()); g.end(100); assertTrue(g.whole() != null)
        dir.deleteRecursively()
    }
}
