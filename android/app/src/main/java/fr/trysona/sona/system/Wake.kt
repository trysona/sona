package fr.trysona.sona.system

import android.app.AlarmManager
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import androidx.core.app.NotificationCompat
import fr.trysona.sona.MainActivity
import fr.trysona.sona.net.Prefs
import java.util.Calendar

/**
 * Réveil musical (équivalent d'AlarmKit) : une vraie alarme Android (`setAlarmClock`, elle sonne même en veille) qui affiche une
 * notification plein écran avec un bouton « Écouter » ; l'appli lance alors ton mix du jour, le son montant doucement.
 */
object WakeAlarm {
    const val CHANNEL = "wake"
    var enabled: Boolean
        get() = Prefs.getBool("wake.enabled", false)
        set(v) = Prefs.putBool("wake.enabled", v)
    var hour: Int
        get() = Prefs.getString("wake.hour", "7").toInt()
        set(v) = Prefs.putString("wake.hour", v.toString())
    var minute: Int
        get() = Prefs.getString("wake.minute", "30").toInt()
        set(v) = Prefs.putString("wake.minute", v.toString())

    /** Jours de la semaine (Calendar : 1 = dimanche … 7 = samedi) ; vide : une seule fois. */
    var days: Set<Int>
        get() = Prefs.getString("wake.days", "2,3,4,5,6").split(",").mapNotNull { it.toIntOrNull() }.toSet()
        set(v) = Prefs.putString("wake.days", v.joinToString(","))

    private fun pending(context: Context) = PendingIntent.getBroadcast(context, 77, Intent(context, WakeReceiver::class.java), PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)

    /** Prochaine sonnerie après maintenant, ou null. */
    fun next(): Calendar? {
        val now = Calendar.getInstance()
        for (add in 0..7) {
            val c = (now.clone() as Calendar).apply { add(Calendar.DAY_OF_YEAR, add); set(Calendar.HOUR_OF_DAY, hour); set(Calendar.MINUTE, minute); set(Calendar.SECOND, 0); set(Calendar.MILLISECOND, 0) }
            if (c.after(now) && (days.isEmpty() || c.get(Calendar.DAY_OF_WEEK) in days)) return c
        }
        return null
    }

    /** Enregistre et (re)programme l'alarme. */
    fun schedule(context: Context) {
        val am = context.getSystemService(Context.ALARM_SERVICE) as AlarmManager
        am.cancel(pending(context))
        if (!enabled) return
        val at = next() ?: return
        val show = PendingIntent.getActivity(context, 78, Intent(context, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        am.setAlarmClock(AlarmManager.AlarmClockInfo(at.timeInMillis, show), pending(context))
    }

    fun channel(context: Context) {
        (context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager)
            .createNotificationChannel(NotificationChannel(CHANNEL, "Réveil musical", NotificationManager.IMPORTANCE_HIGH))
    }
}

class WakeReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action == Intent.ACTION_BOOT_COMPLETED) { WakeAlarm.schedule(context); return }
        WakeAlarm.channel(context)
        val open = PendingIntent.getActivity(context, 79, Intent(context, MainActivity::class.java).putExtra("wake", true).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        val n = NotificationCompat.Builder(context, WakeAlarm.CHANNEL)
            .setSmallIcon(android.R.drawable.ic_lock_idle_alarm).setContentTitle("Réveil Sona").setContentText("Touche pour écouter ton mix du jour")
            .setCategory(NotificationCompat.CATEGORY_ALARM).setPriority(NotificationCompat.PRIORITY_MAX)
            .setFullScreenIntent(open, true).setContentIntent(open).setAutoCancel(true)
            .addAction(0, "Écouter", open).build()
        (context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager).notify(4242, n)
        WakeAlarm.schedule(context) // programme la suivante
    }
}
