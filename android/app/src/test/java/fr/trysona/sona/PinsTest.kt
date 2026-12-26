package fr.trysona.sona

import fr.trysona.sona.net.Api
import fr.trysona.sona.player.Pin
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class PinsTest {
    @Test fun lesEpinglesDesAutresAppareils() {
        // Web, iPhone récent, iPhone ancien (sans adresse), et une page qu'Android n'ouvre pas.
        val list = Api.json.decodeFromString<List<Pin>>(
            """[{"kind":"album","source":"deezer","id":"9","title":"A","cover":null,"round":false,"href":"#/album/deezer/9"},
                {"kind":"playlist","source":"user","id":"4","title":"B","subtitle":"12 titres","round":false,"href":"#/playlist/4"},
                {"kind":"artist","source":"deezer","id":"77","title":"C"},
                {"kind":"other","source":"","id":"#/dplaylist/deezer/12","title":"D","href":"#/dplaylist/deezer/12"},
                {"kind":"other","source":"","id":"#/xrelease/a/b","title":"E","href":"#/xrelease/a/b"}]""",
        )
        assertEquals(listOf(listOf("album", "deezer", "9"), listOf("playlist", "4"), listOf("artist", "deezer", "77"), listOf("dplaylist", "deezer", "12"), emptyList()), list.map { it.place })
        assertTrue(list[2].isArtist)
        // Renvoyés intacts, même celui qu'on n'affiche pas.
        assertEquals(list, Api.json.decodeFromString<List<Pin>>(Api.json.encodeToString(list)))
    }

    @Test fun memeAdresseQueLeWeb() {
        assertEquals("#/album/deezer/9", Pin.album("deezer", "9", "A", "", null).key)
        assertEquals("#/dplaylist/deezer/12", Pin.playlist("deezer", "12", "D", null).key)
        assertEquals("#/playlist/4", Pin.mine(4, "B", null).key)
        assertEquals("#/artist/deezer/77", Pin.artist("deezer", "77", "C", null).key)
    }
}
