package fr.trysona.sona.system

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import androidx.core.app.NotificationCompat
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import fr.trysona.sona.MainActivity
import fr.trysona.sona.net.Prefs
import fr.trysona.sona.net.SonaApi
import fr.trysona.sona.net.dailyTrack
import fr.trysona.sona.net.releases
import fr.trysona.sona.net.stats
import java.util.Calendar
import java.util.concurrent.TimeUnit

/**
 * Notifications (comme `NotificationManager.swift`, via WorkManager) : titre du jour le matin, récap de la semaine le lundi
 * (et du mois le 1er). Réglées dans Réglages › Notifications.
 */
object Notifs {
    private const val CHANNEL = "sona"
    var recaps: Boolean
        get() = Prefs.getBool("notif.recaps", true)
        set(v) { Prefs.putBool("notif.recaps", v); schedule(null) }
    var releases: Boolean
        get() = Prefs.getBool("notif.releases", true)
        set(v) { Prefs.putBool("notif.releases", v); schedule(null) }
    var friends: Boolean
        get() = Prefs.getBool("notif.friends", true)
        set(v) = Prefs.putBool("notif.friends", v)
    var dailyTrack: Boolean
        get() = Prefs.getBool("notif.daily", true)
        set(v) { Prefs.putBool("notif.daily", v); schedule(null) }

    private var ctx: Context? = null
    fun schedule(context: Context?) {
        if (context != null) ctx = context.applicationContext
        val c = ctx ?: return
        val wm = WorkManager.getInstance(c)
        if (!recaps && !dailyTrack && !releases) { wm.cancelUniqueWork("daily"); return }
        // Premier passage demain vers 9 h 30, puis toutes les 24 h.
        val first = Calendar.getInstance().apply { set(Calendar.HOUR_OF_DAY, 9); set(Calendar.MINUTE, 30); if (before(Calendar.getInstance())) add(Calendar.DAY_OF_YEAR, 1) }
        wm.enqueueUniquePeriodicWork("daily", ExistingPeriodicWorkPolicy.UPDATE,
            PeriodicWorkRequestBuilder<DailyWorker>(24, TimeUnit.HOURS).setInitialDelay(first.timeInMillis - System.currentTimeMillis(), TimeUnit.MILLISECONDS).build())
    }

    fun post(context: Context, id: Int, title: String, text: String, url: String? = null) {
        val nm = context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        nm.createNotificationChannel(NotificationChannel(CHANNEL, "Sona", NotificationManager.IMPORTANCE_DEFAULT))
        val open = PendingIntent.getActivity(context, id, Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK).apply { if (url != null) data = android.net.Uri.parse(url) }, PendingIntent.FLAG_IMMUTABLE)
        nm.notify(id, NotificationCompat.Builder(context, CHANNEL).setSmallIcon(android.R.drawable.ic_media_play).setContentTitle(title).setContentText(text).setAutoCancel(true).setContentIntent(open).build())
    }
}

class DailyWorker(private val context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {
    override suspend fun doWork(): Result {
        if (!Prefs.hasCredentials) return Result.success()
        val cal = Calendar.getInstance()
        if (Notifs.dailyTrack) runCatching { SonaApi.dailyTrack().track }.getOrNull()?.let { Notifs.post(context, 1, "✨ Titre du jour", "${it.title} — ${it.artist}", "encre://daily") }
        if (Notifs.releases) runCatching { fr.trysona.sona.net.SonaApi.let { with(it) { releases() } } }.getOrNull()?.firstOrNull { it.ageLabel == "Aujourd'hui" || it.ageLabel == "Hier" }?.let { Notifs.post(context, 4, "Nouvelle sortie", "${it.title} — ${it.artist}", "encre://album?source=${it.source}&id=${it.sourceId}") }
        if (Notifs.recaps) {
            if (cal.get(Calendar.DAY_OF_WEEK) == Calendar.MONDAY) runCatching { SonaApi.stats("week", -1) }.getOrNull()?.takeIf { it.plays > 0 }?.let { Notifs.post(context, 2, "Ton récap de la semaine", "${it.minutes} minutes d'écoute, ${it.plays} titres.", "encre://recap?period=week") }
            if (cal.get(Calendar.DAY_OF_MONTH) == 1) runCatching { SonaApi.stats("month", -1) }.getOrNull()?.takeIf { it.plays > 0 }?.let { Notifs.post(context, 3, "Ton récap du mois", "${it.minutes} minutes d'écoute, ${it.plays} titres.", "encre://recap?period=month") }
        }
        return Result.success()
    }
}
