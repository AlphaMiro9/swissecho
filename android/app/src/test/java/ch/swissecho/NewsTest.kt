package ch.swissecho

import android.app.Notification
import android.app.NotificationManager
import android.app.job.JobInfo
import android.app.job.JobScheduler
import java.io.File
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf

/** Gemeldet wird nur, was seit der letzten Abfrage dazugekommen ist. */
@RunWith(RobolectricTestRunner::class)
class NewsTest {
    private val context = RuntimeEnvironment.getApplication()
    private val now = 1_800_000_000_000
    private val show = Show("https://a/feed", "Alpenfunk", "", "")
    private val file = File(context.noBackupFilesDir, "news.json")

    private fun episode(id: String, days: Int = 0) = Episode(id, "Folge $id", "", now - days * 86_400_000L, 0, "https://a/$id.mp3", "", "")
    private fun ids(known: Map<String, List<String>>, vararg found: Episode, seen: Set<String> = emptySet()) =
        unheard(known, mapOf(show to found.toList()), seen, now).first.map { it.second.id }

    @After
    fun clean() {
        file.delete()
        context.settings.news = true
        context.settings.wifiOnly = false
    }

    @Test
    fun onlyNewEpisodesCount() {
        val known = mapOf(show.id to listOf("1"))
        assertEquals("Frisch abonniert", emptyList<String>(), ids(emptyMap(), episode("1"), episode("2")))
        assertEquals(listOf("2"), ids(known, episode("2"), episode("1")))
        assertEquals("Vorher leer", listOf("2"), ids(mapOf(show.id to emptyList()), episode("2")))
        assertEquals("Schon gehört", emptyList<String>(), ids(known, episode("2"), seen = setOf("https://a/2.mp3")))
        assertEquals("Umgezogener Feed", emptyList<String>(), ids(known, episode("9", 8)))
        // War ein Server nicht erreichbar, bleibt sein Stand; der andere wächst nicht ohne Ende.
        val (_, next) = unheard(known + ("b" to listOf("7")), mapOf(show to List(60) { episode("n$it") }), emptySet(), now)
        assertEquals(listOf("7"), next["b"])
        assertEquals(40, next[show.id]!!.size)
    }

    @Test
    fun checkTellsOnceAndSurvivesBrokenState() = FakeFeeds().use { feeds ->
        val notices = shadowOf(context.getSystemService(NotificationManager::class.java))
        fun check() = runBlocking { assertTrue(News.check(context, feeds.shows, tell = true)) }
        check()
        assertEquals("Erstes Mal nur merken", 0, notices.size())
        // Als wäre die neuste Folge des ersten Podcasts erst jetzt erschienen.
        val newest = runBlocking { Programme.episodes(feeds.shows[0], Podcasts.LATEST)!!.first() }
        file.writeText(file.readText().replace("\"${newest.id}\"", "\"frueher\""))
        check()
        val shown = notices.allNotifications.first { it.flags and Notification.FLAG_GROUP_SUMMARY == 0 }
        assertEquals(feeds.shows[0].title, shown.extras.getCharSequence(Notification.EXTRA_TITLE).toString())
        assertEquals(newest.title, shown.extras.getCharSequence(Notification.EXTRA_TEXT).toString())
        assertEquals(ACTION_INBOX, shadowOf(shown.contentIntent).savedIntent.action)
        context.getSystemService(NotificationManager::class.java).cancelAll()
        check()
        assertEquals("Nicht zweimal", 0, notices.size())
        file.writeText("{kaputt")
        check()
        assertEquals(0, notices.size())
    }

    @Test
    fun backgroundWorkFollowsSettings() {
        val jobs = context.getSystemService(JobScheduler::class.java)
        @Suppress("DEPRECATION")
        fun network() = jobs.allPendingJobs.singleOrNull()?.networkType
        News.schedule(context, listOf(show))
        assertEquals(JobInfo.NETWORK_TYPE_ANY, network())
        context.settings.wifiOnly = true
        News.schedule(context, listOf(show))
        assertEquals(JobInfo.NETWORK_TYPE_UNMETERED, network())
        News.schedule(context, emptyList())
        assertEquals(null, network())
        context.settings.news = false
        News.schedule(context, listOf(show))
        assertEquals(null, network())
    }
}
