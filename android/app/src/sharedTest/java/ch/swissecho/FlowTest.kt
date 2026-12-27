package ch.swissecho

import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.assertIsNotFocused
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.onAllNodesWithTag
import android.content.Context
import androidx.activity.BackEventCompat
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.unit.dp
import ch.swissecho.ui.LiveBar
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasScrollToNodeAction
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isSelected
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipe
import androidx.compose.ui.test.swipeLeft
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/** Bedienabläufe; laufen auf dem Handy und mit Robolectric auch ohne Gerät. */
@RunWith(AndroidJUnit4::class)
class FlowTest {
    init {
        ch.swissecho.visuals.motion = false
    }

    @get:Rule
    val rule = createAndroidComposeRule<MainActivity>()
    private val context: Context = InstrumentationRegistry.getInstrumentation().targetContext
    private fun text(id: Int) = rule.activity.getString(id)

    @Before
    fun reset() {
        rule.runOnUiThread { context.settings.onboarded = true; context.settings.pairingOffered = true }
        rule.waitForIdle()
    }

    @Test
    fun genreFromHomeClearsOldSearch() {
        rule.onNodeWithContentDescription(text(R.string.discover)).performClick()
        rule.onNode(hasSetTextAction()).performTextInput("xqzxqz")
        rule.waitUntil(5000) { rule.onAllNodesWithText(text(R.string.search_empty)).fetchSemanticsNodes().isNotEmpty() }
        rule.onNodeWithContentDescription(text(R.string.home)).performClick()
        val genre = context.repository.all.flatMap { it.genres }.groupingBy { it }.eachCount().maxBy { it.value }.key
        rule.onNodeWithTag("home").performScrollToNode(hasText(genre) and hasClickAction())
        // Nach dem Rollen kann die Karte noch unter der schwebenden Leiste liegen.
        rule.onNode(hasText(genre) and hasClickAction()).performSemanticsAction(SemanticsActions.OnClick)
        // Der Seitenwechsel ist animiert; erst danach zählt, was dasteht.
        rule.waitUntil(15000) { runCatching { rule.onNode(hasSetTextAction()).assertIsDisplayed() }.isSuccess }
        rule.onNodeWithText("xqzxqz").assertDoesNotExist()
        rule.onNodeWithText(text(R.string.search_empty)).assertDoesNotExist()
        assertTrue(rule.onAllNodesWithText(genre, substring = true).fetchSemanticsNodes().isNotEmpty())
    }

    @Test
    fun searchIsReadyToTypeFromBarAndMap() {
        fun ready() = rule.waitUntil(5000) { runCatching { rule.onNode(hasSetTextAction()).assertIsFocused() }.isSuccess }
        rule.onNodeWithContentDescription(text(R.string.discover)).performClick()
        ready()
        rule.onNodeWithContentDescription(text(R.string.map)).performClick()
        rule.waitUntil(5000) { rule.onAllNodes(hasSetTextAction()).fetchSemanticsNodes().isEmpty() }
        rule.onNodeWithContentDescription(text(R.string.search)).performClick()
        ready()
    }

    /** Der Griff am Rand führt bis ganz ans Ende der Liste und schliesst die Tastatur. */
    @Test
    fun scrollThumbReachesTheEndAndHidesKeyboard() {
        rule.onNodeWithContentDescription(text(R.string.discover)).performClick()
        rule.waitUntil(5000) { runCatching { rule.onNode(hasSetTextAction()).assertIsFocused() }.isSuccess }
        rule.waitUntil(5000) { rule.onAllNodesWithTag("scroll").fetchSemanticsNodes().isNotEmpty() }
        val first = rule.onNodeWithTag("scroll").fetchSemanticsNode().boundsInRoot.top
        rule.onNodeWithTag("scroll").performTouchInput { swipe(center, center + Offset(0f, 5000f), 600) }
        rule.waitForIdle()
        rule.onNode(hasSetTextAction()).assertIsNotFocused()
        assertTrue(rule.onNodeWithTag("scroll").fetchSemanticsNode().boundsInRoot.top > first + 100)
        val range = rule.onNodeWithTag("results").fetchSemanticsNode().config[SemanticsProperties.VerticalScrollAxisRange]
        assertTrue("${range.value()} von ${range.maxValue()}", range.value() >= range.maxValue() * 0.97f)
    }

