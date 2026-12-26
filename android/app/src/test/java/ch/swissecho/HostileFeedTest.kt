package ch.swissecho

import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Text
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.IOException
import java.io.InputStream
import java.time.OffsetDateTime
import java.time.format.DateTimeFormatter
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/** Feeds schreibt irgendwer im Netz; sie dürfen die App weder füllen noch abstürzen lassen. */
@RunWith(AndroidJUnit4::class)
class HostileFeedTest {
    @get:Rule
    val compose = createComposeRule()

    /** Erzeugt den Feed erst beim Lesen und zählt, wie viel davon geholt wurde. */
    private class Source(private val count: Int, private val end: String, private val piece: (Int) -> String) : InputStream() {
        var read = 0L
        private var next = 0
        private var part = "<rss><channel><title>S</title>".toByteArray()
        private var at = 0
        override fun read(): Int = ByteArray(1).let { if (read(it, 0, 1) < 0) -1 else it[0].toInt() and 0xFF }
        override fun read(b: ByteArray, off: Int, len: Int): Int {
            while (at >= part.size) {
                if (next > count) return -1
                part = (if (next == count) end else piece(next)).toByteArray()
                next++
                at = 0
            }
            val n = minOf(len, part.size - at)
            part.copyInto(b, off, at, at + n)
            at += n
            read += n
            return n
        }
    }

    private fun item(i: Int, notes: String = "") =
        "<item><title>$i</title><guid>$i</guid><pubDate>${OffsetDateTime.parse("2015-01-01T00:00:00Z").plusDays(i.toLong()).format(DateTimeFormatter.RFC_1123_DATE_TIME)}</pubDate>" +
            "<enclosure url=\"https://e.org/$i\"/><description>$notes</description></item>"

    private fun failure(source: Source, most: Long) = runCatching { Programme.parseFeed("x", Capped(source, most)) }.exceptionOrNull()

    @Test
    fun endlessFeedsAreCutOff() {
        val silent = Source(Int.MAX_VALUE, "") { "<item><title>ohne Ton</title></item>" }
        assertTrue("${failure(silent, 1_000_000)}", failure(silent, 1_000_000) != null)
        assertTrue("${silent.read}", silent.read < 3_000_000)
        val text = Source(Int.MAX_VALUE, "") { if (it == 0) "<item><description>x" else "x".repeat(1000) }
        assertTrue(failure(text, 1_000_000) != null)
        assertTrue("${text.read}", text.read < 1_100_000)
    }

    @Test
    fun capEndsAfterTheTimeToo() {
        val slow = Capped(ByteArray(10).inputStream(), 100, millis = -1)
        assertTrue(runCatching { slow.read(ByteArray(5)) }.exceptionOrNull() is IOException)
        assertEquals(10, Capped(ByteArray(10).inputStream(), 10).readBytes().size)
        assertTrue(runCatching { Capped(ByteArray(11).inputStream(), 10).readBytes() }.isFailure)
    }

    @Test
    fun oldestFirstStillFindsTheNewest() {
        val feed = Source(1500, "</channel></rss>") { item(it) }
        val list = Programme.parseFeed("x", feed, 8).second
        assertEquals((1499 downTo 1492).map { "$it" }, list.map { it.title })
    }

    @Test
    fun newestFirstStopsEarly() {
        val feed = Source(1500, "</channel></rss>") { item(1500 - it) }
        assertEquals((1500 downTo 1493).map { "$it" }, Programme.parseFeed("x", feed, 8).second.map { it.title })
        assertTrue("${feed.read}", feed.read < 100_000)
    }

    @Test
    fun brokenIdsAreNoCrash() = runBlocking {
        assertNull(Programme.episodes(Show("ohne Doppelpunkt", "", "", "")))
        val station = context().repository.all.first().copy(channel = "kaputt")
        assertNull(Programme.shows(station))
    }

    private fun context() = InstrumentationRegistry.getInstrumentation().targetContext

    @Test
    fun repeatedIdsBecomeUnique() {
        fun item(guid: String, file: String) = "<item><title>$file</title><guid>$guid</guid><enclosure url=\"https://e.org/$file\"/></item>"
        val xml = "<rss><channel>${item("gleich", "a")}${item("gleich", "b")}${item("gleich", "b")}${item("eigen", "c")}</channel></rss>"
        val list = Programme.parseFeed("x", xml.byteInputStream()).second
        assertEquals(listOf("a", "b", "c"), list.map { it.title })
        assertEquals(list.size, list.distinctBy { it.id }.size)
        compose.setContent { LazyColumn { items(list, key = { it.id }) { Text(it.title) } } }
        compose.onNodeWithText("b").assertExists()
    }
}
