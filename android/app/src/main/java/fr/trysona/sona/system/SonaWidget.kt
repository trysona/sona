package fr.trysona.sona.system

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapShader
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Shader
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.util.LruCache
import android.util.SizeF
import android.view.View
import android.widget.RemoteViews
import coil3.SingletonImageLoader
import coil3.request.ImageRequest
import coil3.request.allowHardware
import coil3.toBitmap
import fr.trysona.sona.MainActivity
import fr.trysona.sona.R
import fr.trysona.sona.net.Api
import fr.trysona.sona.net.Mix
import fr.trysona.sona.net.Prefs
import fr.trysona.sona.net.SonaApi
import fr.trysona.sona.net.Track
import fr.trysona.sona.net.mixes
import fr.trysona.sona.player.Likes
import fr.trysona.sona.player.Pins
import fr.trysona.sona.player.PlaybackService
import fr.trysona.sona.player.PlayerManager
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.FlowPreview
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.debounce
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable

/** « En lecture » : pochette, commandes et favori ; la suite dans le grand format. */
class SonaWidget : SonaWidgets()
/** Les dernières écoutes, à relancer d'un doigt. */
class RecentWidget : SonaWidgets()
/** Quatre épinglés de la bibliothèque. */
class PinsWidget : SonaWidgets()
/** Les mixes du jour. */
class MixesWidget : SonaWidgets()
/** Recherche, exclus, reconnaissance, voiture… */
class ShortcutsWidget : SonaWidgets()

abstract class SonaWidgets : AppWidgetProvider() {
    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) = WidgetFeed.refresh()
    override fun onAppWidgetOptionsChanged(context: Context, manager: AppWidgetManager, id: Int, options: Bundle) = WidgetFeed.refresh()

    override fun onReceive(context: Context, intent: Intent) {
        super.onReceive(context, intent)
        if (intent.action == WidgetFeed.ACTION) WidgetFeed.run(intent.data?.host.orEmpty(), intent.data?.lastPathSegment.orEmpty())
    }
}

/** Tient les widgets à jour et exécute leurs boutons, appli fermée comprise (équivalent de `WidgetFeed.swift`). */
object WidgetFeed {
    const val ACTION = "fr.trysona.sona.WIDGET"

    /** Ce que les widgets montrent encore quand l'appli a été fermée. */
    @Serializable
    private data class Kept(val recent: List<Track> = emptyList(), val mixes: List<Mix> = emptyList())

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val asked = MutableStateFlow(0)
    private val covers = LruCache<String, Bitmap>(40)
    private lateinit var app: Context
    private lateinit var file: File
    private var kept = Kept()
    private var controller: Any? = null

    @OptIn(FlowPreview::class)
    fun init(context: Context) {
        app = context.applicationContext
        file = File(app.filesDir, "widgets.json")
        kept = runCatching { Api.json.decodeFromString<Kept>(file.readText()) }.getOrDefault(Kept())
        val playing = PlayerManager.state.distinctUntilChanged { a, b -> a.current == b.current && a.playing == b.playing && a.upNext.take(3) == b.upNext.take(3) }
        // Les changements d'un même geste partent ensemble.
        scope.launch { combine(playing, Likes.ids, asked) { _, _, _ -> }.debounce(250).collect { runCatching { draw() } } }
        scope.launch { PlayerManager.state.distinctUntilChanged { a, b -> a.current?.id == b.current?.id }.collect { s -> s.current?.let { t -> keep(recent = listOf(t) + kept.recent) } } }
    }

    fun refresh() { asked.value++ }

    /** L'accueil vient d'être chargé, ou un titre commence. */
    fun keep(recent: List<Track> = kept.recent, mixes: List<Mix> = kept.mixes) {
        if (!::file.isInitialized) return
        val next = Kept(recent.distinctBy { it.id }.take(12), mixes.filter { it.tracks.isNotEmpty() }.take(8))
        if (next == kept) return
        kept = next
        scope.launch(Dispatchers.IO) { runCatching { file.writeText(Api.json.encodeToString(Kept.serializer(), next)) } }
        refresh()
    }

    /** Déconnexion : rien de ce compte ne reste sur l'écran d'accueil. */
    fun forget() = keep(emptyList(), emptyList())

    // MARK: - Boutons