    /** Egal wie heftig man wischt: Am Ende steht genau ein Sender in der Mitte, und er spielt. */
    @Test
    fun dialAlwaysStopsCentred() {
        val vm = androidx.lifecycle.ViewModelProvider(rule.activity)[PlayerViewModel::class.java]
        rule.runOnUiThread { vm.expanded = true }
        val dial = rule.onNodeWithTag("dial")
        for (millis in listOf(40L, 60L, 90L, 150L, 400L, 40L)) {
            dial.performTouchInput { swipeLeft(durationMillis = millis) }
            // Ein zweiter, abgebrochener Wisch mitten in der Bewegung.
            dial.performTouchInput { swipe(center, center + Offset(37f, 0f), 30) }
            rule.waitForIdle()
            Thread.sleep(700)
            rule.waitForIdle()
            val box = dial.fetchSemanticsNode().boundsInRoot
            val chosen = rule.onNode(isSelected() and hasAnyAncestor(hasTestTag("dial"))).fetchSemanticsNode().boundsInRoot
            assertEquals("nach $millis ms", box.center.x, chosen.center.x, 3f)
        }
        rule.runOnUiThread { if (vm.playing || vm.buffering) vm.toggle() }
    }

    /** Live steht der Griff ganz rechts: Auch wer daneben oder auf «Live» ansetzt, spult zurück; Antippen führt zu Live. */
    @Test
    fun rewindStartsBesideTheBarAndOnLive() {
        val sought = mutableListOf<Int>()
        var shift by mutableIntStateOf(0)
        rule.runOnUiThread {
            rule.activity.setContentView(ComposeView(rule.activity).apply {
                setContent { MaterialTheme { Box(Modifier.padding(top = 200.dp)) { LiveBar(600, shift, { sought += it; shift = it }) } } }
            })
        }
        val bar = rule.onNodeWithContentDescription(text(R.string.timeline))
        val edge = bar.fetchSemanticsNode().boundsInRoot
        val pill = rule.onNodeWithText(text(R.string.live)).fetchSemanticsNode().boundsInRoot
        val starts = listOf(edge.right - 10, edge.right + 1, (edge.right + pill.left) / 2, pill.left + 2, pill.center.x, pill.right - 2)
        for (x in starts) {
            sought.clear()
            rule.runOnUiThread { shift = 0 }
            rule.waitForIdle()
            rule.onRoot().performTouchInput { swipe(Offset(x, edge.center.y), Offset(x - edge.width / 2, edge.center.y), 400) }
            rule.waitForIdle()
            assertEquals("ab $x: $sought", 1, sought.size)
            assertTrue("ab $x: $sought", sought.single() in 230..330)
        }
        rule.onNodeWithText(text(R.string.live)).performClick()
        assertEquals(0, sought.last())
    }

    /** Wegwischen räumt die Sender weg, schliesst aber nicht den Player; hochwischen holt sie zurück. */
    @Test
    fun dialFoldsAwayAndComesBack() {
        rule.runOnUiThread { context.settings.dialFolded = false }
        foldsAwayAndComesBack("dial", context.settings::dialFolded)
    }

    /** Bei Podcasts genauso, und jede Reihe merkt sich ihren eigenen Stand. */
    @Test
    fun episodesFoldLikeTheDial() {
        val r = context.repository
        val vm = androidx.lifecycle.ViewModelProvider(rule.activity)[PlayerViewModel::class.java]
        fun clip(value: Clip?) = force(vm, "clip", value)
        rule.runOnUiThread {
            context.settings.dialFolded = false
            context.settings.episodesFolded = false
            for (i in 1..3) r.rememberStarted(Started("falten$i", "Folge $i", "Testpodcast", "", 1_500_000))
        }
        clip(Clip("clip:falten3", "Folge 3", "Testpodcast", ""))
        foldsAwayAndComesBack("episodes", context.settings::episodesFolded)
        rule.runOnUiThread { vm.expanded = true }
        rule.onNodeWithContentDescription(text(R.string.episodes_hide)).performClick()
        rule.waitUntil(5000) { rule.onAllNodesWithTag("episodes").fetchSemanticsNodes().isEmpty() }
        clip(null)
        rule.waitUntil(5000) { rule.onAllNodesWithTag("dial").fetchSemanticsNodes().isNotEmpty() }
        rule.runOnUiThread {
            vm.expanded = false
            context.settings.episodesFolded = false
            for (i in 1..3) r.forgetStarted("falten$i")
        }
    }

