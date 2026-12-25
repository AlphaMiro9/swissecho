package ch.swissecho

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import com.sun.net.httpserver.HttpServer
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import uniffi.swissecho.Kind
import java.io.File
import java.net.InetSocketAddress
import java.time.LocalDateTime

@RunWith(RobolectricTestRunner::class)
class LearningTest {
    private val context = ApplicationProvider.getApplicationContext<Context>()
    private val file = File(context.noBackupFilesDir, "taste.json")

    private fun wait(what: String, done: () -> Boolean) {
        repeat(100) { if (done()) return else Thread.sleep(30) }
        throw AssertionError(what)
    }

    @Test
    fun listeningIsKeptAndDeletingLeavesNothing() {
        val learning = Learning(context, context.settings)
        learning.heard(Kind.SHOW, "itunes:1", "Echo der Zeit", 30f)
        learning.save()
        wait("nicht gespeichert") { file.exists() }
        assertEquals("Echo der Zeit", Learning(context, context.settings).known.shows(moment()).single().name)
        learning.clear()
        wait("nicht gelöscht") { !file.exists() }
        // Auch ein späteres Speichern bringt nichts zurück.
        learning.save()
        Thread.sleep(200)
        assertFalse(file.exists())
        assertTrue(Learning(context, context.settings).known.isEmpty())
    }

    @Test
    fun switchedOffNothingIsLearnedOrUsed() {
        val learning = Learning(context, context.settings)
        learning.heard(Kind.STATION, "a", "", 100f)
        learning.switch(false)
        val before = learning.known.json()
        learning.heard(Kind.STATION, "a", "", 100f)
        learning.skipped("a")
        assertEquals(before, learning.known.json())
        assertTrue(learning.taste.isEmpty())
        learning.switch(true)
        assertFalse(learning.taste.isEmpty())
    }

    @Test
    fun damagedFileIsNoCrash() {
        file.writeText("{kaputt")
        assertTrue(Learning(context, context.settings).known.isEmpty())
        file.delete()
    }

    @Test
    fun morningStationLeadsInTheMorningOnly() {
        val learning = Learning(context, context.settings)
        val r = Repository(context, context.settings, learning)
        val station = r.all.first { it.name == "Radio SRF 3" }
        val morning = moment(LocalDateTime.of(2026, 12, 21, 7, 0))
        val night = moment(LocalDateTime.of(2026, 12, 21, 23, 0))
        assertFalse(station.id in r.forYou(morning, 14, listOf(station.id)).map { it.id })
        learning.known.listen(Kind.STATION, station.id, "", 90f, morning)
        assertEquals(station.id, r.forYou(morning, 14, listOf(station.id)).first().id)
        assertFalse(station.id in r.forYou(night, 14, listOf(station.id)).map { it.id })
        assertEquals(station.id, learning.taste.habit(morning))
        assertNull(learning.taste.habit(night))
    }

    @Test
    fun earCountsRealListeningOnly() {
        val heard = mutableListOf<Pair<String, Float>>()
        val skipped = mutableListOf<String>()
        val ear = Ear({ id, m -> heard += id to m }, { from, _ -> skipped += from })
        ear.update("a", true, 0)
        ear.update("b", true, 3_000) // durchgedreht
        ear.update("c", true, 30_000) // b nach 27 Sekunden weggeschaltet
        assertEquals(listOf("b"), skipped)
        ear.update("c", true, 120_000)
        assertTrue(heard.isEmpty())
        ear.update("c", true, 150_000)
        assertEquals(listOf("c" to 2f), heard)
        ear.update("c", false, 180_000)
        ear.update("c", false, 9_000_000) // Pause zählt nicht
        ear.update("c", true, 9_000_000)
        ear.update(null, false, 9_060_000)
        assertEquals(3.5f, heard.map { it.second }.sum(), 0.01f)
        // Anhalten ist kein Wegschalten.
        ear.update("d", true, 9_100_000)
        ear.update(null, false, 9_130_000)
        assertEquals(1, skipped.size)
    }

    private fun feed(times: List<String>) = "<rss><channel><title>T</title>" +
        times.joinToString("") { "<item><title>$it</title><pubDate>$it</pubDate><enclosure url=\"https://a/$it.mp3\"/></item>" } + "</channel></rss>"

    @Test
    fun newestEpisodesEvenWhenTheFeedStartsWithTheOldest() {
        val times = List(100) { "%d-01-01T00:00:00Z".format(1975 + it) }
        for (order in listOf(times, times.reversed())) {
            val list = Programme.parseFeed("x", feed(order.takeLast(100)).byteInputStream()).second
            assertEquals(40, list.size)
            assertEquals("2074-01-01T00:00:00Z", list.first().title)
        }
    }

    @Test
    fun feedsFollowRedirects() = runBlocking {
        val server = HttpServer.create(InetSocketAddress("127.0.0.1", 0), 0)
        val base = "http://127.0.0.1:${server.address.port}"
        server.createContext("/alt") { it.responseHeaders.add("Location", "/neu"); it.sendResponseHeaders(301, -1); it.close() }
        server.createContext("/kreis") { it.responseHeaders.add("Location", "/kreis"); it.sendResponseHeaders(302, -1); it.close() }
        server.createContext("/neu") {
            val body = feed(listOf("2026-12-01T00:00:00Z")).encodeToByteArray()
            it.sendResponseHeaders(200, body.size.toLong()); it.responseBody.use { o -> o.write(body) }
        }
        server.start()
        try {
            assertEquals(1, Programme.episodes(Show("$base/alt", "", "", ""))?.size)
            assertNull(Programme.episodes(Show("$base/kreis", "", "", "")))
        } finally {
            server.stop(0)
        }
    }

    @Test
    fun followedPodcastsBringNewEpisodesOnce() = runBlocking {
        val now = java.time.Instant.now()
        val body = feed(listOf(3L, 5, 6, 30).map { now.minusSeconds(it * 86_400).toString() }).encodeToByteArray()
        val server = HttpServer.create(InetSocketAddress("127.0.0.1", 0), 0)
        server.createContext("/") { it.sendResponseHeaders(200, body.size.toLong()); it.responseBody.use { o -> o.write(body) } }
        server.start()
        try {
            val show = Show("http://127.0.0.1:${server.address.port}/news", "T", "", "")
            val news = Podcasts.news(listOf(show), emptySet())
            assertEquals(2, news.size)
            // Gehörtes und Weggeräumtes macht der nächsten Folge Platz, Altes bleibt weg.
            assertEquals(1, Podcasts.news(listOf(show), news.map { it.second.key }.toSet()).size)
        } finally {
            server.stop(0)
        }
    }
}
