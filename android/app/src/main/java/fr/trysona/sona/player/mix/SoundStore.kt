package fr.trysona.sona.player.mix

import android.net.Uri
import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DataSource
import androidx.media3.datasource.DataSpec
import androidx.media3.datasource.FileDataSource
import androidx.media3.datasource.TransferListener
import java.io.File
import java.io.RandomAccessFile

/**
 * Garde sur le téléphone, au passage, le son que le lecteur reçoit : AutoMix étudie exactement ce qu'on entend (le serveur
 * peut servir un autre fichier la fois d'après) et rien n'est téléchargé deux fois. Oublié à chaque lancement de l'appli.
 */
internal object SoundStore {
    private const val MAX_BYTES = 400L * 1024 * 1024
    private const val MAX_FILES = 12
    private val titles = Regex("/stream/[^/]+/[^/]+/?$")
    private var dir: File? = null
    private var number = 0
    private val entries = LinkedHashMap<String, Entry>(16, 0.75f, true)
    /** AutoMix coupé, rien n'est gardé. */
    @Volatile var on = false
    /** Adresses à garder quoi qu'il arrive : le titre en cours et le suivant. */
    @Volatile var kept: Set<String> = emptySet()

    fun init(cache: File) {
        val made = File(cache, "automix")
        made.listFiles()?.forEach { it.delete() }
        dir = made.takeIf { it.isDirectory || it.mkdirs() }
    }

    /** Le fichier entier d'une adresse, s'il est là. */
    fun file(uri: Uri): File? = if (uri.scheme == "file") uri.path?.let(::File)?.takeIf { it.exists() } else synchronized(this) { entries[uri.toString()] }?.whole()

    /** Où écrire ce que renvoie cette adresse ; rien pour les clips, le karaoké et le reste. */
    fun entry(uri: Uri): Entry? = synchronized(this) {
        val folder = dir ?: return null
        if (!titles.containsMatchIn(uri.path ?: "")) return null
        val key = uri.toString()
        entries[key] ?: run { prune(); Entry(File(folder, "${number++}.son")).also { entries[key] = it } }
    }

    /** Va chercher ce qui manque d'un titre. À appeler hors du fil principal ; [stop] interrompt. */
    @OptIn(UnstableApi::class)
    fun complete(uri: Uri, http: DataSource.Factory, stop: () -> Boolean) {
        val entry = entry(uri) ?: return
        val buffer = ByteArray(64 * 1024)
        repeat(6) {
            val (from, to) = entry.gap() ?: return
            val source = SoundSource(http.createDataSource())
            try {
                source.open(DataSpec.Builder().setUri(uri).setPosition(from).build())
                var at = from
                while (!stop() && (to < 0 || at < to)) { val n = source.read(buffer, 0, buffer.size); if (n < 0) break; at += n }
            } finally { runCatching { source.close() } }
            if (stop()) return
        }
    }

    private fun prune() {
        var bytes = entries.values.sumOf { it.bytes }
        for ((key, entry) in entries.entries.toList()) {
            if (entries.size < MAX_FILES && bytes < MAX_BYTES) return
            if (key in kept) continue
            bytes -= entry.bytes; entries.remove(key); entry.forget()
        }
    }

    fun clear() = synchronized(this) { entries.values.forEach { it.forget() }; entries.clear() }

    /** Un fichier qui se remplit, dans n'importe quel ordre (reprise réseau, en-tête en fin de fichier). */
    internal class Entry(private val file: File) {
        private var total = -1L
        private var tag: String? = null
        private var spans = listOf<LongRange>()
        private var out: RandomAccessFile? = null
        private var dead = false
        val bytes: Long get() = synchronized(this) { spans.sumOf { it.last - it.first + 1 } }

        /** Une réponse du serveur commence. Autre taille ou autre version : ce n'est plus le même fichier, on repart de rien. */
        @Synchronized fun begin(total: Long, tag: String?) {
            if ((this.total >= 0 && total >= 0 && this.total != total) || (this.tag != null && tag != null && this.tag != tag)) spans = emptyList()
            if (total >= 0) this.total = total
            if (tag != null) this.tag = tag
        }

