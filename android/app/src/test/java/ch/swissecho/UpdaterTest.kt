package ch.swissecho

import android.content.Context
import java.time.LocalDate
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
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
    fun onlyPlausibleDatesReplaceTheCatalog() {
        fun newer(built: String) = Updater.newer(built, "2026-12-26", LocalDate.of(2026, 12, 27))
        assertTrue(newer("2026-12-26") && newer("2026-12-27") && newer("2026-12-29"))
        assertFalse("Rückstufung", newer("2026-12-25"))
        assertFalse("sperrte spätere aus", newer("2099-01-01"))
        assertFalse(newer("neu") || newer("") || newer("9"))
    }

    @Test
    fun failuresWaitAnHourAndSuccessesADay() {
        context.getSharedPreferences("update", Context.MODE_PRIVATE).edit().clear().commit()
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
