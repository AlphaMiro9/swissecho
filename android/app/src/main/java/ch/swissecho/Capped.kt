package ch.swissecho

import android.os.SystemClock
import java.io.FilterInputStream
import java.io.IOException
import java.io.InputStream

/** Antwort eines fremden Servers: bricht ab, wenn sie grösser als [most] Bytes wird oder länger als [millis] dauert. */
class Capped(input: InputStream, private val most: Long, millis: Long = 60_000) : FilterInputStream(input) {
    private var count = 0L
    private val end = SystemClock.elapsedRealtime() + millis

    private fun counted(n: Int): Int {
        if (n > 0) count += n
        if (count > most) throw IOException("Antwort zu gross")
        if (SystemClock.elapsedRealtime() > end) throw IOException("Antwort dauert zu lange")
        return n
    }

    override fun read(): Int = super.read().also { if (it >= 0) counted(1) }
    override fun read(b: ByteArray, off: Int, len: Int): Int = counted(super.read(b, off, len))
    override fun skip(n: Long): Long = 0
    override fun markSupported() = false
}
