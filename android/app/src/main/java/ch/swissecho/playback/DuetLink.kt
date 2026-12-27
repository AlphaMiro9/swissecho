package ch.swissecho.playback

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioTimestamp
import android.media.AudioTrack
import android.net.wifi.WifiManager
import android.os.Process
import android.util.Log
import androidx.core.content.ContextCompat
import kotlin.concurrent.thread
import uniffi.swissecho.CastMedia
import uniffi.swissecho.CastPhase
import uniffi.swissecho.CastStatus
import uniffi.swissecho.DuetNow
import uniffi.swissecho.SyncDuet

/** So viel Ton geht auf einmal an den Lautsprecher. */
private const val STEP_MS = 10

/** So oft wird nachgesehen, wo der Lautsprecher wirklich ist; öfter schwankt die Antwort nur. */
private const val LOOK_NS = 500_000_000L

/**
 * Computer und Handy spielen zugleich: Der Computer schickt den Ton, hier klingt er im selben Moment. Was der Nutzer am
 * Handy drückt, tut der Computer. Den Zeitpunkt rechnet der Rust-Kern aus.
 */
class DuetLink(private val context: Context, private val duet: SyncDuet, private val onStatus: (CastStatus) -> Unit) : OutputLink {
    private val audio = context.getSystemService(AudioManager::class.java)

    @Volatile private var closed = false

    /** Ob beim Computer gerade Ton läuft. */
    @Volatile private var sounding = false

    /** Ein Anruf oder eine andere App braucht den Lautsprecher; der Computer spielt weiter. */
    @Volatile private var hushed = false

    private var focused = false
    private var reports = 0uL
    private var listening = false

    private val attributes = AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build()
    private val focus = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN).setAudioAttributes(attributes).setOnAudioFocusChangeListener { change ->
        hushed = change != AudioManager.AUDIOFOCUS_GAIN
        // Für immer verloren: Beim nächsten Weiterspielen wird neu gefragt.
        if (change == AudioManager.AUDIOFOCUS_LOSS) focused = false
    }.build()

    /** Kopfhörer ausgesteckt: Niemand will, dass es plötzlich aus dem Handy schallt. */
    private val unplugged = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) = duet.pause()
    }

    /** Ohne das legt sich das WLAN zwischendurch schlafen, und der Ton kommt in Schüben. */
    private val wifi = context.getSystemService(WifiManager::class.java)
        .createWifiLock(WifiManager.WIFI_MODE_FULL_LOW_LATENCY, "SwissEcho:duett").apply { setReferenceCounted(false) }

    init {
        thread(name = "duett") { run() }
    }

    fun heard(now: DuetNow) {
        if (closed) return
        val playing = now.phase == CastPhase.PLAYING
        if (playing && !focused) {
            focused = audio.requestAudioFocus(focus) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED
            hushed = !focused
        }
        if (playing != listening) {
            listening = playing
            if (playing) {
                ContextCompat.registerReceiver(context, unplugged, IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY), ContextCompat.RECEIVER_NOT_EXPORTED)
                wifi.acquire()
            } else {
                rest()
            }
        }
        sounding = playing
        onStatus(CastStatus(now.phase, now.position, ++reports, now.duration, 1.0, 1.0, false, true))
    }

    private fun rest() {
        runCatching { context.unregisterReceiver(unplugged) }
        if (wifi.isHeld) wifi.release()
    }

    override fun load(media: CastMedia) = duet.load(media)
    override fun play() = duet.play()
    override fun pause() = duet.pause()
    override fun stop() = duet.stop()
    override fun seek(seconds: Double) = duet.seek(seconds)
    override fun speed(rate: Double) = duet.speed(rate)

    // Jedes Gerät behält seine eigene Lautstärke.
    override fun volume(level: Double) = Unit
    override fun mute(muted: Boolean) = Unit

    override fun close() {
        if (closed) return
        closed = true
        if (listening) rest()
        audio.abandonAudioFocusRequest(focus)
        duet.end()
    }

    private fun run() {
        Process.setThreadPriority(Process.THREAD_PRIORITY_URGENT_AUDIO)
        while (!closed) {
            val rate = duet.rate().toInt()
            if (rate == 0 || !sounding || hushed) {
                Thread.sleep(20)
                continue
            }
            try {
                play(rate)
            } catch (e: RuntimeException) {
                // Etwa wenn der Kopfhörer im falschen Moment verschwindet: gleich nochmals.
                Log.w("SwissEcho", "Gemeinsam spielen", e)
                Thread.sleep(500)
            }
        }
    }

    private fun play(rate: Int) {
        val format = AudioFormat.Builder().setSampleRate(rate).setChannelMask(AudioFormat.CHANNEL_OUT_STEREO).setEncoding(AudioFormat.ENCODING_PCM_16BIT).build()
        val least = AudioTrack.getMinBufferSize(rate, AudioFormat.CHANNEL_OUT_STEREO, AudioFormat.ENCODING_PCM_16BIT)
        val step = rate * STEP_MS / 1000
        val track = AudioTrack.Builder().setAudioAttributes(attributes).setAudioFormat(format).setBufferSizeInBytes(maxOf(2 * least, 8 * step * 4)).build()
        try {
            track.play()
            val stamp = AudioTimestamp()
            var known = false
            var looked = 0L
            var written = 0L
            while (!closed && sounding && !hushed && duet.rate().toInt() == rate) {
                val now = System.nanoTime()
                if (now - looked > LOOK_NS || !known) {
                    looked = now
                    known = track.getTimestamp(stamp) && stamp.framePosition > 0
                }
                val heard = if (known) stamp.framePosition + (now - stamp.nanoTime) * rate / 1_000_000_000 else track.playbackHeadPosition.toLong()
                val sound = duet.sound(step.toUInt(), (written - heard) * 1_000_000 / rate)
                val count = track.write(sound, 0, sound.size)
                check(count >= 0) { "AudioTrack $count" }
                written += count / 4
            }
            track.pause()
            track.flush()
        } finally {
            track.release()
        }
    }
}
