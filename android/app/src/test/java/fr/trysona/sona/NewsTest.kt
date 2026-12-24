package fr.trysona.sona

import fr.trysona.sona.net.Announcement
import fr.trysona.sona.net.Api
import fr.trysona.sona.net.News
import fr.trysona.sona.net.NewsSection
import kotlinx.serialization.json.jsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class NewsTest {
    @Test fun laPlusRecenteUneSeuleFois() {
        // La réponse du serveur, champs en plus compris.
        val list = Api.json.decodeFromString<List<Announcement>>(
            """[{"title":"B","body":"","style":"simple","link":"#/stats","id":4,"created_at":"x"},{"title":"A","body":"","style":"simple","link":"","id":3,"created_at":"x"}]""",
        )
        assertEquals("B", News.fresh(list, 3)?.title)
        assertNull(News.fresh(list, 4))
        assertNull(News.fresh(emptyList(), 0))
    }

    @Test fun rubriquesDuChangelog() {
        assertEquals(
            listOf(NewsSection("Clips", listOf("Mode carte", "Plus de bandes")), NewsSection("Son", listOf("Mieux"))),
            News.sections("Clips\n• Mode carte\n- Plus de bandes\n\nSon\n* Mieux"),
        )
        assertEquals(listOf(NewsSection("", listOf("Seule"))), News.sections("• Seule"))
    }

    @Test fun annonceVueSurUnAutreAppareil() {
        fun seen(json: String) = News.seenIn(Api.json.parseToJsonElement(json).jsonObject)
        assertEquals(7, seen("""{"prefs":{"news_seen":{"value":7,"updated_at":1}}}"""))
        assertEquals(0, seen("""{"prefs":{}}"""))
        assertEquals(0, seen("""{"prefs":{"news_seen":{"value":null,"updated_at":1}}}"""))
    }
}
