package ch.swissecho

import android.Manifest
import android.app.AlarmManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.text.format.DateFormat
import androidx.core.app.NotificationCompat
import androidx.media3.common.util.UnstableApi
import ch.swissecho.playback.ACTION_ALARM
import ch.swissecho.playback.ACTION_ALARM_OFF
import ch.swissecho.playback.ACTION_SNOOZE
import ch.swissecho.playback.command
import java.util.Calendar
import java.util.Date

/** Alle sieben Wochentage als Bits, Montag zuerst. */
const val EVERY_DAY = 0b1111111
const val SNOOZE_MINUTES = 10

/** Bit des Wochentags von [time], Montag zuerst. */
private fun dayBit(time: Calendar) = 1 shl (time.get(Calendar.DAY_OF_WEEK) + 5) % 7

/** Nächster Zeitpunkt für [minutes] nach Mitternacht an einem der [days], streng nach [now]; ohne Tage der nächstmögliche. */
fun nextAlarm(minutes: Int, now: Calendar, days: Int = EVERY_DAY): Long = (now.clone() as Calendar).apply {
    set(Calendar.HOUR_OF_DAY, minutes / 60)
    set(Calendar.MINUTE, minutes % 60)
    set(Calendar.SECOND, 0)
    set(Calendar.MILLISECOND, 0)
    if (timeInMillis <= now.timeInMillis) add(Calendar.DAY_OF_MONTH, 1)
    while (days and EVERY_DAY != 0 && days and dayBit(this) == 0) add(Calendar.DAY_OF_MONTH, 1)
}.timeInMillis

/** Radiowecker über den Systemwecker, damit er auch im Ruhezustand läutet. */
@androidx.annotation.OptIn(UnstableApi::class)
object Alarm {
    private const val CHANNEL = "alarm"
    private const val NOTICE = 7

    fun schedule(context: Context) {
        val settings = context.settings
        val manager = context.getSystemService(AlarmManager::class.java)
        manager.cancel(fire(context))
        // Ohne Wochentage läutet er einmal, auch wenn es vor dem Entsperren war.
        if (NightWatch.rang(context) && settings.alarmDays == 0) settings.alarmEnabled = false
        if (settings.alarmSnooze != 0L && settings.alarmSnooze <= System.currentTimeMillis()) settings.alarmSnooze = 0
        if (!settings.alarmEnabled && settings.alarmSnooze == 0L) return NightWatch.remember(context, 0)
        val regular = if (settings.alarmEnabled) nextAlarm(settings.alarmMinutes, Calendar.getInstance(), settings.alarmDays) else Long.MAX_VALUE
        val next = if (settings.alarmSnooze > 0) minOf(regular, settings.alarmSnooze) else regular
        NightWatch.remember(context, next, settings.alarmMinutes, if (settings.alarmEnabled) settings.alarmDays else 0)
        set(context, next)
    }

    private fun fire(context: Context) = PendingIntent.getBroadcast(
        context, 0, Intent(context, AlarmReceiver::class.java),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )

