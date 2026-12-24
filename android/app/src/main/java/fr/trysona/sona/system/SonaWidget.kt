package fr.trysona.sona.system

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.widget.RemoteViews
import fr.trysona.sona.MainActivity
import fr.trysona.sona.R
import fr.trysona.sona.player.PlayerManager

/** Widget d'accueil (équivalent des widgets WidgetKit d'iOS) : titre en cours, précédent / lecture-pause / suivant. */
class SonaWidget : AppWidgetProvider() {
    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) = update(context)

    override fun onReceive(context: Context, intent: Intent) {
        super.onReceive(context, intent)
        when (intent.action) {
            "fr.trysona.sona.W_PLAY" -> PlayerManager.togglePlayPause()
            "fr.trysona.sona.W_NEXT" -> PlayerManager.next()
            "fr.trysona.sona.W_PREV" -> PlayerManager.previous()
        }
    }

    companion object {
        private fun action(c: Context, a: String) = PendingIntent.getBroadcast(c, a.hashCode(), Intent(c, SonaWidget::class.java).setAction(a), PendingIntent.FLAG_IMMUTABLE)

        fun update(context: Context) {
            val manager = AppWidgetManager.getInstance(context)
            val ids = manager.getAppWidgetIds(ComponentName(context, SonaWidget::class.java))
            if (ids.isEmpty()) return
            val s = PlayerManager.state.value
            val views = RemoteViews(context.packageName, R.layout.widget_player)
            views.setTextViewText(R.id.w_title, s.current?.title ?: "Sona")
            views.setTextViewText(R.id.w_artist, s.current?.artistLine ?: "Rien en lecture")
            views.setImageViewResource(R.id.w_play, if (s.playing) android.R.drawable.ic_media_pause else android.R.drawable.ic_media_play)
            views.setOnClickPendingIntent(R.id.w_play, action(context, "fr.trysona.sona.W_PLAY"))
            views.setOnClickPendingIntent(R.id.w_next, action(context, "fr.trysona.sona.W_NEXT"))
            views.setOnClickPendingIntent(R.id.w_prev, action(context, "fr.trysona.sona.W_PREV"))
            views.setOnClickPendingIntent(R.id.w_title, PendingIntent.getActivity(context, 90, Intent(context, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE))
            manager.updateAppWidget(ids, views)
        }
    }
}
