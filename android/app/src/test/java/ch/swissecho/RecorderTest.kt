package ch.swissecho

import ch.swissecho.playback.Patience
import ch.swissecho.playback.roomToRecord
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.shadows.ShadowSystemClock
import java.time.Duration

@RunWith(RobolectricTestRunner::class)
class RecorderTest {
    @Test
    fun waitingForTheEncoderEnds() {
        val wait = Patience(5000)
        assertFalse(wait.over)
        ShadowSystemClock.advanceBy(Duration.ofMillis(5001))
        assertTrue(wait.over)
    }

    @Test
    fun recordingEndsBeforeStorageIsFull() {
        assertTrue(roomToRecord(100L shl 20))
        assertFalse(roomToRecord(20L shl 20))
        assertFalse(roomToRecord(0))
    }
}
