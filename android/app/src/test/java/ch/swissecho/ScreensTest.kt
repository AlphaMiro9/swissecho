package ch.swissecho

import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.performTextReplacement
import android.graphics.Bitmap
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.hasScrollToNodeAction
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.unit.dp
import androidx.lifecycle.ViewModelProvider
import ch.swissecho.visuals.AlarmClock
import ch.swissecho.visuals.AudioFrame
import ch.swissecho.visuals.EchoRadio
import ch.swissecho.visuals.GenreSign
import ch.swissecho.visuals.HeartWithHeadphones
import ch.swissecho.visuals.Microphone
import ch.swissecho.visuals.NoSignal
import ch.swissecho.visuals.SleepingMoon
import ch.swissecho.visuals.SoundRing
import ch.swissecho.visuals.TapeReels
import ch.swissecho.visuals.Telescope
import java.io.File
import org.junit.Assume.assumeTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.rules.TestRule
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** Legt Bilder aller Seiten unter build/screens ab; läuft nur mit -Pscreens. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "de-rCH-w411dp-h914dp-night-xhdpi")
open class ScreensTest {
    protected open val folder = "screens"

    init {
        ch.swissecho.visuals.motion = false
    }

    private val rule = createAndroidComposeRule<MainActivity>()

    @get:Rule
    val chain: RuleChain = RuleChain.outerRule(TestRule { base, _ ->
        assumeTrue(System.getProperty("screens") == "true")
        base
    }).around(rule)

    private fun shot(name: String) {
        rule.waitForIdle()
        Thread.sleep(400)
        rule.waitForIdle()
        val file = File("build/$folder/$name.png").apply { parentFile!!.mkdirs() }
        file.outputStream().use { rule.onRoot().captureToImage().asAndroidBitmap().compress(Bitmap.CompressFormat.PNG, 100, it) }
    }

    private fun text(id: Int) = rule.activity.getString(id)
    /** Hält die Zurück-Geste kurz vor dem Loslassen an; danach bricht sie ab. */
    private fun shotOfBack(name: String) {
        val dispatcher = rule.activity.onBackPressedDispatcher
        fun event(progress: Float) = androidx.activity.BackEventCompat(progress * 400, 900f, progress, androidx.activity.BackEventCompat.EDGE_LEFT)
        rule.runOnUiThread { dispatcher.dispatchOnBackStarted(event(0f)) }
        rule.waitForIdle()
        rule.runOnUiThread { dispatcher.dispatchOnBackProgressed(event(0.6f)) }
        shot(name)
        rule.runOnUiThread { dispatcher.dispatchOnBackCancelled() }
        rule.waitForIdle()
    }

    private fun tab(id: Int) = rule.onNodeWithContentDescription(text(id)).performClick()

