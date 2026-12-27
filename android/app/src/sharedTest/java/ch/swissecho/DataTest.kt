package ch.swissecho

import android.net.Uri
import androidx.media3.common.C
import androidx.media3.datasource.DataSpec
import androidx.media3.datasource.DefaultHttpDataSource
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import ch.swissecho.playback.Timeshift
import java.io.File
import java.io.IOException
import java.net.InetAddress
import java.net.ServerSocket
import java.util.concurrent.atomic.AtomicInteger
import kotlin.concurrent.thread
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

private const val INTERVAL = 8192

/** Byte an Stelle [i] des erfundenen Tons; so ist jede Lücke und jede Verschiebung zu sehen. */
private fun tone(i: Long): Byte = (i * 31 + i / 251).toByte()

@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
@RunWith(AndroidJUnit4::class)
class DataTest {
    private val connections = AtomicInteger()
    private val server = ServerSocket(0, 50, InetAddress.getByName("127.0.0.1"))
    private val uri = Uri.parse("http://127.0.0.1:${server.localPort}/live")
    private val http = DefaultHttpDataSource.Factory().setConnectTimeoutMs(3000).setReadTimeoutMs(3000)
    private val file = File(InstrumentationRegistry.getInstrumentation().targetContext.cacheDir, "test.bin")

    /** Sendet alle 1000 Bytes einen Titelblock und bricht nach [drop] Bytes die erste Verbindung ab. */
    private fun serve(total: Long, drop: Long = Long.MAX_VALUE) = thread(isDaemon = true) {
        var at = 0L
        runCatching {
            while (true) {
                server.accept().use { socket ->
                    val input = socket.getInputStream().bufferedReader()
                    while (!input.readLine().isNullOrEmpty()) Unit
                    val first = connections.incrementAndGet() == 1
                    val out = socket.getOutputStream().buffered()
                    out.write("HTTP/1.1 200 OK\r\nContent-Type: audio/mpeg\r\nICY-MetaInt: 1000\r\nConnection: close\r\n\r\n".toByteArray())
                    var sent = 0
                    while (at < total && !(first && at >= drop)) {
                        out.write(tone(at++).toInt())
                        if (++sent % 1000 == 0) {
                            val title = "StreamTitle='T${at / 20_000}';".toByteArray()
                            val size = (title.size + 15) / 16
                            out.write(size)
                            out.write(title.copyOf(size * 16))
                        }
                    }
                    out.flush()
                    if (at >= total) Thread.sleep(20_000)
                }
            }
        }
    }

    @After
    fun stop() {
        server.close()
        file.delete()
    }

    private class Stream(shift: Timeshift, uri: Uri) {
        val source = shift.source()
        val length = source.open(DataSpec(uri))
        val titles = mutableListOf<String>()

        private fun exactly(n: Int): ByteArray {
            val out = ByteArray(n)
            var at = 0
            while (at < n) {
                val read = source.read(out, at, n - at)
                if (read < 0) throw IOException("Ende")
                at += read
            }
            return out
        }

        /** Liest [blocks] Abschnitte samt Titeln, wie es der Player tut. */
        fun read(blocks: Int): ByteArray {
            var all = ByteArray(0)
            repeat(blocks) {
                all += exactly(INTERVAL)
                val size = exactly(1)[0].toInt() and 0xFF
                if (size > 0) titles += exactly(size * 16).decodeToString().substringAfter('\'').substringBefore('\'')
            }
            return all
        }
    }

    private fun check(start: Long, data: ByteArray) {
        for (i in data.indices) if (data[i] != tone(start + i)) throw AssertionError("Byte ${start + i} falsch")
    }

    @Test
    fun jumpsBackAndForthWithoutGapsAndWithTitles() {
        serve(400_000)
        val shift = Timeshift(file, http)
        val first = Stream(shift, uri)
        assertEquals(C.LENGTH_UNSET.toLong(), first.length)
        assertEquals(INTERVAL.toString(), first.source.responseHeaders["icy-metaint"]!!.single())
        check(0, first.read(40))
        assertEquals("T0", first.titles.first())
        // 128 kbit/s sind 16 000 Byte pro Sekunde: 20 s gehört, davon 10 zurück.
        val moved = shift.jump(10.0, 20_000, 128)!!
        assertEquals(10.0, moved, 0.01)
        first.source.close()
        val second = Stream(shift, uri)
        check(160_000, second.read(10))
        assertTrue(second.titles.first() in listOf("T7", "T8"))
        assertEquals("Der Stream lief ohne neue Verbindung weiter", 1, connections.get())
        // Live setzt kurz vor dem Ende des Vorrats an und behält ihn.
        Thread.sleep(500)
        assertTrue(shift.live(128))
        second.source.close()
        val live = Stream(shift, uri)
        check(400_000 - 64_000, live.read(2))
        assertTrue(shift.started > 0)
        // Weiter zurück als vorhanden: an den Anfang.
        assertNotNull(shift.jump(1000.0, 1000, 128))
        live.source.close()
        val third = Stream(shift, uri)
        check(0, third.read(3))
        assertNull(shift.jump(5.0, 0, 128))
        shift.close()
    }

