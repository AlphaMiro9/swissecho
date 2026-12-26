package ch.swissecho

import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ServiceInfo
import android.media.AudioAttributes
import android.media.AudioManager
import android.media.MediaPlayer
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.os.UserManager
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import ch.swissecho.playback.ACTION_ALARM_OFF
import ch.swissecho.playback.ACTION_SNOOZE
import ch.swissecho.playback.alarmVolume
import java.util.Calendar

/** Nach einem Neustart sind alle Daten der App verschlüsselt, bis das Handy zum ersten Mal entsperrt wird. */
val Context.unlocked: Boolean get() = getSystemService(UserManager::class.java).isUserUnlocked

/**
 * Hält den Wecker am Leben, wenn das Handy nachts neu startet. Dafür liegt einzig die Weckzeit in dem Speicher, der
 * auch vor dem Entsperren lesbar ist.
 */
object NightWatch {
    /** So lange nach der Weckzeit läutet er noch, wenn das Handy gerade dann neu gestartet ist. */
    private const val LATE = 30 * 60_000L

    private fun store(context: Context) =
        context.createDeviceProtectedStorageContext().getSharedPreferences("wake", Context.MODE_PRIVATE)

    /** Merkt sich den gestellten Wecker; [next] 0 heisst keiner, [days] 0 einmalig. */
    fun remember(context: Context, next: Long, minutes: Int = 0, days: Int = 0) =
        store(context).edit().putLong("next", next).putInt("minutes", minutes).putInt("days", days).apply()

    /** Hat er gesperrt geläutet, seit das zuletzt gefragt wurde? */
    fun rang(context: Context): Boolean = store(context).run {
        getBoolean("rang", false).also { if (it) edit().remove("rang").apply() }
    }

    /** Stellt den gemerkten Wecker nach dem Neustart. */
    fun restore(context: Context, now: Calendar = Calendar.getInstance()) {
        val store = store(context)
        var next = store.getLong("next", 0)
        if (next == 0L) return
        if (now.timeInMillis - next > LATE) next = following(context, now) ?: return
        store.edit().putLong("next", next).apply()
        Alarm.set(context, next)
    }

    private fun following(context: Context, now: Calendar): Long? = store(context).run {
        getInt("days", 0).takeIf { it != 0 }?.let { nextAlarm(getInt("minutes", 0), now, it) }
    }

    /** Er läutet gesperrt: den nächsten Termin gleich stellen, falls bis dahin niemand entsperrt. */
    fun fired(context: Context) {
        val next = following(context, Calendar.getInstance())
        store(context).edit().putBoolean("rang", true).putLong("next", next ?: 0).apply()
        if (next != null) Alarm.set(context, next)
        ContextCompat.startForegroundService(context, Intent(context, NightAlarm::class.java))
    }

    fun snooze(context: Context) {
        val until = System.currentTimeMillis() + SNOOZE_MINUTES * 60_000L
        store(context).edit().putLong("next", until).apply()
        Alarm.set(context, until)
    }
}

class LockedBootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        // Entsperrt stellt ihn der BootReceiver aus den Einstellungen.
        if (intent.action == Intent.ACTION_LOCKED_BOOT_COMPLETED && !context.unlocked) NightWatch.restore(context)
    }
}

/** Läutet mit dem eingebauten Ton: Vor dem Entsperren gibt es weder Senderliste noch Einstellungen. */
class NightAlarm : Service() {
    private val handler = Handler(Looper.getMainLooper())
    private var player: MediaPlayer? = null
    private var risen = 0

    private val rise = object : Runnable {
        override fun run() {
            val volume = alarmVolume(risen++)
            player?.setVolume(volume, volume)
            if (volume < 1f) handler.postDelayed(this, 1000)
        }
    }

    /** Wer entsperrt, ist wach. */
    private val unlocking = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) = stopSelf()
    }

    override fun onBind(intent: Intent?) = null

    override fun onCreate() {
        super.onCreate()
        ContextCompat.registerReceiver(this, unlocking, IntentFilter(Intent.ACTION_USER_UNLOCKED), ContextCompat.RECEIVER_NOT_EXPORTED)
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_SNOOZE -> { NightWatch.snooze(this); stopSelf() }
            ACTION_ALARM_OFF -> stopSelf()
            else -> ring()
        }
        return START_NOT_STICKY
    }

    private fun ring() {
        val type = if (Build.VERSION.SDK_INT >= 29) ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK else 0
        ServiceCompat.startForeground(this, 8, Alarm.nightNotice(this), type)
        if (player != null) return
        val sound = AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_ALARM).setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build()
        player = MediaPlayer.create(this, R.raw.alarm, sound, getSystemService(AudioManager::class.java).generateAudioSessionId())?.apply {
            isLooping = true
            setWakeMode(this@NightAlarm, PowerManager.PARTIAL_WAKE_LOCK)
        }
        rise.run()
        player?.start()
        // Ist niemand da, soll er nicht den ganzen Akku leeren.
        handler.postDelayed(::stopSelf, 30 * 60_000L)
    }

    override fun onDestroy() {
        handler.removeCallbacksAndMessages(null)
        unregisterReceiver(unlocking)
        player?.release()
        super.onDestroy()
    }
}