    @Test
    fun pages() {
        val r = rule.activity.repository
        shot("00-setup")
        rule.onNodeWithText("Deutsch").performClick()
        shot("00-setup-sender")
        rule.runOnUiThread { rule.activity.settings.onboarded = true; rule.activity.settings.pairingOffered = true }
        tab(R.string.favorites)
        shot("01-favoriten-leer")
        rule.runOnUiThread { r.suggested().take(7).forEach { r.toggleFavorite(it.id) } }
        shot("02-favoriten")
        val downloads = rule.activity.downloads
        rule.runOnUiThread {
            for (i in 1..2) downloads.start("f$i", Started("https://a/f$i.mp3", "Folge $i mit einem Titel über zwei Zeilen Text, der gekürzt wird", "Echo der Zeit", "", 1_500_000))
        }
        rule.onNode(hasScrollToNodeAction() and !androidx.compose.ui.test.hasTestTag("tabs")).performScrollToNode(hasText(text(R.string.recordings)))
        shot("02-favoriten-geladen")
        rule.runOnUiThread { downloads.all.forEach(downloads::remove) }
        val kept = r.groups
        rule.runOnUiThread { r.arrange(listOf(Group("", r.all.take(4).map { it.id }), Group("Morgen", emptyList()), Group("Musik", r.all.drop(4).take(2).map { it.id }))) }
        shot("02-favoriten-gruppen")
        rule.onAllNodesWithText(r.all.first().name).onFirst().performTouchInput { longClick(durationMillis = 900) }
        rule.waitForIdle()
        rule.onNodeWithText(text(R.string.group_move)).assertExists()
        rule.onAllNodesWithText("Morgen").onLast().performClick()
        rule.waitForIdle()
        org.junit.Assert.assertEquals(listOf(r.all.first().id), r.groups.first { it.name == "Morgen" }.ids)
        shot("02-favoriten-verschoben")
        rule.runOnUiThread { r.arrange(kept) }
        tab(R.string.discover)
        shot("03-suche")
        rule.onNodeWithContentDescription(text(R.string.list_show)).performClick()
        shot("03-suche-liste")
        rule.onNodeWithContentDescription(text(R.string.tiles_show)).performClick()
        rule.onNode(hasSetTextAction()).performTextInput("xqzxqz")
        shot("04-suche-leer")
        tab(R.string.map)
        shot("05-karte")
        rule.onNodeWithContentDescription(text(R.string.search)).performClick()
        for ((name, query) in listOf("bern" to "bern", "luzern" to "pilatus", "leer" to "xqzw")) {
            rule.onNode(hasSetTextAction()).performTextReplacement(query)
            Thread.sleep(500)
            shot("05-karte-$name")
        }
        shotOfBack("05-karte-zurueck")
        rule.onNodeWithContentDescription(text(R.string.back)).performClick()
        FakeFeeds().use { feeds ->
            rule.runOnUiThread { feeds.shows.forEach(r::toggleFollow) }
            tab(R.string.podcasts_tab)
            rule.waitUntil(10_000) { rule.onAllNodesWithText(rule.activity.getString(R.string.inbox_new, 4)).fetchSemanticsNodes().isNotEmpty() }
            shot("17-posteingang-karte")
            rule.onNodeWithText(text(R.string.inbox)).performClick()
            rule.waitForIdle()
            rule.runOnUiThread { r.markSeen(feeds.episode(1, 1)) }
            shot("17-posteingang")
            rule.runOnUiThread { rule.activity.onBackPressedDispatcher.onBackPressed() }
            rule.waitForIdle()
            rule.onNodeWithTag("podcasts").performScrollToNode(hasText(text(R.string.podcasts_mine)))
            rule.onAllNodesWithText("Alpenfunk").onFirst().performClick()
            Thread.sleep(500)
            shot("17-podcast-abonniert")
            shotOfBack("17-podcast-zurueck")
            rule.runOnUiThread { rule.activity.onBackPressedDispatcher.onBackPressed(); feeds.shows.forEach(r::toggleFollow) }
            rule.waitForIdle()
        }
        tab(R.string.map)
        tab(R.string.podcasts_tab)
        // Mit Netz füllt sich die Seite, ohne zeigt sie den Hinweis; beides soll gut aussehen.
        Thread.sleep(4000)
        shot("05-podcasts")
        runCatching {
            rule.onNodeWithTag("podcasts").performScrollToNode(hasText(text(R.string.topic_comedy)))
            Thread.sleep(2500)
            shot("05-podcasts-reihen")
            rule.onNodeWithTag("podcasts").performScrollToNode(hasText(text(R.string.topic_news)))
            rule.onAllNodesWithText(text(R.string.show_all))[0].performClick()
            Thread.sleep(2500)
            shot("05-podcasts-thema")
            rule.onAllNodes(hasText("Echo der Zeit"))[0].performClick()
            Thread.sleep(4000)
            shot("05-podcasts-folgen")
        }.onFailure { println("Podcasts: $it") }
        tab(R.string.home)
        rule.onNodeWithTag("home").performScrollToNode(androidx.compose.ui.test.hasContentDescription(text(R.string.settings)))
        tab(R.string.settings)
        shot("06-einstellungen")
        rule.onNodeWithText(text(R.string.quality)).performScrollTo().performClick()
        rule.onNodeWithText(text(R.string.section_catalog)).performScrollTo()
        shot("07-einstellungen-offen")
        rule.onNodeWithText(text(R.string.map_credit), substring = true).performScrollTo()
        shot("08-einstellungen-ende")
        shotOfBack("08-einstellungen-zurueck")
        tab(R.string.home)
        rule.runOnUiThread {
            val learning = rule.activity.learning
            learning.heard(uniffi.swissecho.Kind.STATION, r.all.first { it.name == "Radio SRF 3" }.id, "", 200f)
            learning.heard(uniffi.swissecho.Kind.SHOW, "itunes:1", "Echo der Zeit", 300f)
            learning.less(uniffi.swissecho.Kind.STATION, r.all.first { it.name == "Radio 24" }.id, "Radio 24")
            r.rememberStarted(Started("https://a/1.mp3", "Eine angefangene Folge mit langem Titel", "Echo der Zeit", "", 1_500_000))
            r.rememberPosition("clip:https://a/1.mp3", 700_000, 1_500_000)
            r.toggleFollow(Show("itunes:1623077169", "{ungeskriptet}", "", ""))
        }
        println("Neu: " + kotlinx.coroutines.runBlocking { Podcasts.news(r.podcasts, emptySet()) })
        shot("09-start")
        rule.runOnUiThread { rule.activity.settings.alarmEnabled = true }
        shot("09-start-wecker")
        rule.onNodeWithContentDescription(text(R.string.alarm), substring = true).performClick()
        rule.onNodeWithText(text(R.string.alarm)).assertExists()
        rule.runOnUiThread { rule.activity.settings.alarmEnabled = false }
        rule.runOnUiThread { rule.activity.onBackPressedDispatcher.onBackPressed() }
        tab(R.string.settings)
        rule.onNodeWithText(text(R.string.personal_view)).performScrollTo().performClick()
        rule.onNodeWithText(text(R.string.personal_clear)).performScrollTo()
        shot("08-einstellungen-vorschlaege")
        tab(R.string.home)
        rule.runOnUiThread { rule.activity.whereabouts.choose("BE") }
        rule.onNodeWithTag("home").performScrollToNode(hasText(text(R.string.near)))
        shot("09-start-nah")
        rule.onNodeWithTag("home").performScrollToNode(hasText("Klassik"))
        shot("10-start-genres")
        rule.runOnUiThread { ViewModelProvider(rule.activity)[PlayerViewModel::class.java].expanded = true }
        shot("11-player")
        val vm = ViewModelProvider(rule.activity)[PlayerViewModel::class.java]
        for ((i, name) in listOf("Radio Swiss Pop", "Radio SRF 3", "Radio Swiss Classic").withIndex()) {
            rule.runOnUiThread { vm.play(r.all.first { it.name == name }) }
            shot("${12 + i}-player")
        }
        // Zustände, die sonst der Abspieldienst meldet.
        fun set(name: String, value: Any?) = rule.runOnUiThread {
            val field = PlayerViewModel::class.java.getDeclaredField("$name\$delegate").apply { isAccessible = true }
            @Suppress("UNCHECKED_CAST")
            (field.get(vm) as androidx.compose.runtime.MutableState<Any?>).value = value
        }
        rule.runOnUiThread { vm.play(r.all.maxBy { it.name.length }) }
        set("playing", true)
        set("song", "Band mit langem Namen - Ein Lied mit einem ebenfalls sehr langen Titel")
        shot("14-player-laeuft")
        for (name in listOf("Radio SRF 3", "Radio Central", "Radio Pilatus")) {
            rule.runOnUiThread { vm.play(r.all.first { it.name == name }) }
            Thread.sleep(400)
            shot("14-player-$name")
        }
        rule.onNodeWithTag("fold").performClick()
        shot("14-player-ohne-sender")
        rule.onNodeWithTag("fold").performClick()
        rule.runOnUiThread {
            for (i in 1..4) r.rememberStarted(Started("x$i", "Folge $i mit einem Titel über zwei Zeilen Text", "Echo der Zeit", "", 1_500_000))
        }
        rule.runOnUiThread { rule.activity.downloads.start("x4", r.started.first()) }
        set("clip", Clip("clip:x4", "Eine Folge mit einem langen Titel, der zwei Zeilen braucht", "Echo der Zeit", ""))
        shot("14-player-folge")
        rule.onNodeWithTag("fold").performClick()
        shot("14-player-ohne-folgen")
        rule.onNodeWithTag("fold").performClick()
        set("clip", null)
        set("playing", false)
        rule.runOnUiThread { vm.expanded = false }
        rule.waitForIdle()
        rule.onNodeWithTag("home").performScrollToNode(hasText(text(R.string.good_morning)) or hasText(text(R.string.good_day)) or hasText(text(R.string.good_evening)))
        shot("15-start-sender")
        tab(R.string.settings)
        shot("16-einstellungen-sender")
    }

