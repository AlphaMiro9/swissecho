package ch.swissecho.playback

import android.media.audiofx.Equalizer
import android.util.Log
import kotlin.math.ln

/** Mittenfrequenzen der fünf Regler in Hertz. */
val BANDS = listOf(60, 230, 910, 3600, 14_000)
const val MAX_GAIN = 10f

/** Liest gespeicherte Reglerwerte; Unlesbares gilt als neutral. */
fun parseGains(text: String): List<Float> {
    val values = text.split(',').map { it.toFloatOrNull()?.takeIf(Float::isFinite) ?: 0f }
    return List(BANDS.size) { values.getOrElse(it) { 0f }.coerceIn(-MAX_GAIN, MAX_GAIN) }
}

/** Verstärkung bei [hz], zwischen den Reglern auf logarithmischer Skala gemittelt. */
fun gainAt(gains: List<Float>, hz: Float): Float {
    if (hz <= BANDS.first()) return gains.first()
    if (hz >= BANDS.last()) return gains.last()
    val i = BANDS.indexOfLast { it <= hz }
    val t = ln(hz / BANDS[i]) / ln(BANDS[i + 1].toFloat() / BANDS[i])
    return gains[i] + (gains[i + 1] - gains[i]) * t
}

/** Klangregler des Geräts. Anzahl und Lage der Bänder bestimmt der Hersteller. */
class Tone(session: Int) {
    private val effect = runCatching { Equalizer(0, session) }
        .onFailure { Log.w("SwissEcho", "Kein Equalizer: ${it.message}") }
        .getOrNull()

    fun apply(gains: List<Float>) {
        val eq = effect ?: return
        runCatching {
            val (low, high) = eq.bandLevelRange.let { it[0].toInt() to it[1].toInt() }
            for (band in 0 until eq.numberOfBands) {
                val hz = eq.getCenterFreq(band.toShort()) / 1000f
                val level = (gainAt(gains, hz) * 100).toInt().coerceIn(low, high)
                eq.setBandLevel(band.toShort(), level.toShort())
            }
            eq.enabled = gains.any { it != 0f }
        }.onFailure { Log.w("SwissEcho", "Equalizer: ${it.message}") }
    }

    fun release() {
        effect?.release()
    }
}
