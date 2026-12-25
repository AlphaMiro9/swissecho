package ch.swissecho.playback

import androidx.media3.common.C
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.audio.TeeAudioProcessor
import java.nio.ByteBuffer
import java.nio.ByteOrder

/**
 * Ringpuffer mit dem abgespielten Ton in Mono. Der Audio-Thread schreibt ohne
 * Speicherzuteilung, die Oberfläche liest für die Visualisierung.
 */
@UnstableApi
object PcmTap : TeeAudioProcessor.AudioBufferSink {
    private const val CAPACITY = 1 shl 17
    private const val WINDOW = 1024
    private val ring = ShortArray(CAPACITY)
    private var written = 0L
    private var writtenAt = 0L
    private var channels = 2
    private var encoding = C.ENCODING_PCM_16BIT

    @Volatile
    var sampleRate = 44100
        private set

    @Synchronized
    override fun flush(sampleRateHz: Int, channelCount: Int, encoding: Int) {
        sampleRate = sampleRateHz
        channels = channelCount.coerceAtLeast(1)
        this.encoding = encoding
        written = 0
        ring.fill(0)
    }

    @Synchronized
    override fun handleBuffer(buffer: ByteBuffer) {
        if (encoding != C.ENCODING_PCM_16BIT) return
        writtenAt = System.nanoTime()
        val data = buffer.asReadOnlyBuffer().order(ByteOrder.nativeOrder())
        while (data.remaining() >= 2 * channels) {
            var sum = 0
            for (i in 0 until channels) sum += data.short
            val mono = sum / channels
            ring[(written++ % CAPACITY).toInt()] = mono.toShort()
        }
    }

    /**
     * Füllt [out] (2048 Byte, little-endian) mit dem Ausschnitt, der ungefähr
     * jetzt hörbar ist: der Ton läuft dem Lautsprecher um den Ausgabepuffer voraus.
     */
    @Synchronized
    fun read(out: ByteArray): Boolean {
        val end = written - (sampleRate * 2 / 5)
        // Kommt nichts mehr (Chromecast, Funkloch), nicht auf altem Ton stehen bleiben.
        if (end < WINDOW || System.nanoTime() - writtenAt > 1_000_000_000L) return false
        for (i in 0 until WINDOW) {
            val v = ring[((end - WINDOW + i) % CAPACITY).toInt()].toInt()
            out[2 * i] = v.toByte()
            out[2 * i + 1] = (v shr 8).toByte()
        }
        return true
    }
}
