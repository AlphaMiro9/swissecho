package ch.swissecho

import ch.swissecho.playback.roomToRecord
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class RecorderTest {
    @Test
    fun recordingEndsBeforeStorageIsFull() {
        assertTrue(roomToRecord(100L shl 20))
        assertFalse(roomToRecord(20L shl 20))
        assertFalse(roomToRecord(0))
    }
}
