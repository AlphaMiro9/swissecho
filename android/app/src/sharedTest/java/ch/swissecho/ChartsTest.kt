package ch.swissecho

import android.content.Context
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class ChartsTest {
    private val repository = InstrumentationRegistry.getInstrumentation().targetContext.let { context: Context -> context.repository }

    private fun entry(id: String, name: String, clicks: Int) =
        JSONObject().put("stationuuid", id).put("name", name).put("url_resolved", "https://x.invalid/$id").put("clickcount", clicks)

    /** Doppelte Einträge zählen zusammen, unbekannte Sender fallen weg. */
    @Test
    fun duplicatesAddUpAndUnknownIsIgnored() {
        val jazz = repository.all.first { it.name == "Radio Swiss Jazz" }
        val srf = repository.all.first { it.name == "Radio SRF 3" }
        val ids = Charts.rank(
            JSONArray(listOf(entry("a", "Gibt es nicht", 900), entry(jazz.id, "Radio Swiss Jazz (AAC 192)", 200), entry("b", "Radio SRF 3 (AAC 192)", 150), entry("c", "SRF 3", 60))),
            repository.all,
        )
        assertEquals(listOf(srf.id, jazz.id), ids)
    }

    @Test
    fun topicWithoutChartShowsOnlyActivePodcasts() {
        fun hit(id: Int, days: Long, feed: String = "https://x.invalid/$id") = JSONObject().put("collectionId", id).put("feedUrl", feed)
            .put("collectionName", "P$id").put("releaseDate", java.time.Instant.now().minus(java.time.Duration.ofDays(days)).toString())
        val text = JSONObject().put("results", JSONArray(listOf(hit(1, 2), hit(2, 400), hit(3, 5, ""), JSONObject()))).toString()
        assertEquals(listOf("itunes:1"), Podcasts.parseActive(text).map { it.id })
    }

    @Test
    fun podcastChartIsReadAndSurvivesStorage() {
        val image = "https://x.invalid/a.jpg/170x170bb.png"
        val entry = JSONObject().put("id", JSONObject().put("attributes", JSONObject().put("im:id", "7")))
            .put("im:name", JSONObject().put("label", "Echo der Zeit")).put("im:artist", JSONObject().put("label", "SRF"))
            .put("im:image", JSONArray(listOf(JSONObject().put("label", image))))
        val text = JSONObject().put("feed", JSONObject().put("entry", JSONArray(listOf(entry, JSONObject())))).toString()
        val shows = Podcasts.parseChart(text)
        assertEquals(listOf(Show("itunes:7", "Echo der Zeit", "SRF", "https://x.invalid/a.jpg/600x600bb.jpg")), shows)
        assertEquals(shows, Podcasts.fromJson(Podcasts.toJson(shows)))
        assertEquals(emptyList<Show>(), Podcasts.parseChart("""{"feed":{}}"""))
    }
}