    /** Eine neue Version auf der Startseite und in den Einstellungen, und die Spenden. */
    @Test
    fun newVersion() {
        val json = rule.activity.assets.open("catalog.json").bufferedReader().use { it.readText() }
        fun step(value: AppUpdate.State) = rule.runOnUiThread {
            val field = AppUpdate::class.java.getDeclaredField("state\$delegate").apply { isAccessible = true }
            @Suppress("UNCHECKED_CAST")
            (field.get(AppUpdate) as androidx.compose.runtime.MutableState<Any?>).value = value
        }
        val newer = uniffi.swissecho.Catalog(org.json.JSONObject(json).put("app", "9.9.9").toString())
        Repository::class.java.getDeclaredField("catalog").apply { isAccessible = true }.set(rule.activity.repository, newer)
        rule.runOnUiThread { rule.activity.settings.onboarded = true; rule.activity.settings.pairingOffered = true }
        shot("19-neu")
        step(AppUpdate.State.NeedsPermission)
        shot("19-neu-erlaubnis")
        rule.onNodeWithTag("home").performScrollToNode(androidx.compose.ui.test.hasContentDescription(text(R.string.settings)))
        tab(R.string.settings)
        step(AppUpdate.State.Loading(0.4f))
        shot("19-neu-laedt")
        step(AppUpdate.State.Failed)
        shot("19-neu-fehler")
        step(AppUpdate.State.Idle)
        rule.onNodeWithText(text(R.string.about)).performScrollTo()
        shot("19-spenden")
    }

