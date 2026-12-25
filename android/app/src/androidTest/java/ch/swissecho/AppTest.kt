package ch.swissecho

import android.content.ComponentName
import android.content.Context
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isSelected
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipe
import androidx.media3.session.MediaBrowser
import androidx.media3.session.SessionToken
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import ch.swissecho.playback.PlaybackService
import com.google.common.util.concurrent.ListenableFuture
import java.util.concurrent.TimeUnit
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/** Läuft gegen ch.swissecho.debug, nie gegen die installierte App. */
@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
@RunWith(AndroidJUnit4::class)
class AppTest {
    init {
        ch.swissecho.visuals.motion = false
        ch.swissecho.playback.PlaybackService.castButton = false
    }

    @get:Rule
    val rule = createAndroidComposeRule<MainActivity>()
    private val context: Context = InstrumentationRegistry.getInstrumentation().targetContext
    private fun text(id: Int) = rule.activity.getString(id)

    @Before
    fun reset() {
        rule.runOnUiThread { context.settings.onboarded = true }
        rule.waitForIdle()
    }

    @Test
    fun languageLeadsStraightToFewFavoritesWithSrf() {
        val r = context.repository
        rule.runOnUiThread {
            r.favorites.toList().forEach(r::toggleFavorite)
            context.settings.onboarded = false
        }
        rule.onNodeWithText("Deutsch").performClick()
        rule.onNodeWithText("Radio SRF 3").assertIsDisplayed()
        rule.onNodeWithText(text(R.string.done)).assertIsDisplayed()
        assertTrue(r.favoriteStations().any { it.name == "Radio SRF 3" })
        assertEquals("DE", context.settings.region)
    }

    @Test
    fun everyRegionStartsWithSrfAndItsOwnStation() {
        val before = context.settings.region
        for (region in listOf("", "DE", "FR", "IT", "RM")) {
            context.settings.region = region
            val names = context.repository.starters().map { it.name }
            assertEquals(region, mapOf("FR" to 11)[region] ?: 10, names.size)
            assertTrue(region, "Radio SRF 3" in names.take(2))
        }
        context.settings.region = before
    }

    @Test
    fun everyStationHasAnIcon() {
        val r = context.repository
        for (s in r.all) {
            assertTrue(s.name, r.loadLogo(s).width >= 32)
            context.contentResolver.openInputStream(LogoProvider.uri(s))!!.use { assertEquals(s.name, 0x89, it.read()) }
        }
    }

    /** Ein Sender, der erst ablehnt und dann ständig abbricht, muss trotzdem weiterlaufen. */
    @Test
    fun reconnectsAfterErrorAndAfterStreamEnd() {
        val requests = java.util.concurrent.atomic.AtomicInteger()
        // Eine halbe Sekunde Stille als WAV.
        val sound = java.nio.ByteBuffer.allocate(44 + 8000).order(java.nio.ByteOrder.LITTLE_ENDIAN)
            .put("RIFF".toByteArray()).putInt(36 + 8000).put("WAVEfmt ".toByteArray()).putInt(16)
            .putShort(1).putShort(1).putInt(8000).putInt(16_000).putShort(2).putShort(16)
            .put("data".toByteArray()).putInt(8000).array()
        val server = java.net.ServerSocket(0, 50, java.net.InetAddress.getByName("127.0.0.1"))
        kotlin.concurrent.thread(isDaemon = true) {
            runCatching {
                while (true) {
                    server.accept().use { socket ->
                        val input = socket.getInputStream().bufferedReader()
                        while (!input.readLine().isNullOrEmpty()) Unit
                        val out = socket.getOutputStream()
                        if (requests.incrementAndGet() <= 5) {
                            out.write("HTTP/1.1 503 Weg\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".toByteArray())
                        } else {
                            out.write("HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: ${sound.size}\r\nConnection: close\r\n\r\n".toByteArray())
                            out.write(sound)
                        }
                    }
                }
            }
        }
        val vm = androidx.lifecycle.ViewModelProvider(rule.activity)[PlayerViewModel::class.java]
        val station = context.repository.customStation("Wackelsender", "http://127.0.0.1:${server.localPort}/a.wav")
        rule.waitUntil(20_000) {
            // Fünf Fehlschläge: mehr, als der Player von sich aus wiederholt.
            if (requests.get() == 0) rule.runOnUiThread { vm.tryStation(station) }
            Thread.sleep(300)
            requests.get() >= 6 && vm.playing
        }
        rule.waitUntil(10_000) { requests.get() >= 8 }
        rule.runOnUiThread { if (vm.playing || vm.buffering) vm.toggle() }
        server.close()
    }

