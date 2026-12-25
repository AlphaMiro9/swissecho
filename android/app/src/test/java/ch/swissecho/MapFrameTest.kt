package ch.swissecho

import androidx.compose.ui.geometry.Offset
import ch.swissecho.visuals.frameOf
import org.junit.Assert.assertEquals
import org.junit.Test

class MapFrameTest {
    @Test
    fun singleHitIsCentredWithoutZoomingTooFar() {
        val (centre, zoom) = frameOf(listOf(Offset(1f, 0.5f)))
        assertEquals(Offset(1f, 0.5f), centre)
        assertEquals(5f, zoom, 0f)
    }

    @Test
    fun hitsAllOverTheCountryShowTheWholeMap() {
        assertEquals(1f, frameOf(listOf(Offset(0f, 0f), Offset(3f, 2f))).second, 0f)
    }
}
