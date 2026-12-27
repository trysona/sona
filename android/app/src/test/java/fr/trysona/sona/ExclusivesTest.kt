package fr.trysona.sona

import fr.trysona.sona.net.Album
import fr.trysona.sona.net.ExclusiveGroups
import fr.trysona.sona.net.Track
import fr.trysona.sona.net.TrackArtist
import fr.trysona.sona.player.Ahead
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ExclusivesTest {
    private fun track(id: String, artist: String, title: String = id, artistId: String? = null, artistSource: String? = null, persona: String? = null, album: String? = null) =
        Track("exclusive", id, title, artist, album = album, artistSourceId = artistId, artistSource = artistSource, persona = persona)

    @Test fun invitesAffichesUneSeuleFois() {
        val t = Track("deezer", "1", "Urus", "Favé", artists = listOf(TrackArtist("FAVE"), TrackArtist("RnBoi"), TrackArtist("Gazo")))
        assertEquals("Favé (feat. RnBoi, Gazo)", t.artistLine)
        // Les invités vont à côté de l'artiste, jamais dans le titre.
        val written = t.copy(title = "Urus (feat. RnBoi & Gazo)")
        assertEquals("Urus" to "Favé (feat. RnBoi, Gazo)", written.shownTitle to written.artistLine)
        assertEquals("Favé", t.copy(artists = null).artistLine)
        // « Naps » n'est pas « Napson » : seul un nom entier compte.
        assertEquals("Napson (feat. Naps)", t.copy(artist = "Napson", artists = listOf(TrackArtist("Naps"))).artistLine)
    }

    @Test fun albumEnMeilleurResultat() {
        val albums = listOf(Album("deezer", "9", "LA MELO EST GANGX", "Gazo & Tiakola"))
        val best = { q: String, title: String -> fr.trysona.sona.ui.bestAlbum(q, albums, Track("deezer", "1", title, "Tiakola"))?.title }
        assertEquals("LA MELO EST GANGX", best("la melo est", "Mode AV"))
        assertEquals(null, best("la melo est", "La mélo est là"))
        assertEquals(null, best("mode av", "Mode AV"))
    }

    @Test fun titreEnCommun() {
        val t = Track("deezer", "1", "SOBAD", "Gazo", artists = listOf(TrackArtist("Gazo", role = "main"), TrackArtist("Tiakola", role = "main")))
        assertEquals("Gazo & Tiakola", t.artistLine)
        assertEquals("Gazo & Tiakola (feat. Naps)", t.copy(artists = t.artists!! + TrackArtist("Naps", role = "featured")).artistLine)
        assertEquals("Gazo, Damso & Ninho", t.copy(artists = listOf(TrackArtist("Damso", role = "main"), TrackArtist("Ninho", role = "main"))).artistLine)
    }

    @Test fun unGroupeParArtiste() {
        val list = listOf(
            track("1", "Zecki", artistId = "77"), track("2", "Ademo", artistId = "5"), track("3", "N.O.S, Ademo", artistId = "6"),
            track("4", "Femtogo", artistId = "9", artistSource = "deezer", persona = "Femtogo"), track("5", "Autre", artistId = "9", artistSource = "deezer", persona = "Autre"),
        )
        val groups = ExclusiveGroups.of(list)
        assertEquals(listOf("FEMTO", "PNL", "Zecki"), groups.map { it.label })
        assertTrue(groups[0].archive && groups[0].hasCatalogPage)
        assertFalse(groups[1].hasCatalogPage)
        assertFalse(groups[2].hasCatalogPage)
        // La page de N.O.S mène au groupe PNL, où ses titres sont rangés.
        assertEquals("pnl", ExclusiveGroups.find(list, "exclusive:6")?.key)
        assertEquals(null, ExclusiveGroups.find(list, "exclusive:inconnu"))
    }

    @Test fun sortiesDansLOrdreDesTitres() {
        val g = ExclusiveGroups.of(listOf(track("1", "Zecki", album = "B"), track("2", "Zecki", album = "A"), track("3", "Zecki", album = "A"), track("4", "Zecki"))).single()
        assertEquals(listOf("A" to 2, "B" to 1), g.releases.map { it.title to it.tracks.size })
    }

    @Test fun rechercheParDebutDeMot() {
        val list = listOf(track("1", "Zecki", "Été noir"), track("2", "Strano", "Nuit"))
        assertEquals(listOf("1"), ExclusiveGroups.search(list, "zec ete").map { it.sourceId })
        assertEquals(emptyList<Track>(), ExclusiveGroups.search(list, "cki"))
        assertEquals(emptyList<Track>(), ExclusiveGroups.search(list, "  "))
    }

    @Test fun titresAnnoncesUneFoisCinqAuPlus() {
        val list = (1..8).map { Track("deezer", "a$it") } + Track("upload", "u") + Track("deezer", "futur", released = false)
        assertEquals(5, Ahead.pick(list, "best", 1_000_000L).size)
        assertEquals(listOf("a6", "a7", "a8"), Ahead.pick(list, "best", 1_000_001L).map { it.sourceId })
        assertEquals(0, Ahead.pick(list, "best", 1_000_002L).size)
        // Vingt minutes plus tard, l'adresse a pu périmer : on redemande.
        assertEquals(5, Ahead.pick(list, "best", 1_000_002L + 20 * 60_000L).size)
    }
}