    /** Die erste Adresse ist tot: der Ersatz muss von selbst einspringen. */
    @Test
    fun deadAddressFallsBackToAlternate() {
        val sound = ByteArray(80_000)
        val head = java.nio.ByteBuffer.allocate(44).order(java.nio.ByteOrder.LITTLE_ENDIAN)
            .put("RIFF".toByteArray()).putInt(36 + sound.size).put("WAVEfmt ".toByteArray()).putInt(16)
            .putShort(1).putShort(1).putInt(8000).putInt(16_000).putShort(2).putShort(16)
            .put("data".toByteArray()).putInt(sound.size).array()
        val server = java.net.ServerSocket(0, 50, java.net.InetAddress.getByName("127.0.0.1"))
        kotlin.concurrent.thread(isDaemon = true) {
            runCatching {
                while (true) server.accept().use { socket ->
                    val input = socket.getInputStream().bufferedReader()
                    val request = input.readLine().orEmpty()
                    while (!input.readLine().isNullOrEmpty()) Unit
                    val out = socket.getOutputStream()
                    if ("/gut" in request) {
                        out.write("HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: ${head.size + sound.size}\r\nConnection: close\r\n\r\n".toByteArray())
                        out.write(head + sound)
                    } else {
                        out.write("HTTP/1.1 404 Weg\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".toByteArray())
                    }
                }
            }
        }
        val vm = androidx.lifecycle.ViewModelProvider(rule.activity)[PlayerViewModel::class.java]
        val base = "http://127.0.0.1:${server.localPort}"
        val r = context.repository
        val own = r.customStation("Umzug", "$base/weg.wav").copy(alternates = listOf("$base/gut.wav"))
        // Als Letzter der Liste, wo der Austausch früher zum ersten Sender sprang.
        val list = r.all.take(3) + own
        rule.runOnUiThread { r.saveOwn(own) }
        try {
            rule.waitUntil(20_000) { rule.runOnUiThread { if (vm.station?.id != own.id) vm.play(own, list) }; Thread.sleep(300); vm.playing }
        } finally {
            rule.runOnUiThread { if (vm.playing || vm.buffering) vm.toggle(); r.clearOwn() }
            server.close()
        }
    }

    @Test
    fun backClosesPlayer() {
        val vm = androidx.lifecycle.ViewModelProvider(rule.activity)[PlayerViewModel::class.java]
        rule.runOnUiThread { vm.expanded = true }
        rule.onNodeWithContentDescription(text(R.string.close)).assertIsDisplayed()
        rule.runOnUiThread { rule.activity.onBackPressedDispatcher.onBackPressed() }
        rule.waitUntil(5000) { !vm.expanded }
        rule.onNodeWithText(text(R.string.for_you)).assertIsDisplayed()
    }

    @Test
    fun searchFindsStationDespiteTypo() {
        rule.onNodeWithContentDescription(text(R.string.discover)).performClick()
        rule.onNode(hasSetTextAction()).performTextInput("radio pilatsu")
        rule.waitUntil(5000) { rule.onAllNodesWithText("Radio Pilatus").fetchSemanticsNodes().isNotEmpty() }
    }

    @Test
    fun mapAndSettingsOpen() {
        rule.onNodeWithContentDescription(text(R.string.map)).performClick()
        rule.onNodeWithContentDescription(text(R.string.map_hint)).assertIsDisplayed()
        rule.onNodeWithContentDescription(text(R.string.home)).performClick()
        rule.waitUntil(5000) { runCatching { rule.onNodeWithContentDescription(text(R.string.settings)).assertIsDisplayed() }.isSuccess }
        rule.onNodeWithContentDescription(text(R.string.settings)).performClick()
        rule.onNodeWithText(text(R.string.alarm)).assertIsDisplayed()
    }