    fun run(command: String, id: String) {
        if (!Prefs.hasCredentials) return
        // Le service média garde la musique en vie, comme quand l'appli est ouverte.
        if (controller == null) controller = androidx.media3.session.MediaController.Builder(
            app, androidx.media3.session.SessionToken(app, ComponentName(app, PlaybackService::class.java)),
        ).buildAsync()
        val current = PlayerManager.state.value.current
        when (command) {
            "toggle" -> if (current != null) PlayerManager.togglePlayPause() else resume()
            "next" -> if (current != null) PlayerManager.next()
            "previous" -> if (current != null) PlayerManager.previous()
            "like" -> current?.let(Likes::toggle)
            "queue" -> PlayerManager.skipTo(PlayerManager.state.value.queue.indexOfFirst { it.id == id })
            "recent" -> kept.recent.indexOfFirst { it.id == id }.takeIf { it >= 0 }?.let { PlayerManager.play(kept.recent, it, "Écoutés récemment") }
            "pin" -> Pins.shown().firstOrNull { it.key == id }?.let { pin ->
                scope.launch { runCatching { pin.tracks() }.getOrNull()?.takeIf { it.isNotEmpty() }?.let { PlayerManager.play(it, 0, pin.title) } }
            }
            "mix" -> kept.mixes.firstOrNull { it.id == id }?.let { PlayerManager.play(it.tracks, 0, it.title) }
        }
    }

    /** Rien en cours : les dernières écoutes, sinon le mix du jour. */
    private fun resume() {
        if (kept.recent.isNotEmpty()) { PlayerManager.play(kept.recent, 0, "Écoutés récemment"); return }
        scope.launch { runCatching { SonaApi.mixes().firstOrNull { it.tracks.isNotEmpty() } }.getOrNull()?.let { PlayerManager.play(it.tracks, 0, it.title) } }
    }

    private fun tap(command: String, id: String = ""): PendingIntent = PendingIntent.getBroadcast(
        app, 0, Intent(app, SonaWidget::class.java).setAction(ACTION).setData(Uri.Builder().scheme("widget").authority(command).appendPath(id).build()), PendingIntent.FLAG_IMMUTABLE,
    )

    private fun open(link: String): PendingIntent = PendingIntent.getActivity(
        app, 0, Intent(app, MainActivity::class.java).setAction(Intent.ACTION_VIEW).setData(Uri.parse(link)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK), PendingIntent.FLAG_IMMUTABLE,
    )

    // MARK: - Dessin

    private suspend fun draw() {
        val manager = AppWidgetManager.getInstance(app)
        for ((provider, make) in listOf<Pair<Class<*>, suspend () -> Map<SizeF, RemoteViews>>>(
            SonaWidget::class.java to ::player, PinsWidget::class.java to ::pins, RecentWidget::class.java to ::recent, MixesWidget::class.java to ::mixes, ShortcutsWidget::class.java to { shortcuts() },
        )) {
            val ids = manager.getAppWidgetIds(ComponentName(app, provider))
            if (ids.isEmpty()) continue
            val sizes = make()
            if (Build.VERSION.SDK_INT >= 31) { manager.updateAppWidget(ids, RemoteViews(sizes)); continue }
            for (id in ids) {
                val o = manager.getAppWidgetOptions(id)
                val w = o.getInt(AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH); val h = o.getInt(AppWidgetManager.OPTION_APPWIDGET_MIN_HEIGHT)
                // Le plus grand format qui tient, comme Android 12 et plus le fait seul.
                val fit = sizes.entries.filter { it.key.width <= w && it.key.height <= h }.maxByOrNull { it.key.width * it.key.height } ?: sizes.entries.first()
                manager.updateAppWidget(id, fit.value)
            }
        }
    }

    private fun views(layout: Int) = RemoteViews(app.packageName, layout)