    /** Der Abgleich mit dem Computer, ohne dass wirklich einer da ist. */
    @Test
    fun devices() {
        val devices = rule.activity.devices
        fun show(view: uniffi.swissecho.SyncView) = rule.runOnUiThread {
            val field = Devices::class.java.getDeclaredField("view\$delegate").apply { isAccessible = true }
            @Suppress("UNCHECKED_CAST")
            (field.get(devices) as androidx.compose.runtime.MutableState<Any?>).value = view
        }
        rule.runOnUiThread { rule.activity.settings.onboarded = true; rule.activity.settings.pairingOffered = true }
        rule.onNodeWithTag("home").performScrollToNode(androidx.compose.ui.test.hasContentDescription(text(R.string.settings)))
        tab(R.string.settings)
        rule.onNodeWithText(text(R.string.export_)).performScrollTo()
        shot("18-geraete-keines")
        val known = uniffi.swissecho.SyncDevice("a", "Computer im Arbeitszimmer unter dem Dach", 1_790_000_000_000)
        show(uniffi.swissecho.SyncView(listOf(known), true, null, false, false, null, uniffi.swissecho.SyncChoice(true, true, true, false)))
        rule.onNodeWithText(text(R.string.export_)).performScrollTo()
        shot("18-geraete")
        rule.onNodeWithText(known.name).performTouchInput { longClick() }
        shot("18-geraete-trennen")
        rule.onNodeWithText(text(R.string.cancel)).performClick()
        rule.onNodeWithText(text(R.string.sync_what)).performClick()
        shot("18-geraete-auswahl")
        rule.onNodeWithText(text(R.string.finished)).performClick()
        val vm = ViewModelProvider(rule.activity)[PlayerViewModel::class.java]
        fun force(target: Any, name: String, value: Any?) = rule.runOnUiThread {
            val field = target.javaClass.getDeclaredField("$name\$delegate").apply { isAccessible = true }
            @Suppress("UNCHECKED_CAST")
            (field.get(target) as androidx.compose.runtime.MutableState<Any?>).value = value
        }
        rule.runOnUiThread { vm.expanded = true }
        rule.onNodeWithContentDescription(text(R.string.cast)).performClick()
        shot("18-geraete-ton")
        force(vm, "castName", known.name)
        force(devices, "side", uniffi.swissecho.DuetSide.LEFT)
        shot("18-geraete-zusammen")
        force(vm, "castName", "")
        force(devices, "side", null)
        rule.runOnUiThread { vm.expanded = false }
        show(uniffi.swissecho.SyncView(listOf(known), true, null, false, false, uniffi.swissecho.SyncTrouble.AWAY, uniffi.swissecho.SyncChoice(true, true, true, false)))
        rule.runOnUiThread { devices.invitation = CONNECT_LINK + "1/a/b" }
        shot("18-geraete-link")
        rule.runOnUiThread { devices.invitation = "" }
        shot("18-geraete-verbinden")
        rule.runOnUiThread { devices.invitation = null; rule.activity.settings.pairingOffered = false }
        show(uniffi.swissecho.SyncView(emptyList(), true, null, false, false, null, uniffi.swissecho.SyncChoice(true, true, true, false)))
        rule.activityRule.scenario.recreate()
        shot("18-geraete-vorschlag")
    }