    @Test
    fun longPressRemovesFavorite() {
        val r = context.repository
        val before = r.groups
        val s = r.all.first { it.name == "Radio SRF 3" }
        rule.runOnUiThread { r.arrange(listOf(Group("", listOf(s.id)))) }
        rule.onNodeWithContentDescription(text(R.string.favorites)).performClick()
        rule.waitUntil(5000) { runCatching { rule.onNode(hasText(text(R.string.favorites)) and isSelected()).assertIsDisplayed() }.isSuccess }
        rule.onNode(hasText("Radio SRF 3") and hasClickAction() and hasAnyAncestor(hasTestTag("tabs"))).performTouchInput { longClick(durationMillis = 1200) }
        // Nur das Menü, der Sender darf dabei nicht starten.
        rule.waitForIdle()
        assertFalse(androidx.lifecycle.ViewModelProvider(rule.activity)[PlayerViewModel::class.java].expanded)
        rule.onNodeWithText(text(R.string.favorite_remove)).performClick()
        rule.waitForIdle()
        assertFalse(s.id in r.favorites)
        rule.runOnUiThread { r.arrange(before) }
    }

    /** Der Downloaddienst des Geräts holt eine kleine Datei; danach kommt sie ohne Netz vom Gerät. */
    @Test
    fun episodeDownloadsAndCanBeDeleted() {
        val downloads = context.downloads
        val entry = Started("https://raw.githubusercontent.com/anars/blank-audio/master/1-second-of-silence.mp3", "Stille", "Test", "", 1000)
        rule.runOnUiThread { downloads.start("test-stille", entry) }
        rule.waitUntil(40_000) { downloads.find("test-stille", "")?.done != false }
        val file = downloads.file(entry.url)
        assertTrue(file != null && file.length() > 1000)
        rule.runOnUiThread { downloads.remove(downloads.find("test-stille", "")!!) }
        rule.waitUntil(5000) { !file!!.exists() }
        assertTrue(downloads.find("test-stille", "") == null)
    }

    @Test
    fun startedEpisodeCanBeForgotten() = rule.runOnUiThread {
        val r = context.repository
        r.rememberStarted(Started("https://example.org/a.mp3", "Folge", "Podcast", "", 60_000, "itunes:1"))
        // Weiterhören nennt den Podcast nicht nochmals; er bleibt trotzdem bekannt.
        r.rememberStarted(Started("https://example.org/a.mp3", "Folge", "Podcast", "", 0))
        assertEquals("itunes:1", r.started.first().showId)
        r.forgetStarted("https://example.org/a.mp3")
        assertFalse(r.started.any { it.url == "https://example.org/a.mp3" })
    }

    @Test
    fun swipingChangesTabs() {
        // Oben auf der Seite, wo keine waagrechte Reihe liegt.
        fun swipe(left: Boolean) = rule.onNodeWithTag("tabs").performTouchInput {
            val (near, far) = width * 0.1f to width * 0.9f
            swipe(Offset(if (left) far else near, height * 0.05f), Offset(if (left) near else far, height * 0.05f), 200)
        }
        fun open(id: Int) = rule.waitUntil(5000) { runCatching { rule.onNode(hasText(text(id)) and isSelected()).assertIsDisplayed() }.isSuccess }
        open(R.string.home)
        swipe(true)
        open(R.string.discover)
        swipe(true)
        open(R.string.podcasts_tab)
        swipe(false)
        open(R.string.discover)
        rule.onNodeWithContentDescription(text(R.string.favorites)).performClick()
        open(R.string.favorites)
        // Die herausgezoomte Karte lässt das Wischen durch.
        swipe(false)
        open(R.string.map)
        swipe(false)
        open(R.string.podcasts_tab)
    }

    @Test
    fun playerHasLabelledControls() {
        val s = context.repository.all.first { it.name == "Radio SRF 3" }
        val vm = androidx.lifecycle.ViewModelProvider(rule.activity)[PlayerViewModel::class.java]
        rule.runOnUiThread { vm.open(s, listOf(s)) }
        rule.waitUntil(5000) { vm.station?.id == s.id && vm.expanded }
        rule.waitForIdle()
        for (id in listOf(R.string.close, R.string.favorite, R.string.record, R.string.timeline, R.string.sleep, R.string.more)) {
            rule.onNodeWithContentDescription(text(id)).assertIsDisplayed()
        }
        rule.onNodeWithContentDescription(text(R.string.more)).performClick()
        rule.onNodeWithText(text(R.string.equalizer)).performClick()
        rule.onNodeWithText(text(R.string.eq_bass)).performClick()
        rule.waitForIdle()
        assertTrue(context.settings.equalizer.startsWith("6"))
    }

