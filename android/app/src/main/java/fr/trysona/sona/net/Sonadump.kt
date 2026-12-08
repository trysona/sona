package fr.trysona.sona.net

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import java.util.TimeZone

/** `/stats/sonadump` : le récap de l'année est-il consultable ? */
@Serializable
data class SonadumpInfo(val available: Boolean = false, val name: String = "Sonadump26", val year: Int = 2026, val offset: Int = 0)

/** Bloc `sonadump` du récap de l'année (serveur : `app/services/sonadump.py`). */
@Serializable
data class Sonadump(
    val name: String = "Sonadump26", val year: Int = 2026,
    @SerialName("minutes_ladder") val minutesLadder: List<Step> = emptyList(),
    @SerialName("minutes_per_day") val minutesPerDay: Int = 0,
    @SerialName("listeners_percentile") val listenersPercentile: Int? = null,
    @SerialName("daily_minutes") val dailyMinutes: List<DayMinutes> = emptyList(),
    val streak: Streak = Streak(),
    @SerialName("hour_histogram") val hourHistogram: List<Int> = emptyList(),
    @SerialName("top_hour") val topHour: Int? = null,
    @SerialName("longest_session") val longestSession: Session? = null,
    @SerialName("discovered_count") val discoveredCount: Int = 0,
    val pioneer: Pioneer? = null,
    @SerialName("pioneer_percentile") val pioneerPercentile: Int? = null,
    @SerialName("monthly_tracks") val monthlyTracks: List<MonthTrack> = emptyList(),
    val sonotype: Sonotype? = null,
    val sosie: Twin? = null,
    @SerialName("sosie_status") val sosieStatus: String = "unavailable",
    @SerialName("sosie_message") val sosieMessage: String? = null,
) {
    @Serializable data class Step(val minutes: Int = 0, val phrase: String = "", val intensity: Double = 0.0)
    @Serializable data class DayMinutes(val date: String = "", val minutes: Int = 0)
    @Serializable data class Streak(val days: Int = 0, val start: String? = null, val end: String? = null)
    @Serializable data class Session(val minutes: Int = 0, val date: String = "")
    @Serializable data class Pioneer(val artist: String = "", @SerialName("listeners_now") val listenersNow: Int = 0)
    @Serializable data class MonthTrack(val month: Int = 1, val title: String = "", val artist: String = "")
    @Serializable data class Sonotype(val name: String = "", val description: String = "", val tags: List<String> = emptyList())
    @Serializable data class Twin(
        val percent: Int = 0,
        @SerialName("shared_artists") val sharedArtists: List<String> = emptyList(),
        val country: String? = null, val area: String? = null,
        @SerialName("can_say_hello") val canSayHello: Boolean = false,
        val state: String = "",
        @SerialName("display_name") val displayName: String? = null,
    )
}

/** Les écrans de la story ; [rank] : le titre de la bande-son (0 = ton n° 1). Même règle que `web/sonadump.js`. */
enum class SdScreen(val rank: Int) {
    Intro(2), Minutes(2), Artist(1), Tracks(0), Hour(3), Streak(4), Pioneer(1), Discoveries(1), Sosie(4), Sonotype(1), Months(3), Friends(2), Share(0)
}

/** Les écrans dans l'ordre ; ceux sans données sont sautés. */
fun sdScreens(recap: Recap, sd: Sonadump): List<SdScreen> = buildList {
    add(SdScreen.Intro); add(SdScreen.Minutes)
    if (recap.topArtists.isNotEmpty()) add(SdScreen.Artist)
    if (recap.topTracks.isNotEmpty()) add(SdScreen.Tracks)
    if (sd.topHour != null) add(SdScreen.Hour)
    if (sd.streak.days >= 3) add(SdScreen.Streak)
    if (sd.pioneer != null) add(SdScreen.Pioneer) else if (sd.discoveredCount > 0) add(SdScreen.Discoveries)
    if (sd.sosieStatus != "unavailable") add(SdScreen.Sosie)
    if (sd.sonotype != null) add(SdScreen.Sonotype)
    if (sd.monthlyTracks.isNotEmpty()) add(SdScreen.Months)
    if (recap.friendsRank != null) add(SdScreen.Friends)
    add(SdScreen.Share)
}

data class SdClip(val title: String, val artist: String, val source: String, val sourceId: String)

/** Bande-son : le favori puis les tops, sans doublon, six au plus. */
fun sdClips(recap: Recap): List<SdClip> =
    (listOfNotNull(recap.favouriteTrack?.let { SdClip(it.title, it.artist, it.source, it.sourceId) }) +
        recap.topTracks.map { SdClip(it.name, it.subtitle ?: "", it.source ?: "", it.sourceId ?: "") })
        .filter { it.title.isNotEmpty() && it.artist.isNotEmpty() }
        .distinctBy { "${it.title}\n${it.artist}".lowercase() }
        .take(6)

fun sdClip(clips: List<SdClip>, screen: SdScreen, topArtist: String): SdClip? {
    if (clips.isEmpty()) return null
    if (screen == SdScreen.Artist && topArtist.isNotEmpty()) clips.firstOrNull { it.artist.contains(topArtist, ignoreCase = true) }?.let { return it }
    return clips[screen.rank % clips.size]
}

suspend fun SonaApi.sonadumpInfo(): SonadumpInfo = Api.get("/stats/sonadump", mapOf("tz" to TimeZone.getDefault().id))

@Serializable private data class PreviewAnswer(val url: String? = null)

/** Extrait officiel de 30 s, ou `null`. */
suspend fun SonaApi.preview(clip: SdClip): String? = Api.json.decodeFromString<PreviewAnswer>(
    Api.send("/stats/preview", query = mapOf("title" to clip.title, "artist" to clip.artist, "source" to clip.source, "source_id" to clip.sourceId)),
).url

@Serializable private data class HelloAnswer(val state: String = "")

suspend fun SonaApi.sosieHello(): String = Api.json.decodeFromString<HelloAnswer>(Api.send("/stats/sosie/hello", "POST")).state

suspend fun SonaApi.updateSosie(enabled: Boolean? = null, showLocation: Boolean? = null): UserSettings =
    Api.json.decodeFromString(Api.send("/settings", "PUT", body = buildJsonObject {
        enabled?.let { put("sosie_enabled", it) }
        showLocation?.let { put("sosie_show_location", it) }
    }.toString()))
