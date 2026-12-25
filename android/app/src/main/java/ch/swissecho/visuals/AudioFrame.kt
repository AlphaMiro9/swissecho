package ch.swissecho.visuals

import android.os.PowerManager
import android.provider.Settings
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import androidx.media3.common.util.UnstableApi
import ch.swissecho.playback.PcmTap
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import uniffi.swissecho.Analyzer
import uniffi.swissecho.Frame

/** Ein Bild der Animation: Zeit in Sekunden und Pegel aus dem Rust-Kern. */
class AudioFrame(
    val time: Float = 0f,
    val bass: Float = 0f,
    val mid: Float = 0f,
    val high: Float = 0f,
    val beat: Float = 0f,
)

/** Nur Tests schalten das aus: Die endlose Animation käme dort nie zur Ruhe. */
internal var motion = true

/**
 * Läuft nur, solange die Oberfläche sichtbar ist. Wird der Wert nur beim
 * Zeichnen gelesen, löst ein neues Bild keine Neukomposition aus.
 */
@androidx.annotation.OptIn(UnstableApi::class)
@Composable
fun rememberAudioFrame(playing: Boolean): State<AudioFrame> {
    val context = LocalContext.current
    val owner = LocalLifecycleOwner.current
    val frame = remember { mutableStateOf(AudioFrame()) }
    val isPlaying = rememberUpdatedState(playing)
    LaunchedEffect(owner) {
        val reduceMotion = Settings.Global.getFloat(
            context.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f,
        ) == 0f
        if (reduceMotion || !motion) {
            frame.value = AudioFrame()
            return@LaunchedEffect
        }
        val power = context.getSystemService(PowerManager::class.java)
        owner.lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) {
            // Gerechnet wird im Hintergrund, das Bild holt sich nur den neusten Stand.
            val levels = AtomicReference<Frame?>(null)
            launch(Dispatchers.Default) { listen(isPlaying::value, levels) }
            var last = 0L
            var time = frame.value.time
            while (true) {
                withFrameNanos { now ->
                    // Höchstens 60 Bilder pro Sekunde, auch auf 120-Hz-Anzeigen; sparsam oder ohne Ton 30.
                    val minimum = if (power.isPowerSaveMode || !isPlaying.value) 32_000_000L else 15_000_000L
                    if (last != 0L && now - last < minimum) return@withFrameNanos
                    if (last != 0L) time += ((now - last) / 1e9f).coerceAtMost(0.1f)
                    last = now
                    val data = levels.get()
                    // Ruhiges Atmen, wenn kein Ton anliegt (Pause, Casting).
                    frame.value = if (data == null) AudioFrame(time, 0.12f, 0.2f, 0.2f) else AudioFrame(time, data.bass, data.mid, data.high, data.beat)
                }
            }
        }
    }
    return frame
}

/** Zerlegt den hörbaren Ton laufend in Pegel, im Takt der Anzeige. */
@UnstableApi
private suspend fun listen(playing: () -> Boolean, levels: AtomicReference<Frame?>) {
    val pcm = ByteArray(2048)
    var analyzer: Analyzer? = null
    var rate = 0
    try {
        while (true) {
            if (rate != PcmTap.sampleRate) {
                rate = PcmTap.sampleRate
                analyzer?.close()
                analyzer = Analyzer(rate.toUInt())
            }
            val heard = playing() && PcmTap.read(pcm)
            levels.set(if (heard) analyzer?.analyze(pcm) else null)
            delay(if (heard) 16 else 100)
        }
    } finally {
        analyzer?.close()
    }
}