    @Test
    fun backupRoundTripAndRejection() = rule.runOnUiThread {
        val r = context.repository
        val own = r.customStation("Testsender", "https://example.org/live.mp3")
        r.saveOwn(own)
        if (own.id !in r.favorites) r.toggleFavorite(own.id)
        r.arrange(r.groups + Group("Test", listOf(own.id)).let { g -> listOf(g) })
        r.arrange(r.groups.map { if (it.name == "Test") it.copy(ids = listOf(own.id)) else it.copy(ids = it.ids - own.id) })
        if (!r.isSaved("Band - Lied")) r.toggleSaved("Testsender", "Band - Lied")
        val saved = r.exportBackup()
        r.toggleSaved("Testsender", "Band - Lied")
        r.arrange(r.groups.filter { it.name != "Test" })
        r.clearOwn()
        assertFalse(own.id in r.favorites)
        assertTrue(r.importBackup(saved))
        assertEquals(listOf(own.id), r.groups.first { it.name == "Test" }.ids)
        assertTrue(r.isSaved("Band - Lied"))
        r.toggleSaved("Testsender", "Band - Lied")
        assertTrue(own.id in r.favorites)
        assertEquals("Testsender", r.station(own.id)?.name)
        assertFalse(r.importBackup("kein json"))
        assertFalse(r.importBackup(saved.replace("https:", "file:").replace("\\/", "/")))
        // Sicherungen der ersten Versionen kennen keine Gruppen.
        r.arrange(r.groups.filter { it.name != "Test" })
        val old = org.json.JSONObject(saved).apply { remove("groups"); remove("saved") }.toString()
        assertTrue(r.importBackup(old))
        assertTrue(own.id in r.groups.first().ids)
        r.toggleFavorite(own.id)
        r.clearOwn()
    }

    @Test
    fun historyIgnoresRepeatsAndStationName() = rule.runOnUiThread {
        val r = context.repository
        val s = r.all.first()
        r.clearHistory()
        listOf("Lied A", "LIED A", s.name, " ", "Lied B").forEach { r.addTitle(s, it) }
        assertEquals(listOf("Lied B", "Lied A"), r.history.map { it.title })
        r.clearHistory()
    }

    /** Derselbe Weg, den Android Auto nimmt. */
    @Test
    fun carCanBrowseAndSearch() {
        fun <T> ListenableFuture<T>.await(): T = get(10, TimeUnit.SECONDS)
        fun <T> main(block: () -> T): T {
            var result: T? = null
            InstrumentationRegistry.getInstrumentation().runOnMainSync { result = block() }
            return result!!
        }
        val token = SessionToken(context, ComponentName(context, PlaybackService::class.java))
        val browser = main { MediaBrowser.Builder(context, token).buildAsync() }.await()
        val folders = main { browser.getChildren("root", 0, 50, null) }.await().value!!
        assertTrue(folders.any { it.mediaId == "fav" })
        val top = main { browser.getChildren("top", 0, 50, null) }.await().value!!
        assertEquals(50, top.size)
        val art = top.firstNotNullOf { it.mediaMetadata.artworkUri }
        context.contentResolver.openInputStream(art)!!.use { assertTrue(it.read() >= 0) }
        // Ein angetippter Sender bekommt die Nachbarn seines Ordners für "vorheriger" und "nächster".
        main { browser.setMediaItem(top[20]) }
        rule.waitUntil(5000) { rule.runOnUiThread<Boolean> { browser.mediaItemCount == 31 && browser.hasNextMediaItem() && browser.hasPreviousMediaItem() } }
        assertEquals(top[20].mediaId, main { browser.currentMediaItem!!.mediaId })
        main { browser.clearMediaItems() }
        main { browser.search("Pilatus", null) }.await()
        val hits = main { browser.getSearchResult("Pilatus", 0, 10, null) }.await().value!!
        assertTrue(hits.any { it.mediaMetadata.station.toString().contains("Pilatus") })
        main { browser.release() }
    }
}
