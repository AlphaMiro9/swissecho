package ch.swissecho.playback

/**
 * AAC-Streams bestehen aus Paketen ohne eindeutige Trennung: Auch mitten im Ton stehen Bytes, die
 * wie ein Paketanfang aussehen. Der Leser des Players glaubt dem ersten und bleibt sonst stumm hängen.
 * Darum gilt hier erst als Anfang, worauf zwei gleichartige Pakete genau folgen.
 */
object Adts {
    private val RATES = intArrayOf(96_000, 88_200, 64_000, 48_000, 44_100, 32_000, 24_000, 22_050, 16_000, 12_000, 11_025, 8_000, 7_350)

    /** Länge des Pakets, das bei [at] beginnt, oder 0. */
    private fun length(data: ByteArray, at: Int): Int {
        if (at + 6 > data.size || data[at] != 0xFF.toByte() || data[at + 1].toInt() and 0xF6 != 0xF0) return 0
        if (data[at + 2].toInt() shr 2 and 0xF >= RATES.size) return 0
        val size = (data[at + 3].toInt() and 3 shl 11) or (data[at + 4].toInt() and 0xFF shl 3) or (data[at + 5].toInt() and 0xFF shr 5)
        return if (size > 7) size else 0
    }

    /** Ob beide Pakete dasselbe Format angeben: Abtastrate, Profil und Kanäle. */
    private fun alike(data: ByteArray, a: Int, b: Int) = data[a + 1] == data[b + 1] && data[a + 2] == data[b + 2] &&
        data[a + 3].toInt() and 0xC0 == data[b + 3].toInt() and 0xC0

    /** Stelle des ersten echten Pakets oder -1, wenn [data] dafür nicht reicht. */
    fun start(data: ByteArray): Int {
        for (i in data.indices) {
            val second = i + (length(data, i).takeIf { it > 0 } ?: continue)
            val third = second + (length(data, second).takeIf { it > 0 } ?: continue)
            if (length(data, third) > 0 && alike(data, i, second) && alike(data, i, third)) return i
        }
        return -1
    }

    /** Bytes pro Sekunde Ton in [data] oder null. Senderangaben liegen oft weit daneben. */
    fun rate(data: ByteArray): Double? {
        val from = start(data)
        if (from < 0) return null
        var at = from
        var frames = 0
        while (true) {
            val size = length(data, at)
            if (size == 0) break
            at += size
            frames++
        }
        if (frames < 20) return null
        return (at - from).toDouble() * RATES[data[from + 2].toInt() shr 2 and 0xF] / (frames * 1024.0)
    }
}
