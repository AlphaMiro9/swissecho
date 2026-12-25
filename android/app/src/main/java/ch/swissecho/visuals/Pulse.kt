package ch.swissecho.visuals

import kotlin.math.pow
import kotlin.math.exp

/**
 * Macht aus einem Pegel einen sichtbaren Ausschlag von 0 bis 1. Radiomusik ist stark verdichtet und
 * schwankt kaum; darum zählt nicht der Pegel, sondern seine Lage zwischen leise und laut der letzten Sekunden.
 * Der volle Ausschlag gehört aber den kräftigen Schlägen lauter Musik: Mittleres wird abgeflacht, Leises
 * bleibt klein. Die Werte sind an Aufnahmen von Pop, Klassik und Jazz abgeglichen.
 */
class Pulse(private val attack: Float, private val release: Float) {
    private var low = 1f
    private var high = 0f
    var value = 0f
        private set

    /** [seconds] seit dem letzten Bild; das Ergebnis hängt so nicht von der Bildrate ab. */
    fun step(level: Float, seconds: Float): Float {
        val dt = seconds.coerceIn(0f, 0.1f)
        fun toward(from: Float, to: Float, time: Float) = from + (to - from) * (1f - exp(-dt / time))
        low = if (level < low) level else toward(low, level, 3f)
        high = if (level > high) level else toward(high, level, 6f)
        // Mindestspanne, damit Rauschen und Stille nicht aufgeblasen werden.
        val place = ((level - low) / (high - low).coerceAtLeast(0.16f)).coerceIn(0f, 1f)
        val target = place.pow(1.7f) * (high / 0.35f).coerceAtMost(1f)
        value = toward(value, target, if (target > value) attack else release)
        return value
    }
}
