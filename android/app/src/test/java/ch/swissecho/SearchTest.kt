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
        // Ohne Treffer folgt die zweite, nachsichtige Runde; auch sie muss schnell sein.
        repository.search("xqzxqz ".repeat(200_000), null, null, null)
        val millis = (System.nanoTime() - start) / 1_000_000
        assertTrue("$millis ms", millis < 1000)
        assertEquals("Radio SRF 3", repository.search("srf 3", null, null, null).first().name)
    }

    /** Katalog und eigene Sender verzeihen gleich viel. */
    @Test
    fun forgivesTyposInCatalogAndOwnStations() {
        val repository = RuntimeEnvironment.getApplication().repository
        assertEquals("Radio Zürisee", repository.search("zrsee", null, null, null).first().name)
        val own = repository.customStation("Kellerfunk", "https://e.org/keller")
        repository.saveOwn(own)
        assertEquals("Kellerfunk", repository.search("kelerfnuk", null, null, null).first().name)
        repository.clearOwn()
    }
}