    /** Stellt etwas ein, das sonst nur die Wiedergabe setzt. */
    private fun force(vm: PlayerViewModel, name: String, value: Any?) = rule.runOnUiThread {
        val field = PlayerViewModel::class.java.getDeclaredField("$name\$delegate").apply { isAccessible = true }
        @Suppress("UNCHECKED_CAST")
        (field.get(vm) as androidx.compose.runtime.MutableState<Any?>).value = value
    }

    /** Wer gleich mit einem Podcast beginnt, hat noch nie einen Sender gewählt. */
    @Test
    fun aPodcastShowsWithoutAnyStation() {
        val vm = androidx.lifecycle.ViewModelProvider(rule.activity)[PlayerViewModel::class.java]
        val before = vm.station
        force(vm, "current", null)
        force(vm, "clip", Clip("clip:erste", "Die allererste Folge", "Testpodcast", ""))
        rule.waitUntil(5000) { rule.onAllNodesWithText("Die allererste Folge").fetchSemanticsNodes().isNotEmpty() }
        rule.onNodeWithText("Testpodcast").assertIsDisplayed()
        force(vm, "clip", null)
        force(vm, "current", before)
    }

    private fun foldsAwayAndComesBack(row: String, folded: () -> Boolean) {
        val vm = androidx.lifecycle.ViewModelProvider(rule.activity)[PlayerViewModel::class.java]
        rule.runOnUiThread { vm.expanded = true }
        rule.onNodeWithTag(row).performTouchInput { swipe(center, center + Offset(0f, height * 0.8f), 200) }
        rule.waitUntil(5000) { rule.onAllNodesWithTag(row).fetchSemanticsNodes().isEmpty() }
        assertTrue(folded())
        assertTrue(vm.expanded)
        rule.onNodeWithTag("fold").performTouchInput { swipe(center, center - Offset(0f, 600f), 200) }
        rule.waitUntil(5000) { rule.onAllNodesWithTag(row).fetchSemanticsNodes().isNotEmpty() }
        rule.onNodeWithTag("fold").performClick()
        rule.waitUntil(5000) { rule.onAllNodesWithTag(row).fetchSemanticsNodes().isEmpty() }
        // Auch weiter oben im Player hochwischen genügt.
        rule.onNodeWithContentDescription(text(R.string.play)).performTouchInput { swipe(center, center - Offset(0f, 600f), 200) }
        rule.waitUntil(5000) { rule.onAllNodesWithTag(row).fetchSemanticsNodes().isNotEmpty() }
        assertTrue(!folded())
        rule.runOnUiThread { vm.expanded = false }
    }

    /** Abos füllen den Posteingang; Shownotes öffnen sich, und Weggeräumtes bleibt weg. */
    @Test
    fun inboxCollectsNewEpisodesWithNotes() = FakeFeeds().use { feeds ->
        val r = context.repository
        val before = r.podcasts
        rule.runOnUiThread { before.forEach(r::toggleFollow); feeds.shows.forEach(r::toggleFollow) }
        rule.onNodeWithContentDescription(text(R.string.podcasts_tab)).performClick()
        rule.waitUntil(10_000) { rule.onAllNodesWithText(context.getString(R.string.inbox_new, 4)).fetchSemanticsNodes().isNotEmpty() }
        rule.onNodeWithText(text(R.string.inbox)).performClick()
        rule.waitUntil(5000) { rule.onAllNodesWithText("Folge 0-1", substring = true).fetchSemanticsNodes().isNotEmpty() }
        // Älter als 30 Tage gehört nicht in den Posteingang.
        rule.onNodeWithText("Folge 0-60", substring = true).assertDoesNotExist()
        rule.onAllNodesWithText("Heute reden wir", substring = true).onFirst().performClick()
        rule.waitUntil(5000) { rule.onAllNodesWithText("zur Hütte", substring = true).fetchSemanticsNodes().size > 4 }
        rule.runOnUiThread { rule.activity.onBackPressedDispatcher.onBackPressed() }
        rule.waitForIdle()
        rule.runOnUiThread { r.clearAway(feeds.episode(0, 1)) }
        rule.waitUntil(5000) { rule.onAllNodesWithText("Folge 0-1", substring = true).fetchSemanticsNodes().isEmpty() }
        rule.runOnUiThread { feeds.shows.forEach(r::toggleFollow); before.reversed().forEach(r::toggleFollow) }
    }

