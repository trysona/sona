package fr.sona.tv

import kotlin.math.floor
import kotlin.math.max
import kotlin.math.min

/*
 * Le minutage des paroles, mot par mot. Quand la source donne le temps de chaque mot, on le suit ; sinon on le
 * répartit sur la ligne selon la longueur des mots. Même calcul que le site (`timedWords` dans web/app.js).
 */

/** Un mot chanté : sa place dans le texte affiché et le moment où il est chanté (ms). */
data class SungWord(val from: Int, val to: Int, val start: Long, val end: Long)

data class SungPart(val text: String, val words: List<SungWord>)

/** Une ligne à l'écran ; `back` : les chœurs entre parenthèses. Sans texte, c'est un passage sans chant. */
data class SungLine(val start: Long, val end: Long, val main: SungPart, val back: SungPart? = null) {
    val interlude: Boolean get() = main.text.isEmpty()
}

/** À partir de ce silence, des points montrent que la chanson continue. */
private const val INTERLUDE_MS = 5_500L

private class Raw(val start: Double, val end: Double, var text: String, var back: Boolean = false)

fun sungLines(lyrics: LyricsOut): List<SungLine> {
    val lines = lyrics.lines.filter { it.time != null }.sortedBy { it.time }
    val pace = pace(lines)
    val out = mutableListOf<SungLine>()
    var sungUntil = 0L
    lines.forEachIndexed { i, line ->
        // Les lignes vides marquent la fin du chant précédent, elles ne s'affichent pas.
        if (line.text.isBlank() && line.words.isNullOrEmpty()) return@forEachIndexed
        val words = timed(line, lines.getOrNull(i + 1)?.time, pace)
        if (words.isEmpty()) return@forEachIndexed
        markBacks(words)
        val start = ms(line.time!!)
        val end = max(start + 200, ms(words.maxOf { it.end }))
        if (start - sungUntil >= INTERLUDE_MS) {
            val from = if (sungUntil == 0L) 0L else sungUntil + 300
            out += SungLine(from, start, SungPart("", emptyList()))
        }
        val main = part(words.filter { !it.back })
        val back = words.filter { it.back }.takeIf { it.isNotEmpty() }?.let(::part)
        out += SungLine(start, end, main, back)
        sungUntil = end
    }
    return out
}

private fun ms(seconds: Double) = (seconds * 1000).toLong()

private fun timed(line: LyricsLine, next: Double?, pace: Double): List<Raw> {
    val start = line.time ?: 0.0
    val given = line.words.orEmpty()
    if (given.isNotEmpty()) {
        return given.mapIndexed { i, w ->
            val following = w.end ?: given.getOrNull(i + 1)?.time ?: min(next ?: (w.time + 1), w.time + 1.2)
            // Fin devinée et longue pause derrière : on plafonne à une durée de chant plausible. Une fin donnée
            // est respectée, sinon une note tenue serait raccourcie.
            val sung = 0.5 + 0.12 * w.text.trim().length
            val end = if (w.end == null && following - w.time > 1.5) min(following, w.time + sung) else following
            Raw(w.time, max(w.time + 0.05, end), w.text)
        }
    }
    val tokens = line.text.split(Regex("\\s+")).filter { it.isNotEmpty() }
    if (tokens.isEmpty()) return emptyList()
    val natural = tokens.sumOf { it.length } * pace + 0.4
    val duration = max(0.6, min(natural, (next ?: (start + natural)) - start - 0.15))
    // Un mot qui finit une proposition garde un temps de plus : la voix y respire avant de repartir.
    val weights = tokens.map { it.length + 2 + if (it.last() in ",.;:!?…)") 2 else 0 }
    val total = weights.sum().toDouble()
    var cursor = start
    return tokens.mapIndexed { i, token ->
        val length = duration * weights[i] / total
        Raw(cursor, cursor + length, if (i + 1 < tokens.size) "$token " else token).also { cursor += length }
    }
}

/** Ce qui est entre parenthèses (« (ouais) ») est un chœur, sauf si toute la ligne l'est. */
private fun markBacks(words: List<Raw>) {
    var depth = 0
    words.forEach { w ->
        val opens = w.text.count { it == '(' }
        val closes = w.text.count { it == ')' }
        w.back = depth > 0 || opens > 0
        depth = max(0, depth + opens - closes)
    }
    if (words.none { it.back } || words.all { it.back }) {
        words.forEach { it.back = false }
        return
    }
    words.filter { it.back }.forEach { w ->
        w.text = w.text.replace("(", "").replace(")", "").replace(Regex("[,;.]+(?=\\s*$)"), "")
    }
}

/** Recolle les mots (ou les syllabes) et retient où chacun se trouve dans le texte. */
private fun part(raw: List<Raw>): SungPart {
    val text = StringBuilder()
    val words = mutableListOf<SungWord>()
    raw.forEach { w ->
        var piece = w.text.replace(Regex("\\s+"), " ")
        if (text.isEmpty() || text.endsWith(" ")) piece = piece.trimStart()
        val from = text.length + (piece.length - piece.trimStart().length)
        val to = text.length + piece.trimEnd().length
        text.append(piece)
        if (to > from) words += SungWord(from, to, ms(w.start), ms(w.end))
    }
    return SungPart(text.toString().trimEnd(), words)
}

/** Vitesse de chant du titre (secondes par lettre), tirée de ses lignes les plus enchaînées. */
private fun pace(lines: List<LyricsLine>): Double {
    val ratios = lines.indices.mapNotNull { i ->
        val time = lines[i].time ?: return@mapNotNull null
        val next = lines.getOrNull(i + 1)?.time ?: return@mapNotNull null
        val chars = lines[i].text.length
        val gap = next - time
        if (chars >= 12 && gap in 1.0..9.0) (gap - 0.25) / chars else null
    }.sorted()
    if (ratios.size < 4) return 0.085
    return ratios[floor(ratios.size * 0.3).toInt()].coerceIn(0.05, 0.16)
}
