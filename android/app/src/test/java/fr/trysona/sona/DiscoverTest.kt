package fr.trysona.sona

import fr.trysona.sona.net.Album
import fr.trysona.sona.net.Api
import fr.trysona.sona.net.ClipsHome
import fr.trysona.sona.net.ConnectQueue
import fr.trysona.sona.net.FeatSplit
import fr.trysona.sona.net.Track
import fr.trysona.sona.net.TrackArtist
import fr.trysona.sona.player.DiscoverCatalog
import fr.trysona.sona.player.albums
import fr.trysona.sona.player.artistsOf
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test

class DiscoverTest {
    @Test fun invitesHorsDuTitre() {
        assertEquals("Casanova" to "Gazo", FeatSplit.split("Casanova (feat. Gazo)"))
        assertEquals("Casanova (Remix)" to "Gazo", FeatSplit.split("Casanova (Remix) [ft Gazo]"))
        assertEquals("Casanova" to "Gazo, SDM", FeatSplit.split("Casanova ft. Gazo, SDM"))
        // « Ft » au milieu d'un mot ou un titre qui n'est que ça : on n'y touche pas.
        assertEquals("Left Alone" to null, FeatSplit.split("Left Alone"))
        assertEquals("(feat. Gazo)", Track("deezer", "1", "(feat. Gazo)", "Soolking").shownTitle)
        assertEquals(listOf("Niska", "Gazo", "SDM"), FeatSplit.names("Niska, Gazo & SDM"))
    }

    @Test fun invitesSansLaFiche() {
        val t = Track("deezer", "1", "Casanova (feat. Gazo & SDM)", "Soolking")
        assertEquals("Soolking (feat. Gazo, SDM)", t.artistLine)
        // Déjà compté parmi les artistes de la fiche : une seule fois, et comme invité.
        assertEquals("Soolking (feat. Gazo, SDM)", t.copy(artists = listOf(TrackArtist("Soolking", role = "main"), TrackArtist("GAZO", role = "main"))).artistLine.replace("GAZO", "Gazo"))
        val a = Album("deezer", "2", "Casanova (feat. Gazo)", "Soolking")
        assertEquals("Casanova" to "Soolking (feat. Gazo)", a.shownTitle to a.artistLine)
        assertEquals("Soolking", a.copy(title = "Vintage").artistLine)
    }

    @Test fun catalogue() {
        val stations = DiscoverCatalog.moods + DiscoverCatalog.genres.map { it.station } + DiscoverCatalog.mine + DiscoverCatalog.discovery
        assertEquals(stations.size, stations.map { it.id }.toSet().size)
        assertEquals(DiscoverCatalog.genres.size, DiscoverCatalog.genres.map { it.id }.toSet().size)
        listOf("rapfr", "sport", "fete").forEach { assertNotNull(it, DiscoverCatalog.genre(it)) }
        (DiscoverCatalog.charts.map { it.selection } + DiscoverCatalog.genres.flatMap { it.selections } + DiscoverCatalog.friday + DiscoverCatalog.topFrance + DiscoverCatalog.actuRap)
            .forEach { assertTrue(it.title, DiscoverCatalog.isSelection(it.id) && it.id.toLongOrNull() != null) }
        listOf("3272614282", "1189520191").forEach { assertTrue(it, DiscoverCatalog.isSelection(it)) }
        assertTrue((0..23).all { DiscoverCatalog.mood(it) in DiscoverCatalog.moods })
        assertTrue((stations.map { it.hexes } + DiscoverCatalog.genres.map { it.hexes } + DiscoverCatalog.charts.map { it.hexes }).all { it.size >= 3 })
    }

    @Test fun albumsDUneListeDeTitres() {
        fun t(id: String, album: String?, artist: String) = Track("deezer", id, "T$id", artist, album = "A$album", artistSourceId = artist, albumSourceId = album)
        val list = listOf(t("1", "10", "A"), t("2", "10", "A"), t("3", "11", "A"), t("4", "12", "B"), t("5", null, "C"))
        assertEquals(listOf("10", "11", "12"), list.albums().map { it.sourceId })
        assertEquals(listOf("10", "12"), list.albums(onePerArtist = true).map { it.sourceId })
        assertEquals(listOf("11", "12"), list.albums(without = setOf("deezer:10")).map { it.sourceId })
        assertEquals(listOf("A", "B", "C"), artistsOf(list).map { it.name })
    }

    /** Les réponses telles que le serveur les écrit (`clips.py`, `connect.py`). */
    @Test fun reponsesDuServeur() {
        val home = Api.json.decodeFromString<ClipsHome>("""{"sections":[{"id":"yours","title":"Tes titres en clip","items":[{"track":{"source":"deezer","source_id":"1","title":"A","artist":"B"},"video_id":"v"}]}],"pending":3}""")
        assertEquals("deezer:1", home.sections.single().items.single().track.id)
        val queue = Api.json.decodeFromString<ConnectQueue>("""{"index":1,"name":null,"queue":[{"source":"deezer","source_id":"1"},{"source":"deezer","source_id":"2"}]}""")
        assertEquals("2", queue.queue[queue.index].sourceId)
    }
}