    /** Eine angetippte Meldung führt von überall in den Posteingang. */
    @Test
    fun noticeOpensTheInbox() {
        val vm = androidx.lifecycle.ViewModelProvider(rule.activity)[PlayerViewModel::class.java]
        rule.runOnUiThread { vm.expanded = true }
        rule.waitForIdle()
        rule.runOnUiThread { vm.inboxWanted = true }
        rule.waitUntil(5000) { rule.onAllNodesWithTag("posteingang").fetchSemanticsNodes().isNotEmpty() }
        assertTrue(!vm.expanded && !vm.inboxWanted)
    }

    /** Zum Vorschlagen genügt der Name; für die eigene Liste braucht es eine Adresse. */
    @Test
    fun missingStationOffersTwoClearWays() {
        val r = context.repository
        val before = r.ownCount
        rule.onNodeWithContentDescription(text(R.string.settings)).performClick()
        // Der Eintrag kann unter der schwebenden Leiste liegen.
        rule.onNodeWithText(text(R.string.report)).performSemanticsAction(SemanticsActions.OnClick)
        rule.waitUntil(5000) { rule.onAllNodesWithText(text(R.string.missing_mine)).fetchSemanticsNodes().isNotEmpty() }
        val mine = rule.onNodeWithText(text(R.string.missing_mine))
        val everyone = rule.onNodeWithText(text(R.string.missing_all))
        everyone.assertIsNotEnabled()
        rule.onNode(hasSetTextAction() and hasText(text(R.string.station_name))).performTextInput("Radio Nord")
        everyone.assertIsEnabled()
        mine.assertIsNotEnabled()
        rule.onNode(hasSetTextAction() and hasText(text(R.string.station_url))).performTextInput("nord.example.org/live")
        mine.assertIsEnabled()
        mine.performScrollTo().performClick()
        rule.waitUntil(5000) { rule.onAllNodesWithText(text(R.string.missing_mine)).fetchSemanticsNodes().isEmpty() }
        assertEquals(before + 1, r.ownCount)
        assertEquals("https://nord.example.org/live", r.all.first { it.name == "Radio Nord" }.url)
        rule.runOnUiThread { r.clearOwn() }
    }

    /** Auf der Karte rührt ein kurzer Weg die Seite noch nicht, auf den anderen Seiten schon; ein langer wechselt überall. */
    @Test
    fun mapKeepsShortSwipes() {
        val tabs = rule.onNodeWithTag("tabs")
        fun at() = tabs.fetchSemanticsNode().config[SemanticsProperties.HorizontalScrollAxisRange].value()
        /** Wie weit sich die Seiten verschieben, solange der Finger noch liegt. */
        fun nudged(tab: Int): Float {
            rule.onNodeWithContentDescription(text(tab)).performClick()
            rule.waitForIdle()
            val before = at()
            tabs.performTouchInput { down(center); repeat(5) { moveBy(Offset(-10.dp.toPx(), 0f)) } }
            val moved = at() - before
            tabs.performTouchInput { cancel() }
            rule.waitForIdle()
            return moved
        }
        assertTrue(nudged(R.string.podcasts_tab) > 0f)
        assertEquals(0f, nudged(R.string.map), 0.5f)
        val map = at()
        tabs.performTouchInput { swipe(center, center - Offset(width * 0.7f, 0f)) }
        rule.waitForIdle()
        assertTrue(at() > map)
        tabs.performTouchInput { swipe(center, center + Offset(width * 0.7f, 0f)) }
        rule.waitForIdle()
        assertEquals(map, at(), 0.5f)
    }