    internal suspend fun player(): Map<SizeF, RemoteViews> {
        val s = PlayerManager.state.value
        val cover = cover(s.current?.coverUrl, 320)
        val tint = cover?.let(::tint) ?: 0xFF3A3A40.toInt()
        val liked = s.current?.id?.let { it in Likes.ids.value } == true
        fun dress(layout: Int) = views(layout).apply {
            setInt(R.id.w_fill, "setColorFilter", tint)
            if (cover != null) setImageViewBitmap(R.id.w_cover, cover)
            s.current?.let { setTextViewText(R.id.w_title, it.shownTitle); setTextViewText(R.id.w_artist, it.artistLine) }
            setImageViewResource(R.id.w_play, if (s.playing) R.drawable.w_pause else R.drawable.w_play)
            setContentDescription(R.id.w_play, if (s.playing) "Pause" else "Lecture")
            setOnClickPendingIntent(R.id.w_play, if (Prefs.hasCredentials) tap("toggle") else open("encre://player"))
            setOnClickPendingIntent(android.R.id.background, open("encre://player"))
            if (layout != R.layout.widget_small) setOnClickPendingIntent(R.id.w_next, tap("next"))
            if (layout == R.layout.widget_player || layout == R.layout.widget_large) {
                setOnClickPendingIntent(R.id.w_prev, tap("previous"))
                setImageViewResource(R.id.w_like, if (liked) R.drawable.w_heart else R.drawable.w_heart_off)
                setContentDescription(R.id.w_like, if (liked) "Retirer des favoris" else "Ajouter aux favoris")
                setOnClickPendingIntent(R.id.w_like, tap("like"))
            }
        }
        val large = dress(R.layout.widget_large).apply {
            val next = s.upNext.take(3)
            val rows = next.ifEmpty { kept.recent.filter { it.id != s.current?.id }.take(3) }
            setTextViewText(R.id.w_head, if (next.isEmpty()) "Écoutés récemment" else "À suivre")
            removeAllViews(R.id.w_rows)
            for (t in rows) addView(R.id.w_rows, views(R.layout.widget_row).apply {
                cover(t.coverUrl, 120)?.let { setImageViewBitmap(R.id.w_cover, it) }
                setTextViewText(R.id.w_title, t.shownTitle); setTextViewText(R.id.w_artist, t.artistLine)
                setOnClickPendingIntent(R.id.w_item, tap(if (next.isEmpty()) "recent" else "queue", t.id))
            })
        }
        return linkedMapOf(
            SizeF(110f, 40f) to dress(R.layout.widget_strip), SizeF(110f, 110f) to dress(R.layout.widget_small),
            SizeF(250f, 110f) to dress(R.layout.widget_player), SizeF(250f, 260f) to large,
        )
    }

    /** `play` : la pochette ouvre la page, ce bouton posé dessus lance l'écoute. */
    private class Cell(val title: String, val tap: PendingIntent, val cover: Bitmap? = null, val icon: Int = 0, val play: PendingIntent? = null)

    internal suspend fun recent() = grids("Écoutés récemment", 0xFF2B2B31.toInt(), kept.recent.take(8).map { Cell(it.shownTitle, tap("recent", it.id), cover(it.coverUrl, 200)) })
    internal suspend fun mixes() = grids("Faits pour toi", 0xFF6B35F0.toInt(), kept.mixes.take(8).map { Cell(it.title, tap("mix", it.id), cover(it.covers.firstOrNull(), 200)) })
    internal fun shortcuts() = grids(
        "Sona", 0xFF6B35F0.toInt(),
        listOf(
            Cell("Rechercher", open("encre://search"), icon = R.drawable.w_search), Cell("Exclus", open("encre://exclusives"), icon = R.drawable.w_exclus),
            Cell("Reconnaître", open("encre://shazam"), icon = R.drawable.w_ear), Cell("Voiture", open("encre://car?play=1"), icon = R.drawable.w_car),
            Cell("Ensemble", open("encre://party"), icon = R.drawable.w_party), Cell("Récap", open("encre://recap"), icon = R.drawable.w_recap),
            Cell("Appareils", open("encre://devices"), icon = R.drawable.w_devices), Cell("Lecteur", open("encre://player"), icon = R.drawable.w_play),
        ),
    )

    /** Comme dans Musique : jamais plus de quatre. Les petits formats, sans bouton, lancent l'écoute. */
    internal suspend fun pins(): Map<SizeF, RemoteViews> {
        val four = Pins.shown().take(4)
        val covers = four.map { cover(it.cover, 380, it.isArtist) }
        val small = four.mapIndexed { i, p -> Cell(p.title, tap("pin", p.key), covers[i]) }
        val full = four.mapIndexed { i, p -> Cell(p.title, open(Uri.Builder().scheme("encre").authority("pin").appendQueryParameter("id", p.key).build().toString()), covers[i], play = tap("pin", p.key)) }
        fun grid(rows: List<List<Cell>>, titled: Boolean) = grid("Épinglés", 0xFF2B2B31.toInt(), rows, titled, titled).apply {
            setTextViewText(R.id.w_empty, "Épingle une playlist, un album ou un artiste depuis sa page")
            if (four.isEmpty()) setOnClickPendingIntent(android.R.id.background, open("encre://library"))
        }
        return linkedMapOf(
            SizeF(110f, 40f) to grid(listOf(small), false), SizeF(110f, 110f) to grid(small.chunked(2), false),
            SizeF(250f, 110f) to grid(listOf(full), true), SizeF(250f, 230f) to grid(full.chunked(2), true),
        )
    }

