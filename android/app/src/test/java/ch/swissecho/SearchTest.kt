package ch.swissecho

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

@RunWith(RobolectricTestRunner::class)
class SearchTest {
    @Test
    fun endlessQueriesDoNotBlock() {
        val repository = RuntimeEnvironment.getApplication().repository
        val start = System.nanoTime()
        repository.search("radio srf ".repeat(200_000), null, null, null)
        val millis = (System.nanoTime() - start) / 1_000_000
        assertTrue("$millis ms", millis < 1000)
        assertEquals("Radio SRF 3", repository.search("srf 3", null, null, null).first().name)
    }
}