    /** Die Zurück-Geste zeigt schon beim Wischen, wohin sie führt; abgebrochen bleibt alles, wie es war. */
    private fun backPreviews(leaving: SemanticsMatcher, coming: SemanticsMatcher) {
        fun shown(what: SemanticsMatcher) = rule.onAllNodes(what).fetchSemanticsNodes().isNotEmpty()
        fun back(action: androidx.activity.OnBackPressedDispatcher.() -> Unit) = rule.runOnUiThread { rule.activity.onBackPressedDispatcher.action() }
        fun swipe() {
            back { dispatchOnBackStarted(BackEventCompat(0f, 500f, 0f, BackEventCompat.EDGE_LEFT)) }
            rule.waitForIdle()
            back { dispatchOnBackProgressed(BackEventCompat(200f, 500f, 0.5f, BackEventCompat.EDGE_LEFT)) }
            rule.waitUntil(5000) { shown(leaving) && shown(coming) }
        }
        rule.waitUntil(5000) { shown(leaving) && !shown(coming) }
        swipe()
        back { dispatchOnBackCancelled() }
        rule.waitUntil(5000) { shown(leaving) && !shown(coming) }
        swipe()
        back { onBackPressed() }
        rule.waitUntil(5000) { !shown(leaving) && shown(coming) }
    }

    @Test
    fun backGesturePreviewsPodcastsAndSettings() {
        rule.onNodeWithContentDescription(text(R.string.settings)).performClick()
        backPreviews(hasText(text(R.string.section_playback)), hasTestTag("home"))
        rule.onNodeWithContentDescription(text(R.string.podcasts_tab)).performClick()
        rule.waitUntil(5000) { rule.onAllNodesWithTag("podcasts").fetchSemanticsNodes().isNotEmpty() }
        rule.onNodeWithContentDescription(text(R.string.podcasts_search)).performClick()
        backPreviews(hasSetTextAction(), hasTestTag("podcasts"))
    }

    /**
     * Unter der Zurück-Geste steht die vorige Seite vom ersten Bild an fertig da, mit ihren Reihen statt Platzhaltern,
     * und die offene folgt dem Finger, statt vorauszueilen.
     */
    @Test
    fun backGestureFindsThePodcastsAsTheyWere() {
        val topic = Topic.entries.first { it.ranked && it != Topic.TOP }
        val charts = listOf(Topic.TOP, topic).map { java.io.File(context.cacheDir, "podcasts-${it.key}.json") }
        charts.forEachIndexed { i, file ->
            val entries = (1..15).joinToString(",") { """{"id":{"attributes":{"im:id":"9$i$it"}},"im:name":{"label":"Reihe $i Platz $it"},"im:artist":{"label":"Test"}}""" }
            file.writeText("""{"feed":{"entry":[$entries]}}""")
        }
        val cover = hasText("Reihe 1 Platz 2", substring = true)
        fun shown(what: SemanticsMatcher) = rule.onAllNodes(what).fetchSemanticsNodes().isNotEmpty()
        fun back(action: androidx.activity.OnBackPressedDispatcher.() -> Unit) = rule.runOnUiThread { rule.activity.onBackPressedDispatcher.action() }
        try {
            rule.onNodeWithContentDescription(text(R.string.podcasts_tab)).performClick()
            rule.waitUntil(5000) { shown(hasTestTag("podcasts")) }
            rule.onNodeWithTag("podcasts").performScrollToNode(hasText(text(topic.label)))
            rule.waitUntil(5000) { shown(cover) }
            rule.onAllNodes(cover).onFirst().performSemanticsAction(SemanticsActions.OnClick)
            rule.waitUntil(5000) { shown(hasTestTag("folgen")) && !shown(hasTestTag("podcasts")) }
            rule.mainClock.autoAdvance = false
            back { dispatchOnBackStarted(BackEventCompat(0f, 500f, 0f, BackEventCompat.EDGE_LEFT)) }
            val page = rule.onNodeWithTag("folgen")
            val width = page.fetchSemanticsNode().boundsInRoot.width
            var last = 0f
            for (step in 1..10) {
                back { dispatchOnBackProgressed(BackEventCompat(40f * step, 500f, step / 10f, BackEventCompat.EDGE_LEFT)) }
                repeat(3) { rule.mainClock.advanceTimeByFrame() }
                assertTrue("Schritt $step: Die Reihen fehlen", shown(cover))
                val at = page.fetchSemanticsNode().positionInRoot.x / width
                assertTrue("Schritt $step: von $last nach $at", at >= last - 0.001f && at - last < 0.2f && at < 0.9f)
                last = at
            }
            assertTrue("$last", last > 0.3f)
            rule.mainClock.autoAdvance = true
            back { onBackPressed() }
            rule.waitUntil(5000) { !shown(hasTestTag("folgen")) && shown(cover) }
        } finally {
            charts.forEach { it.delete() }
        }
    }

