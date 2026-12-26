package ch.swissecho

import ch.swissecho.playback.Adts
import android.net.Uri
import android.os.SystemClock
import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DataSource
import androidx.media3.datasource.DataSpec
import androidx.media3.datasource.TransferListener
import ch.swissecho.playback.Timeshift
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import java.io.File
import java.util.concurrent.atomic.AtomicLong

@OptIn(UnstableApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], application = TestApp::class)
class TimeshiftTest {
    private val loaded = AtomicLong()

    /** Ein Sender, der so schnell liefert, wie man liest. */
    private inner class Flood(private val headers: Map<String, List<String>>) : DataSource {
        override fun addTransferListener(transferListener: TransferListener) = Unit
        override fun open(dataSpec: DataSpec) = C.LENGTH_UNSET.toLong()
        override fun getUri(): Uri = Uri.parse("http://sender")
        override fun getResponseHeaders() = headers
        override fun close() = Unit
        override fun read(buffer: ByteArray, offset: Int, length: Int): Int {
            loaded.addAndGet(length.toLong())
            return length
        }
    }

    /** Wartet, bis nichts mehr geladen wird oder [most] überschritten ist. */
    private fun settled(most: Long): Long {
        var last = -1L
        while (loaded.get() != last && loaded.get() <= most) {
            last = loaded.get()
            Thread.sleep(600)
        }
        return loaded.get()
    }

    @Test
    fun fastServerIsSlowedDownWithoutStarvingThePlayer() {
        val shift = Timeshift(File.createTempFile("live", ".bin"), { Flood(mapOf("icy-br" to listOf("192"))) })
        val reader = shift.source()
        reader.open(DataSpec(Uri.parse("http://sender")))
        val first = settled(8L shl 20)
        assertTrue("$first", first in (1L shl 20)..(1_100_000L))
        // Nach zehn Sekunden dürfen zehn Sekunden Ton dazukommen, nicht mehr.
        SystemClock.setCurrentTimeMillis(SystemClock.uptimeMillis() + 10_000)
        val second = settled(8L shl 20)
        assertTrue("$second", second - first in 200_000L..400_000L)
        // Was der Player braucht, bekommt er trotzdem ohne Warten.
        val buffer = ByteArray(8192)
        var got = 0L
        while (got < 4_000_000) got += reader.read(buffer, 0, buffer.size)
        assertEquals(true, loaded.get() >= got)
        shift.close()
    }

    @Test
    fun silentServerIsSlowedDownToo() {
        val shift = Timeshift(File.createTempFile("live", ".bin"), { Flood(mapOf("Content-Type" to listOf("audio/mpeg"))) })
        shift.source().open(DataSpec(Uri.parse("http://sender")))
        val first = settled(8L shl 20)
        assertTrue("$first", first in (1L shl 20)..(1_100_000L))
        shift.close()
    }

    /** Paket mit 48 kHz Stereo; mittendrin ein falscher Paketanfang mit 8 kHz und sechs Kanälen, wie er im Ton zufällig vorkommt. */
    private fun frame(number: Int) = ByteArray(512) { (number + it).toByte() }.also {
        header(0x4C, 0x80, 512).copyInto(it)
        header(0x6D, 0x80, 1900).copyInto(it, 200)
    }

    private fun header(second: Int, third: Int, size: Int) =
        listOf(0xFF, 0xF1, second, third or (size shr 11), size shr 3 and 0xFF, (size and 7 shl 5) or 0x1F, 0xFC).map(Int::toByte).toByteArray()

    private val sound = (0 until 400).map(::frame).reduce(ByteArray::plus)

    @Test
    fun soundStartsAtARealPacketOnly() {
        for (from in 1..1024) {
            val start = Adts.start(sound.copyOfRange(from, from + 4000))
            assertEquals("ab $from", 0, (from + start) % 512)
        }
        assertEquals(-1, Adts.start(ByteArray(3000) { it.toByte() }))
        assertEquals(-1, Adts.start(ByteArray(0)))
        // 512 Bytes je 1024 Töne bei 48 kHz.
        assertEquals(24_000.0, Adts.rate(sound.copyOfRange(300, 60_000))!!, 1.0)
    }

    /** Liefert [sound] am Stück und wartet dann wie ein Live-Sender. */
    private inner class Aac : DataSource {
        private var at = 0
        override fun addTransferListener(transferListener: TransferListener) = Unit
        override fun open(dataSpec: DataSpec) = C.LENGTH_UNSET.toLong()
        override fun getUri(): Uri = Uri.parse("http://sender")
        // Der Sender nennt eine zu kleine Bitrate; gesendet werden 192 kbit/s.
        override fun getResponseHeaders() = mapOf("Content-Type" to listOf("audio/aac"), "icy-br" to listOf("136"))
        override fun close() = Unit
        override fun read(buffer: ByteArray, offset: Int, length: Int): Int {
            while (at >= sound.size) Thread.sleep(50)
            val n = minOf(length, sound.size - at)
            sound.copyInto(buffer, offset, at, at + n)
            at += n
            return n
        }
    }

    @Test
    fun jumpingBackGoesTheFullWayAndLandsOnAPacket() {
        val shift = Timeshift(File.createTempFile("live", ".bin"), { Aac() })
        val spec = DataSpec(Uri.parse("http://sender"))
        val buffer = ByteArray(8192)
        for (back in listOf(2.03, 3.01, 1.507)) {
            val first = shift.source()
            first.open(spec)
            var got = 0
            while (got < 150_000) got += first.read(buffer, 0, minOf(buffer.size, 150_000 - got))
            // Gespielt sind 6,25 Sekunden; die Länge zählt nach dem Ton, nicht nach der Angabe des Senders.
            assertEquals(back, shift.jump(back, 6250, 136)!!, 0.01)
            first.close()
            val second = shift.source()
            second.open(spec)
            val n = second.read(buffer, 0, 1024)
            assertTrue(n > 7)
            assertEquals(0x4C, buffer[2].toInt())
            second.close()
            shift.close()
        }
    }
}
