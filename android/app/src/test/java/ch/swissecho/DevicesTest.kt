package ch.swissecho

import android.content.pm.PackageManager
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import ch.swissecho.playback.CLIP
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import uniffi.swissecho.SyncFile
import java.io.File

/** Was der Abgleich mit dem Computer aus dem Bestand liest und hineinschreibt. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "de-rCH-w411dp-h914dp")
class DevicesTest {
    init {
        ch.swissecho.visuals.motion = false
    }

    @get:Rule
    val rule = createAndroidComposeRule<MainActivity>()

    private val app get() = rule.activity.application as App
    private val repository get() = app.repository

    private fun started(url: String, position: Long) = JSONObject().put("url", url).put("title", "Folge").put("show", "Sendung")
        .put("show_id", "itunes:1").put("image", "").put("duration", 1_500_000).put("position", position)

    @Test
    fun theStockSurvivesTheRoundTrip() = rule.runOnUiThread {
        val (first, second) = repository.all.take(2).map { it.id }
        repository.toggleFavorite(first)
        repository.toggleFavorite(second)
        repository.saveOwn(repository.customStation("Mein Sender", "https://example.org/live"))
        repository.toggleSaved("Radio", "Interpret - Lied")
        repository.toggleFollow(Show("itunes:1", "Sendung", "", ""))
        repository.rememberStarted(Started("https://a/1.mp3", "Folge", "Sendung", "", 1_500_000, "itunes:1"))
        repository.rememberPosition(CLIP + "https://a/1.mp3", 700_000, 1_500_000)
        app.settings.region = "RM"
        app.settings.genres = setOf("Rock", "Klassik")
        val before = repository.shared()
        repository.share(before)
        assertEquals(before, repository.shared())
        assertEquals(700_000L, JSONObject(before).getJSONArray("started").getJSONObject(0).getLong("position"))
    }

    @Test
    fun changesFromTheComputerArrive() = rule.runOnUiThread {
        val station = repository.all.first().id
        repository.toggleFavorite(station)
        repository.rememberStarted(Started("https://a/1.mp3", "Folge", "Sendung", "", 1_500_000, "itunes:1"))
        repository.rememberPosition(CLIP + "https://a/1.mp3", 700_000, 1_500_000)
        val changed = JSONObject(repository.shared())
            .put("groups", JSONArray().put(JSONObject().put("name", "").put("ids", JSONArray())))
            .put("started", JSONArray().put(started("https://a/2.mp3", 90_000)))
            .put("region", "FR")
        repository.share(changed.toString())
        assertTrue(station !in repository.favorites)
        assertEquals(listOf("https://a/2.mp3"), repository.started.map { it.url })
        assertEquals(90_000L, repository.position(CLIP + "https://a/2.mp3"))
        // Mit der Folge geht auch ihre Stelle.
        assertEquals(0L, repository.position(CLIP + "https://a/1.mp3"))
        assertEquals("FR", app.settings.region)
    }

    /** Ein Link im Browser darf nie von selbst verbinden. */
    @Test
    fun aLinkAsksFirst() {
        rule.runOnUiThread { app.settings.onboarded = true }
        val link = CONNECT_LINK + "1/abc/def"
        rule.runOnUiThread { app.devices.invitation = link }
        rule.onNodeWithText(rule.activity.getString(R.string.connect_confirm)).assertExists()
        rule.onNodeWithText(rule.activity.getString(R.string.connect_go)).assertIsEnabled()
        assertTrue(app.devices.view.devices.isEmpty() && !app.devices.view.busy)
        rule.runOnUiThread { app.devices.invitation = null }
        rule.onNodeWithText(rule.activity.getString(R.string.connect_confirm)).assertDoesNotExist()
        assertNull(app.devices.invitation)
    }

    /** Mit Kamera ist der Scanner der erste Weg, ohne sie bleibt der Link. */
    @Test
    fun scanningComesFirstWhereThereIsACamera() {
        fun button(id: Int) = rule.onNodeWithText(rule.activity.getString(id))
        val features = org.robolectric.Shadows.shadowOf(rule.activity.packageManager)
        rule.runOnUiThread { app.settings.onboarded = true }
        features.setSystemFeature(PackageManager.FEATURE_CAMERA_ANY, false)
        rule.runOnUiThread { app.devices.invitation = "" }
        button(R.string.connect_scan).assertDoesNotExist()
        button(R.string.connect_go).assertIsNotEnabled()
        rule.runOnUiThread { app.devices.invitation = null }
        rule.waitForIdle()
        features.setSystemFeature(PackageManager.FEATURE_CAMERA_ANY, true)
        rule.runOnUiThread { app.devices.invitation = "" }
        button(R.string.connect_scan).assertIsEnabled()
        // Wer lieber den Link einfügt, sieht nur noch diesen Weg.
        button(R.string.connect_paste).performTextInput(CONNECT_LINK + "1/abc/def")
        button(R.string.connect_scan).assertDoesNotExist()
        button(R.string.connect_go).assertIsEnabled()
        rule.runOnUiThread { app.devices.invitation = null }
    }

    /** Beim ersten Start richtet man ein, beim zweiten kommt der Vorschlag, danach nie mehr. */
    @Test
    fun pairingIsOfferedOnce() {
        val title = rule.onNodeWithText(rule.activity.getString(R.string.pair_title))
        rule.waitForIdle()
        rule.runOnUiThread { app.settings.onboarded = true }
        title.assertDoesNotExist()
        rule.activityRule.scenario.recreate()
        title.assertExists()
        rule.onNodeWithText(rule.activity.getString(R.string.pair_no)).performClick()
        title.assertDoesNotExist()
        rule.activityRule.scenario.recreate()
        title.assertDoesNotExist()
    }

    /** Geladene Folgen kommen vom Computer als fertige Datei an, genau einmal, und gehen so wieder hinaus. */
    @Test
    fun episodesArriveAsFiles() {
        val part = File(app.cacheDir, "kommt.teil").apply { writeText("Folge") }
        val entry = entryJson(Started("https://a/9.mp3", "Neun", "Sendung", "", 1_500_000, "itunes:1")).toString()
        val file = SyncFile("", 5u, "neun", entry)
        repeat(2) {
            assertTrue(app.devices.receive(file, part.path))
            rule.waitForIdle()
        }
        val got = app.downloads.all.single { it.id == "neun" }
        assertTrue(got.done)
        assertEquals("Folge", app.downloads.file("https://a/9.mp3")!!.readText())
        val offered = app.downloads.files().single()
        assertEquals("neun" to 5uL, offered.id to offered.size)
        assertEquals("https://a/9.mp3", JSONObject(offered.entry!!).getString("url"))
        rule.runOnUiThread { app.downloads.remove(got) }
        assertTrue(app.downloads.files().isEmpty())
    }
}
