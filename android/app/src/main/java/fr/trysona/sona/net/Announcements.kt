package fr.trysona.sona.net

import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.doubleOrNull

/** Annonce publiée par le propriétaire de Sona (`GET /announcements`, la plus récente d'abord). */
@Serializable
data class Announcement(val id: Int, val title: String, val body: String = "", val style: String = "simple", val link: String = "")

/** Une rubrique du changelog et ses nouveautés. */
data class NewsSection(val title: String, val items: List<String>)

object News {
    private const val SEEN = "newsSeen"

    /** L'annonce à montrer : la plus récente (les numéros ne font que monter), si elle n'a pas été vue. */
    fun fresh(list: List<Announcement>, seen: Int): Announcement? = list.firstOrNull()?.takeIf { it.id > seen }

    /** Comme sur le site : une ligne sans puce ouvre une rubrique, les lignes « • … », « * … » ou « - … » la remplissent. */
    fun sections(body: String): List<NewsSection> {
        val out = mutableListOf<NewsSection>()
        body.lines().map { it.trim() }.filter { it.isNotEmpty() }.forEach { line ->
            val item = Regex("^[•*-]\\s+(.*)$").find(line)?.groupValues?.get(1)
            when {
                item == null -> out += NewsSection(line, emptyList())
                out.isEmpty() -> out += NewsSection("", listOf(item))
                else -> out[out.lastIndex] = out.last().let { it.copy(items = it.items + item) }
            }
        }
        return out
    }

    /** `{"prefs": {"news_seen": {"value": 3, …}}}` : la dernière annonce vue sur un autre appareil du compte. */
    fun seenIn(prefs: JsonObject): Int =
        (((prefs["prefs"] as? JsonObject)?.get("news_seen") as? JsonObject)?.get("value") as? JsonPrimitive)?.doubleOrNull?.toInt() ?: 0

    suspend fun next(): Announcement? {
        val elsewhere = runCatching { seenIn(Api.get<JsonObject>("/prefs")) }.getOrDefault(0)
        val seen = maxOf(elsewhere, Prefs.getString(SEEN, "0").toIntOrNull() ?: 0)
        return fresh(Api.get<List<Announcement>>("/announcements"), seen)
    }

    suspend fun markSeen(news: Announcement) {
        Prefs.putString(SEEN, news.id.toString())
        runCatching { Api.send("/prefs/news_seen", "PUT", body = """{"value":${news.id}}""") }
    }
}