    @Test
    fun reconnectsWhileListenerIsBehind() {
        serve(600_000, drop = 300_000)
        val shift = Timeshift(file, http)
        val stream = Stream(shift, uri)
        check(0, stream.read(2))
        // Der Abbruch fällt in die Zeit, in der noch Vorrat da ist.
        val wait = System.currentTimeMillis() + 10_000
        while (connections.get() < 2 && System.currentTimeMillis() < wait) Thread.sleep(50)
        assertEquals(2, connections.get())
        check(2L * INTERVAL, stream.read(60))
        shift.close()
    }

    @Test
    fun ringOverwritesOldestAndReportsClose() {
        serve(900_000)
        val shift = Timeshift(file, http, 256L shl 10)
        val stream = Stream(shift, uri)
        Thread.sleep(1500)
        // Der Anfang ist überschrieben; es geht beim ältesten Vorrat weiter.
        val data = stream.read(5)
        val head = 900_000L - (256L shl 10)
        check(head, data.copyOfRange(0, INTERVAL))
        assertTrue(file.length() <= 256L shl 10)
        val closer = thread { Thread.sleep(300); shift.close() }
        val failure = runCatching { stream.read(1000) }.exceptionOrNull()
        assertTrue("$failure", failure is IOException)
        closer.join()
        assertEquals(0, file.length())
    }

    @Test
    fun readsPodcastFeed() {
        val xml = """<?xml version="1.0"?><rss xmlns:itunes="x"><channel><title>Morgenshow</title><description>&lt;b&gt;Das&lt;/b&gt; Beste</description>
            <image><url>https://e.org/k.jpg</url><title>Bild</title></image>
            <item><title>Alt</title><guid>1</guid><pubDate>Wed, 24 Dec 2025 23:00:00 GMT</pubDate><enclosure url="https://e.org/1.mp3"/><itunes:duration>90</itunes:duration></item>
            <item><title>Ohne Ton</title></item>
            <item><title><![CDATA[Neu & frisch]]></title><pubDate>Thu, 25 Dec 2025 23:00:00 GMT</pubDate><enclosure url="https://e.org/2.mp3"/><itunes:image href="https://e.org/2.jpg"/></item>
            </channel></rss>"""
        val (show, episodes) = Programme.parseFeed("https://e.org/f", xml.byteInputStream())
        assertEquals("Morgenshow", show.title)
        assertEquals("Das Beste", show.lead)
        assertEquals("https://e.org/k.jpg", show.image)
        assertEquals(listOf("Neu & frisch", "Alt"), episodes.map { it.title })
        assertEquals(listOf("https://e.org/2.jpg", "https://e.org/k.jpg"), episodes.map { it.image })
        assertEquals(90_000, episodes[1].duration)
    }

    @Test
    fun feedKeepsTheLongestNotes() {
        val item = "<item><title>A</title><description>Kurz</description><content:encoded><![CDATA[<p>Die ganze Geschichte</p>]]></content:encoded><itunes:summary>Mittel lang</itunes:summary><enclosure url=\"https://e.org/1.mp3\"/></item>"
        val (show, episodes) = Programme.parseFeed("https://e.org/f", "<rss><channel><title>S</title><description>Podcast</description>$item</channel></rss>".byteInputStream())
        assertEquals("Podcast", show.lead)
        assertEquals("<p>Die ganze Geschichte</p>", episodes.single().notes)
    }

    @Test
    fun aVideoIsFoundOnlyWhereThereIsAPicture() {
        fun video(about: String): String {
            val other = "<podcast:alternateEnclosure $about><podcast:source uri=\"https://e.org/v\"/></podcast:alternateEnclosure>"
            val item = "<item><title>A</title><enclosure url=\"https://e.org/1.mp3\" type=\"audio/mpeg\"/>$other</item>"
            return Programme.parseFeed("https://e.org/f", "<rss><channel>$item</channel></rss>".byteInputStream()).second.single().video
        }
        assertEquals("https://e.org/v", video("type=\"application/x-mpegURL\" height=\"1080\""))
        assertEquals("https://e.org/v", video("type=\"video/mp4\""))
        assertEquals("", video("type=\"application/x-mpegURL\""))
        assertEquals("", video("type=\"audio/opus\""))
    }

    /** Bis Version 0.3 lagen Favoriten als ungeordnete Menge vor. */
    @Test
    fun oldFavoritesAreKept() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val prefs = context.getSharedPreferences("swissecho", android.content.Context.MODE_PRIVATE)
        val groups = prefs.getString("groups", null)
        val old = prefs.getStringSet("favorites", null)
        val ids = context.repository.all.take(3).map { it.id }
        prefs.edit().remove("groups").putStringSet("favorites", ids.toSet()).commit()
        assertEquals(ids, Repository(context, context.settings, context.learning).favoriteStations().map { it.id })
        prefs.edit().putString("groups", groups).putStringSet("favorites", old).commit()
    }
}