    /** Jeder siebte Sender mit seinem Icon. */
    @Test
    fun icons() {
        rule.runOnUiThread {
            rule.activity.setContentView(androidx.compose.ui.platform.ComposeView(rule.activity).apply {
                setContent {
                    MaterialTheme(androidx.compose.material3.dynamicDarkColorScheme(rule.activity)) {
                        Column(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.surface)) {
                            rule.activity.repository.all.filterIndexed { i, _ -> i % 5 == 0 }.chunked(9).forEach { row ->
                                Row {
                                    for (s in row) {
                                        ch.swissecho.visuals.StationArt(s, Modifier.weight(1f).aspectRatio(1f).padding(3.dp).clip(RoundedCornerShape(11.dp)))
                                    }
                                }
                            }
                        }
                    }
                }
            })
        }
        Thread.sleep(2500)
        shot("21-icons")
    }

    @Test
    fun drawings() {
        val frame = mutableStateOf(AudioFrame(3.4f, bass = 0.6f, mid = 0.5f))
        rule.runOnUiThread {
            rule.activity.setContentView(androidx.compose.ui.platform.ComposeView(rule.activity).apply {
                setContent {
                    MaterialTheme(androidx.compose.material3.dynamicDarkColorScheme(rule.activity)) {
                        Column(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.surface), horizontalAlignment = Alignment.CenterHorizontally) {
                            val m = Modifier.weight(1f).height(130.dp)
                            Row(Modifier.fillMaxWidth()) { EchoRadio(m); HeartWithHeadphones(m); TapeReels(true, m) }
                            Row(Modifier.fillMaxWidth()) { Telescope(m); NoSignal(m); SleepingMoon(m) }
                            Row(Modifier.fillMaxWidth()) { AlarmClock(true, m); AlarmClock(false, m); Microphone(m) }
                            Row(Modifier.fillMaxWidth()) {
                                for (g in rule.activity.repository.all.flatMap { it.genres }.distinct()) {
                                    GenreSign(g, MaterialTheme.colorScheme.primary, MaterialTheme.colorScheme.surface, Modifier.weight(1f).height(44.dp))
                                }
                            }
                            SoundRing(frame, "srf3", true, null, Modifier.size(320.dp))
                        }
                    }
                }
            })
        }
        rule.waitForIdle()
        // Die Wellen brauchen ein paar Bilder, bis sie sich gelöst haben.
        repeat(60) {
            rule.runOnUiThread { frame.value = AudioFrame(3.4f + it * 0.1f, bass = 0.6f, mid = 0.5f) }
            rule.waitForIdle()
        }
        shot("20-zeichnungen")
    }
}

/** Dieselben Seiten im hellen Modus. */
@Config(qualifiers = "de-rCH-w411dp-h914dp-notnight-xhdpi")
class LightScreensTest : ScreensTest() {
    override val folder = "screens-hell"
}
