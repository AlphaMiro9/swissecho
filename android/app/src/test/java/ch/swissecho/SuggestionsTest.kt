package ch.swissecho

import android.content.Context
import android.widget.TextView
import androidx.activity.ComponentActivity
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.hapticfeedback.HapticFeedback
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasScrollToIndexAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isSelected
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeLeft
import androidx.compose.ui.unit.dp
import ch.swissecho.playback.CLIP
import ch.swissecho.ui.HomeScreen
import ch.swissecho.ui.Onboarding
import ch.swissecho.ui.PlayerScreen
import ch.swissecho.ui.shortName
import ch.swissecho.visuals.AudioFrame
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import uniffi.swissecho.Kind

@RunWith(RobolectricTestRunner::class)
class SuggestionsTest {
    init {
        ch.swissecho.visuals.motion = false
    }

    @get:Rule
    val rule = createAndroidComposeRule<ComponentActivity>()
    private val context: Context get() = rule.activity

    @Test
    fun widgetOffersTheHabitAndShowsEpisodes() {
        val r = context.repository
        fun name(clip: String? = null) = RadioWidget.views(context, r.fitting(), false, clip).apply(context, null)
            .findViewById<TextView>(R.id.widget_name).text.toString()
        val (last, habit) = r.all
        r.lastStation = last
        assertEquals(last.name, name())
        context.learning.heard(Kind.STATION, habit.id, "", 90f)
        assertEquals(habit.name, name())
        assertEquals("Eine Folge", name("Eine Folge"))
        context.learning.switch(false)
        assertEquals(last.name, name())
        context.learning.switch(true)
    }

    @Test
    fun changingTheLanguageInSetupLeavesNoHiddenFavorites() {
        val r = context.repository
        r.favorites.toList().forEach(r::toggleFavorite)
        rule.setContent { Onboarding(r, context.settings) }
        fun choose(name: String) = rule.onNodeWithText(name).performScrollTo().performClick()
        choose("Deutsch")
        rule.waitForIdle()
        val german = r.favorites.toList()
        assertEquals(2, german.size)
        rule.runOnUiThread { rule.activity.onBackPressedDispatcher.onBackPressed() }
        rule.waitForIdle()
        choose("Italiano")
        rule.waitForIdle()
        val offered = r.starters().map { it.id }
        assertEquals(2, r.favorites.size)
        assertTrue(r.favorites.all { it in offered })
    }

    @Test
    fun forgottenEpisodesTakeTheirPositionAlong() {
        val r = context.repository
        val url = "https://a/alt.mp3"
        r.rememberStarted(Started(url, "Alt", "S", "", 1_000_000))
        r.rememberPosition(CLIP + url, 400_000, 1_000_000)
        assertEquals(400_000, r.position(CLIP + url))
        repeat(20) { r.rememberStarted(Started("https://a/$it.mp3", "$it", "S", "", 1000)) }
        assertEquals(0, r.position(CLIP + url))
        assertTrue(url in r.seen)
    }

    /** Beim Wischen klickt nur «Für dich», die Reihe «Im Moment beliebt» bleibt still. */
    @Test
    fun onlyTheForYouRowTicksWhileSwiping() {
        val r = context.repository
        val player = PlayerViewModel(rule.activity.application)
        var ticks = 0
        val haptics = object : HapticFeedback {
            override fun performHapticFeedback(hapticFeedbackType: HapticFeedbackType) {
                if (hapticFeedbackType == HapticFeedbackType.VirtualKey) ticks++
            }
        }
        rule.setContent {
            CompositionLocalProvider(LocalHapticFeedback provides haptics) { HomeScreen(player, r, context.settings, {}, {}, 0.dp, Modifier) }
        }
        fun swipe(row: Int) {
            rule.onAllNodes(hasScrollToIndexAction() and hasAnyAncestor(hasTestTag("home")))[row].performTouchInput { swipeLeft() }
            rule.waitForIdle()
        }
        swipe(1)
        assertEquals(0, ticks)
        swipe(0)
        assertTrue(ticks > 0)
    }

    @Test
    fun lastPlayedIsEitherEpisodeOrStation() {
        val r = context.repository
        r.lastClip = "https://a/1.mp3"
        assertEquals("https://a/1.mp3", r.lastClip)
        r.lastStation = r.all.first()
        assertEquals(null, r.lastClip)
    }

    /** Auch ein Sender, der weder Favorit noch Vorschlag ist, steht beim Hören ausgewählt auf der Skala und bleibt dort. */
    @Test
    fun dialShowsThePlayingStationEvenIfItIsNoFavorite() {
        val r = context.repository
        val player = PlayerViewModel(rule.activity.application)
        val offered = r.favorites + r.forYou(moment(), 60, r.favorites).map { it.id }
        val stranger = r.all.last { it.id !in offered }
        player.browsing = stranger
        val frame = mutableStateOf(AudioFrame())
        rule.setContent { PlayerScreen(player, r, context.settings, frame, {}, {}, Modifier) }
        val onDial = hasAnyAncestor(hasTestTag("dial"))
        rule.onNode(isSelected() and onDial).assertIsDisplayed()
        // Weiterdrehen nimmt ihn nicht weg, sonst spränge die Skala unter dem Finger.
        rule.runOnUiThread { player.browsing = r.favoriteStations().lastOrNull() ?: r.forYou(moment(), 1).first() }
        rule.waitForIdle()
        rule.onNode(hasText(shortName(stranger)) and onDial).assertExists()
        // Auch neue Vorschläge nicht, etwa wenn gerade die neue Senderliste eintrifft.
        rule.runOnUiThread { context.settings.genres = setOf(r.all.flatMap { it.genres }.first()) }
        rule.waitForIdle()
        rule.onNode(hasText(shortName(stranger)) and onDial).assertExists()
    }
}
