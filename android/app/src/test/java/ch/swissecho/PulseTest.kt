package ch.swissecho

import ch.swissecho.visuals.Pulse
import org.junit.Assert.assertTrue
import org.junit.Test

class PulseTest {
    /** Verdichtete Musik: der Pegel schwankt nur zwischen 0,60 und 0,75, der Ausschlag soll trotzdem gut sichtbar sein. */
    @Test
    fun compressedMusicStillMovesALot() {
        val pulse = Pulse(0.05f, 0.35f)
        val values = List(600) { pulse.step(if (it % 30 < 6) 0.75f else 0.60f, 1 / 60f) }.drop(200)
        assertTrue(values.max() > 0.55f)
        assertTrue(values.min() < 0.25f)
    }

    /** Klassik: Leises Auf und Ab darf die Blüte nicht an den Anschlag treiben. */
    @Test
    fun quietMusicStaysSmall() {
        val pulse = Pulse(0.05f, 0.35f)
        val values = List(900) { pulse.step(0.06f + 0.05f * (1 + kotlin.math.sin(it / 20f)) / 2, 1 / 60f) }.drop(300)
        assertTrue("${values.max()}", values.max() < 0.25f)
    }

    /** Auch lebhafte Musik verbringt nur einen kleinen Teil der Zeit nahe am Maximum. */
    @Test
    fun loudMusicPeaksOnlyOnBeats() {
        val pulse = Pulse(0.05f, 0.35f)
        val values = List(1200) { i -> pulse.step(0.35f + 0.4f * kotlin.math.exp(-(i % 40) / 8f), 1 / 60f) }.drop(300)
        assertTrue(values.max() > 0.5f)
        assertTrue(values.count { it > 0.8f } < values.size / 5)
    }

    @Test
    fun steadyToneAndSilenceStayCalm() {
        val pulse = Pulse(0.05f, 0.35f)
        val values = List(600) { pulse.step(0.5f + if (it % 2 == 0) 0.005f else 0f, 1 / 60f) }.drop(300)
        assertTrue(values.max() < 0.15f)
    }
}