    private fun grid(title: String, tint: Int, rows: List<List<Cell>>, head: Boolean, titled: Boolean) = views(R.layout.widget_grid).apply {
        val empty = rows.all { it.isEmpty() }
        setInt(R.id.w_fill, "setColorFilter", tint)
        setTextViewText(R.id.w_head, title)
        setViewVisibility(R.id.w_head, if (head) View.VISIBLE else View.GONE)
        setViewVisibility(R.id.w_empty, if (empty) View.VISIBLE else View.GONE)
        if (empty) setOnClickPendingIntent(android.R.id.background, open("encre://player"))
        for ((at, id) in listOf(R.id.w_row1, R.id.w_row2).withIndex()) {
            val row = rows.getOrNull(at).orEmpty()
            setViewVisibility(id, if (row.isEmpty()) View.GONE else View.VISIBLE)
            removeAllViews(id)
            for (cell in row) addView(id, views(if (cell.icon != 0) R.layout.widget_shortcut else if (cell.play != null) R.layout.widget_pin else R.layout.widget_tile).apply {
                if (cell.icon != 0) setImageViewResource(R.id.w_cover, cell.icon) else cell.cover?.let { setImageViewBitmap(R.id.w_cover, it) }
                setTextViewText(R.id.w_title, cell.title)
                setViewVisibility(R.id.w_title, if (titled) View.VISIBLE else View.GONE)
                setOnClickPendingIntent(R.id.w_item, cell.tap)
                setContentDescription(R.id.w_item, cell.title)
                cell.play?.let { setOnClickPendingIntent(R.id.w_play, it); setContentDescription(R.id.w_play, "Écouter ${cell.title}") }
            })
            // Ligne incomplète : les pochettes gardent leur taille, à gauche.
            if (at > 0 && row.isNotEmpty()) repeat(rows[0].size - row.size) {
                addView(id, views(R.layout.widget_tile).apply { setViewVisibility(R.id.w_item, View.INVISIBLE) })
            }
        }
    }

    /** Une bande, un carré de quatre, une rangée de quatre, deux rangées de quatre. */
    private fun grids(title: String, tint: Int, cells: List<Cell>): Map<SizeF, RemoteViews> {
        fun grid(rows: List<List<Cell>>, head: Boolean, titled: Boolean) = grid(title, tint, rows, head, titled)
        val four = cells.take(4)
        return linkedMapOf(
            SizeF(110f, 40f) to grid(listOf(four), head = false, titled = false),
            SizeF(110f, 110f) to grid(four.chunked(2), head = false, titled = false),
            SizeF(250f, 110f) to grid(listOf(four), head = true, titled = true),
            SizeF(250f, 200f) to grid(cells.chunked(4), head = true, titled = true),
        )
    }

    // MARK: - Pochettes

    /** Carrée, aux coins arrondis, réduite : un widget transmet ses images à l'écran d'accueil, leur poids est limité. */
    private suspend fun cover(url: String?, side: Int, round: Boolean = false): Bitmap? {
        if (url.isNullOrEmpty()) return null
        val key = "$side|$round|$url"
        covers.get(key)?.let { return it }
        val request = ImageRequest.Builder(app).data(url).size(side).allowHardware(false).build()
        val image = runCatching { SingletonImageLoader.get(app).execute(request).image?.toBitmap() }.getOrNull() ?: return null
        return withContext(Dispatchers.Default) { rounded(image, side, if (round) 0.5f else 0.12f) }.also { covers.put(key, it) }
    }

    private fun rounded(source: Bitmap, side: Int, corner: Float): Bitmap {
        val out = Bitmap.createBitmap(side, side, Bitmap.Config.ARGB_8888)
        val scale = side / minOf(source.width, source.height).toFloat()
        val paint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
        paint.shader = BitmapShader(source, Shader.TileMode.CLAMP, Shader.TileMode.CLAMP).apply {
            setLocalMatrix(android.graphics.Matrix().apply { setScale(scale, scale); postTranslate((side - source.width * scale) / 2, (side - source.height * scale) / 2) })
        }
        Canvas(out).drawRoundRect(0f, 0f, side.toFloat(), side.toFloat(), side * corner, side * corner, paint)
        return out
    }

    /** Couleur moyenne de la pochette, ramenée à la même clarté : le texte blanc se lit toujours. */
    private fun tint(cover: Bitmap): Int {
        val dot = Bitmap.createScaledBitmap(Bitmap.createScaledBitmap(cover, 16, 16, true), 1, 1, true).getPixel(0, 0)
        val hsv = FloatArray(3)
        android.graphics.Color.colorToHSV(dot or 0xFF000000.toInt(), hsv)
        hsv[2] = hsv[2].coerceIn(0.3f, 0.62f)
        return android.graphics.Color.HSVToColor(hsv)
    }
}
