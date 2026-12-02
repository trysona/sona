package fr.trysona.sona.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import fr.trysona.sona.R
import fr.trysona.sona.net.Prefs
import fr.trysona.sona.net.Track
import fr.trysona.sona.player.PlayerManager

/** Thèmes de l'appli, comme `GtaTheme` et `ArchiveTheme` d'iOS : ils s'allument quand le titre en cours en relève. */
enum class ThemeMode { Normal, Gta, Archive }

object GtaVi {
    private val artistIds = setOf("deezer:237278551", "youtube:UCJ97ksybdciBBv7xsFSK6HA")
    private val marker = Regex("(?:\\bgtavi|grand theft auto vi)\\s*:", RegexOption.IGNORE_CASE)

    private fun words(text: String?) = (text ?: "").lowercase().map { if (it.isLetterOrDigit()) it else ' ' }.joinToString("").trim().replace(Regex("\\s+"), " ")
    private fun isName(name: String?) = words(name) == "grand theft auto vi"
    private fun hasMarker(text: String?) = !text.isNullOrEmpty() && marker.containsMatchIn(text)

    fun isTrack(t: Track?): Boolean = t != null && (
        isName(t.artist) || "${t.artistRouteSource}:${t.artistSourceId ?: ""}" in artistIds || hasMarker(t.album) || hasMarker(t.title) ||
            t.artists.orEmpty().any { isName(it.name) })
}

object Look {
    var gtaEnabled: Boolean
        get() = Prefs.getBool("themeGta", true)
        set(v) = Prefs.putBool("themeGta", v)
    var archiveEnabled: Boolean
        get() = Prefs.getBool("themeArchive", true)
        set(v) = Prefs.putBool("themeArchive", v)

    fun modeFor(track: Track?): ThemeMode = when {
        gtaEnabled && GtaVi.isTrack(track) -> ThemeMode.Gta
        archiveEnabled && !track?.persona.isNullOrBlank() -> ThemeMode.Archive
        else -> ThemeMode.Normal
    }
}

val LocalThemeMode = compositionLocalOf { ThemeMode.Normal }

object GtaColor {
    val night = Color(0xFF0D0220); val pink = Color(0xFFFF4FA3); val violet = Color(0xFFA45BFF); val cyan = Color(0xFF25E8FF)
}
object ArchiveColor { val canvas = Color(0xFF0B0B0E); val gold = Color(0xFFC8B890); val text = Color(0xFFD8D8D8) }

val PricedownFamily = FontFamily(Font(R.font.pricedown))

@Composable
fun currentThemeMode(): ThemeMode {
    val s by PlayerManager.state.collectAsState()
    return remember(s.current?.id) { Look.modeFor(s.current) }
}

fun ThemeMode.accent(): Color = when (this) { ThemeMode.Gta -> GtaColor.pink; ThemeMode.Archive -> ArchiveColor.gold; else -> Color.White }