    /** Geladene Folgen stehen auch bei den Favoriten und verschwinden dort mit dem Löschen. */
    @Test
    fun downloadsLiveInFavorites() = java.net.ServerSocket(0).use { silent ->
        // Antwortet nie: So bleibt die Folge unterwegs, statt auf dem Gerät gleich zu scheitern.
        val title = "Folge für unterwegs"
        val url = "http://127.0.0.1:${silent.localPort}/unterwegs.mp3"
        rule.runOnUiThread { context.downloads.start(url, Started(url, title, "Testpodcast", "", 1_500_000)) }
        rule.onNodeWithContentDescription(text(R.string.favorites)).performClick()
        rule.onNode(hasScrollToNodeAction() and !hasTestTag("tabs")).performScrollToNode(hasText(title))
        rule.onNodeWithText(text(R.string.downloads)).assertExists()
        rule.onNodeWithText(title).performSemanticsAction(SemanticsActions.OnLongClick)
        rule.onNodeWithText(text(R.string.download_cancel)).performClick()
        rule.waitUntil(5000) { rule.onAllNodesWithText(text(R.string.downloads)).fetchSemanticsNodes().isEmpty() }
        assertEquals(null, context.downloads.find(url, url))
    }

    @Test
    fun recordingsLiveInFavorites() {
        rule.onNodeWithContentDescription(text(R.string.favorites)).performClick()
        rule.onNode(hasScrollToNodeAction() and !hasTestTag("tabs")).performScrollToNode(hasText(text(R.string.recordings)))
        rule.onNodeWithText(text(R.string.recordings)).assertIsDisplayed()
    }

    /** Ziehen auf eine Gruppe legt den Sender hinein, egal wie lange der Finger darüber zögert. */
    @Test
    fun favoriteDragsIntoEmptyGroup() {
        val r = context.repository
        val before = r.groups
        val picks = r.all.take(3).map { it.id }
        rule.onNodeWithContentDescription(text(R.string.favorites)).performClick()
        for (hesitate in 0..3) {
            rule.runOnUiThread { r.arrange(listOf(Group("", picks), Group("Morgen", emptyList()))) }
            rule.waitForIdle()
            val name = r.station(picks[0])!!.name
            val way = rule.onNodeWithText(text(R.string.group_drop)).fetchSemanticsNode().boundsInRoot.center - rule.onNodeWithText(name).fetchSemanticsNode().boundsInRoot.center
            rule.onNodeWithText(name).performTouchInput {
                down(center)
                advanceEventTime(800)
                repeat(20) { moveBy(way / 20f, 32) }
            }
            rule.waitForIdle()
            repeat(hesitate) {
                rule.onRoot().performTouchInput { moveBy(Offset(2f, 0f), 200) }
                rule.waitForIdle()
            }
            rule.onRoot().performTouchInput { up() }
            rule.waitForIdle()
            assertEquals("$hesitate Mal gezögert", listOf(picks[0]), r.groups.first { it.name == "Morgen" }.ids)
        }
        rule.runOnUiThread { r.arrange(before) }
    }

    /** Ohne Bearbeitungsmodus: gedrückt halten, ziehen, loslassen. */
    @Test
    fun favoritesReorderByLongPress() {
        val r = context.repository
        val before = r.groups
        val picks = r.all.take(3)
        rule.runOnUiThread { r.arrange(listOf(Group("", picks.map { it.id }))) }
        rule.onNodeWithContentDescription(text(R.string.favorites)).performClick()
        rule.waitForIdle()
        val target = rule.onNodeWithText(picks[2].name).fetchSemanticsNode().boundsInRoot
        val source = rule.onNodeWithText(picks[0].name).fetchSemanticsNode().boundsInRoot
        rule.onNodeWithText(picks[0].name).performTouchInput {
            down(center)
            advanceEventTime(800)
            val way = target.center - source.center
            repeat(20) { moveBy(way / 20f, 32) }
            advanceEventTime(300)
            up()
        }
        rule.waitForIdle()
        val ids = r.groups.flatMap { it.ids }
        assertEquals(listOf(picks[1].id, picks[2].id, picks[0].id), ids)
        rule.runOnUiThread { r.arrange(before) }
    }
}