    /** Meldet den Wecker bei Android an, anstelle des bisherigen. */
    internal fun set(context: Context, next: Long) {
        val manager = context.getSystemService(AlarmManager::class.java)
        // Ohne Erlaubnis lieber einige Minuten ungenau als gar nicht.
        if (exact(context)) manager.setAlarmClock(AlarmManager.AlarmClockInfo(next, open(context)), fire(context))
        else manager.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, next, fire(context))
    }

    /** Android 12 kann exakte Wecker verbieten; davor und danach darf die App es immer. */
    private fun exact(context: Context) =
        Build.VERSION.SDK_INT < 31 || context.getSystemService(AlarmManager::class.java).canScheduleExactAlarms()

    /** Öffnet beim Einschalten die Erlaubnis für exakte Wecker, falls sie fehlt. Danach stellt [BootReceiver] neu. */
    fun askIfNeeded(context: Context) {
        if (Build.VERSION.SDK_INT < 31 || exact(context)) return
        runCatching { context.startActivity(Intent(android.provider.Settings.ACTION_REQUEST_SCHEDULE_EXACT_ALARM, Uri.parse("package:${context.packageName}")).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
    }

    private fun open(context: Context) =
        PendingIntent.getActivity(context, 1, Intent(context, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)

    /** Der Wecker hat geläutet: nächsten Termin stellen und die Knöpfe zeigen. */
    fun fired(context: Context) {
        val settings = context.settings
        // Ohne Wochentage läutet er einmal, ein Schlummern gehört noch dazu.
        if (settings.alarmSnooze == 0L && settings.alarmDays == 0) settings.alarmEnabled = false
        settings.alarmSnooze = 0
        schedule(context)
        notify(context, context.getString(R.string.alarm_rings), snoozing = false)
    }

    fun snooze(context: Context) {
        val until = System.currentTimeMillis() + SNOOZE_MINUTES * 60_000L
        context.settings.alarmSnooze = until
        schedule(context)
        // Die Meldung verschwindet mit dem Läuten; diese folgt darauf.
        notify(context, snoozeText(context, until), snoozing = true)
    }

    fun snoozeText(context: Context, until: Long): String =
        context.getString(R.string.alarm_snoozing, DateFormat.getTimeFormat(context).format(Date(until)))

    /** Beendet das Schlummern; der gewohnte Wecker bleibt gestellt. */
    fun cancelSnooze(context: Context) {
        context.settings.alarmSnooze = 0
        schedule(context)
        dismissNotice(context)
    }

    fun dismissNotice(context: Context) {
        if (context.settings.alarmSnooze == 0L) context.getSystemService(NotificationManager::class.java).cancel(NOTICE)
    }

    /** Dieselbe Meldung für das Läuten vor dem Entsperren; ihre Knöpfe gehen an [NightAlarm]. */
    internal fun nightNotice(context: Context): Notification = notice(context, context.getString(R.string.alarm_rings_locked), snoozing = false) {
        PendingIntent.getService(context, it.hashCode(), Intent(context, NightAlarm::class.java).setAction(it), PendingIntent.FLAG_IMMUTABLE)
    }

    private fun notify(context: Context, text: String, snoozing: Boolean) {
        if (Build.VERSION.SDK_INT >= 33 && context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) return
        val notice = notice(context, text, snoozing) {
            PendingIntent.getBroadcast(context, it.hashCode(), Intent(context, AlarmReceiver::class.java).setAction(it), PendingIntent.FLAG_IMMUTABLE)
        }
        context.getSystemService(NotificationManager::class.java).notify(NOTICE, notice)
    }

    private fun notice(context: Context, text: String, snoozing: Boolean, press: (String) -> PendingIntent): Notification {
        context.getSystemService(NotificationManager::class.java).createNotificationChannel(
            NotificationChannel(CHANNEL, context.getString(R.string.alarm), NotificationManager.IMPORTANCE_HIGH).apply {
                // Der Ton kommt vom Radio.
                setSound(null, null)
                enableVibration(false)
            },
        )
        fun act(action: String, label: Int) = NotificationCompat.Action(0, context.getString(label), press(action))
        return NotificationCompat.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_alarm)
            .setContentTitle(context.getString(R.string.alarm))
            .setContentText(text)
            .setContentIntent(open(context))
            .setCategory(Notification.CATEGORY_ALARM)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
            .setOngoing(true)
            .apply { if (!snoozing) addAction(act(ACTION_SNOOZE, R.string.snooze)) }
            .addAction(act(ACTION_ALARM_OFF, R.string.alarm_stop))
            .build()
    }
}

@androidx.annotation.OptIn(UnstableApi::class)
class AlarmReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (!context.unlocked) return NightWatch.fired(context)
        fun tell(action: String) = command(context, action)
        when (intent.action) {
            // Läuft der Dienst nicht mehr, gibt es nichts anzuhalten.
            ACTION_SNOOZE -> runCatching { context.startService(tell(ACTION_SNOOZE)) }.onFailure { Alarm.dismissNotice(context) }
            ACTION_ALARM_OFF -> {
                val snoozing = context.settings.alarmSnooze > 0
                Alarm.cancelSnooze(context)
                if (!snoozing) runCatching { context.startService(tell(ACTION_ALARM_OFF)) }
            }
            else -> {
                Alarm.fired(context)
                context.startForegroundService(tell(ACTION_ALARM))
            }
        }
    }
}

class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        when (intent.action) {
            Intent.ACTION_BOOT_COMPLETED, Intent.ACTION_MY_PACKAGE_REPLACED,
            Intent.ACTION_TIME_CHANGED, Intent.ACTION_TIMEZONE_CHANGED,
            "android.app.action.SCHEDULE_EXACT_ALARM_PERMISSION_STATE_CHANGED",
            -> Alarm.schedule(context)
        }
    }
}