        @Synchronized fun write(at: Long, data: ByteArray, offset: Int, length: Int) {
            if (dead || length <= 0) return
            try {
                val f = out ?: RandomAccessFile(file, "rw").also { out = it }
                f.seek(at); f.write(data, offset, length)
                spans = join(spans, at..at + length - 1)
                if (complete()) { f.setLength(total); f.close(); out = null }
            } catch (_: java.io.IOException) { forget() }  // plus de place : la lecture, elle, continue
        }

        /** Fin de la réponse : la taille n'était peut-être pas annoncée. */
        @Synchronized fun end(at: Long) { if (total < 0) { total = at; if (complete()) { out?.close(); out = null } } }

        /** Premier morceau qui manque (de, jusqu'à ; -1 : la fin), ou rien. */
        @Synchronized fun gap(): Pair<Long, Long>? {
            if (dead || complete()) return null
            val first = spans.firstOrNull()
            return if (first == null || first.first > 0) 0L to (first?.first ?: -1L) else first.last + 1 to (spans.getOrNull(1)?.first ?: -1L)
        }

        private fun complete() = total > 0 && spans.size == 1 && spans[0].first == 0L && spans[0].last == total - 1
        @Synchronized fun whole(): File? = file.takeIf { !dead && complete() && it.length() == total }
        @Synchronized fun forget() { dead = true; spans = emptyList(); runCatching { out?.close() }; out = null; file.delete() }
    }

    internal fun join(spans: List<LongRange>, added: LongRange): List<LongRange> {
        var first = added.first; var last = added.last
        val apart = spans.filter { s -> if (s.last + 1 < first || s.first > last + 1) true else { first = minOf(first, s.first); last = maxOf(last, s.last); false } }
        // Un morceau écarté plus tôt peut toucher l'ensemble agrandi : rare, on repasse.
        val all = (apart + listOf(first..last)).sortedBy { it.first }
        return if (all.zipWithNext().any { (a, b) -> a.last + 1 >= b.first }) all.drop(1).fold(listOf(all[0])) { acc, s -> val p = acc.last(); if (p.last + 1 >= s.first) acc.dropLast(1) + listOf(p.first..maxOf(p.last, s.last)) else acc + listOf(s) } else all
    }
}

/** Source du lecteur : un fichier du téléphone, un titre déjà reçu en entier, ou le réseau (gardé au passage). */
@OptIn(UnstableApi::class)
internal class SoundSource(private val http: DataSource) : DataSource {
    class Factory(private val http: DataSource.Factory) : DataSource.Factory { override fun createDataSource(): DataSource = SoundSource(http.createDataSource()) }

    private val local = FileDataSource()
    private var active: DataSource = http
    private var entry: SoundStore.Entry? = null
    private var at = 0L
    private var asked: Uri? = null

    override fun addTransferListener(listener: TransferListener) { http.addTransferListener(listener); local.addTransferListener(listener) }

    override fun open(spec: DataSpec): Long {
        entry = null; asked = spec.uri; at = spec.position
        val file = SoundStore.file(spec.uri)
        if (file != null || spec.uri.scheme == "file") {
            active = local
            return local.open(spec.buildUpon().setUri(if (file != null) Uri.fromFile(file) else spec.uri).build())
        }
        active = http
        val length = http.open(spec)
        if (SoundStore.on && spec.length == C.LENGTH_UNSET.toLong() && spec.httpMethod == DataSpec.HTTP_METHOD_GET) {
            val tag = http.responseHeaders.entries.firstOrNull { it.key.equals("ETag", true) }?.value?.firstOrNull()
            entry = SoundStore.entry(spec.uri)?.also { it.begin(if (length == C.LENGTH_UNSET.toLong()) -1 else spec.position + length, tag) }
        }
        return length
    }

    override fun read(buffer: ByteArray, offset: Int, length: Int): Int {
        val n = active.read(buffer, offset, length)
        val e = entry ?: return n
        if (n > 0) { e.write(at, buffer, offset, n); at += n } else if (n == C.RESULT_END_OF_INPUT) e.end(at)
        return n
    }

    /** L'adresse demandée, pas celle du fichier gardé. */
    override fun getUri(): Uri? = if (active === http) http.uri else asked
    override fun getResponseHeaders(): Map<String, List<String>> = active.responseHeaders
    override fun close() { entry = null; active.close() }
}
