package ch.swissecho

import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

@RunWith(RobolectricTestRunner::class)
class UpdaterTest {
    private val context = RuntimeEnvironment.getApplication()
    private val hour = 60 * 60 * 1000L
    private val start = 1_800_000_000_000L
    private var tries = 0

    private fun at(time: Long, result: UpdateResult) = runBlocking { Updater.runIfDue(context, time) { tries++; result } }

    @Test
    fun failuresWaitAnHourAndSuccessesADay() {
        at(start, UpdateResult.FAILED)
        at(start + 1000, UpdateResult.FAILED)
        assertEquals("Nicht bei jedem Start", 1, tries)
        at(start + hour, UpdateResult.UPDATED)
        assertEquals(2, tries)
        at(start + 24 * hour, UpdateResult.UPDATED)
        assertEquals(2, tries)
        at(start + 25 * hour, UpdateResult.UPDATED)
        assertEquals(3, tries)
        // Uhr zurückgestellt.
        at(start, UpdateResult.UPDATED)
        assertEquals(4, tries)
    }
}
