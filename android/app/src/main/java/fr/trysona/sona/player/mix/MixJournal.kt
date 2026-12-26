package fr.trysona.sona.player.mix

import fr.trysona.sona.net.Api
import fr.trysona.sona.net.Prefs
import fr.trysona.sona.net.Track
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.serialization.Serializable
import kotlinx.serialization.builtins.ListSerializer
import kotlin.math.abs
import kotlin.math.roundToInt

/** Journal de mix : pour chaque enchaînement, la technique retenue, ses notes et ses raisons. Sert à comprendre un mix raté. */
object MixJournal {
    @Serializable data class Entry(val at: Long, val from: String, val to: String, val style: String, val outcome: String, val plan: MixPlan? = null) {
        /** « Échange de basses · 16 mesures · 28 s · tempo +1,2 % » */
        val summary: String get() = buildList {
            val p = plan
            add(p?.label?.ifEmpty { null } ?: outcome)
            if (p != null && p.mixes) {
                if (p.bars >= 1) add("${p.bars.roundToInt()} mesure${if (p.bars >= 1.5) "s" else ""}")
                if (p.length > 0) add("${p.length.roundToInt()} s")
                if (abs(p.tempo - 1) > 0.002) add("tempo %+.1f\u00A0%%".format((p.tempo - 1) * 100))
            }
        }.joinToString(" · ")

        val text: String get() = buildList {
            add("$from → $to"); add("$outcome · $style · $summary")
            plan?.let { p ->
                if (p.mixes) add("Note %.2f, entrée à %.1f s, début à %.1f s".format(p.score, p.aEntry, p.bStart))
                if (p.scores.isNotEmpty()) add(NAMES.joinToString(", ") { (k, n) -> "$n %.2f".format(p.scores[k] ?: 0.0) })
                addAll(p.reasons)
                if (p.others.isNotEmpty()) add("Autres : " + p.others.joinToString(", ") { "${it.technique} %.2f".format(it.score) })
            }
        }.joinToString("\n")
    }

    val NAMES = listOf("rhythm" to "Rythme", "harmony" to "Tonalité", "energy" to "Énergie", "phrase" to "Phrases", "length" to "Durée", "voice" to "Voix")
    private val serializer = ListSerializer(Entry.serializer())
    private val _entries = MutableStateFlow<List<Entry>?>(null)
    val entries: StateFlow<List<Entry>?> get() { load(); return _entries }

    private fun load(): List<Entry> = _entries.value ?: (runCatching { Api.json.decodeFromString(serializer, Prefs.getString("mix.journal", "[]")) }.getOrDefault(emptyList())).also { _entries.value = it }

    fun add(from: Track, to: Track, plan: MixPlan?, outcome: String) {
        val all = (listOf(Entry(System.currentTimeMillis(), "${from.title} · ${from.artist}", "${to.title} · ${to.artist}", when (plan?.style) { "soft" -> "doux"; "energetic" -> "énergique"; else -> "normal" }, outcome, plan)) + load()).take(50)
        _entries.value = all; Prefs.putString("mix.journal", Api.json.encodeToString(serializer, all))
    }

    fun clear() { _entries.value = emptyList(); Prefs.putString("mix.journal", "[]") }
    val text: String get() = load().joinToString("\n\n") { it.text }
}
