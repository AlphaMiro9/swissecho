package ch.swissecho

import ch.swissecho.ui.notesHtml
import kotlin.system.measureNanoTime
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class NotesTest {
    /** Jeweils so lang, wie die App Shownotes höchstens behält. */
    @Test
    fun hostileNotesAreFast() {
        for (part in listOf("<a", "<script>", "<b><style ", "<img ", "&a", "https://", "</", "<b>http://a,")) {
            val raw = "<b>x</b>" + part.repeat(20_000 / part.length)
            // Der beste Lauf zählt: Ein ausgelasteter Rechner bremst einzelne, quadratische Laufzeit alle.
            val millis = (1..5).minOf { measureNanoTime { notesHtml(raw) } } / 1_000_000
            assertTrue("$part: $millis ms", millis < 100)
        }
    }

    @Test
    fun scriptsAndImagesDisappearLinksStay() {
        assertEquals("<p>a</p>b", notesHtml("<p>a</p><SCRIPT src='x'>alert(1)</script><style>p{}</STYLE><img src='y'>b"))
        assertEquals("<b>x</b> <a href=\"https://e.org/a\">https://e.org/a</a>.", notesHtml("<b>x</b> https://e.org/a."))
        assertEquals("<a href=\"https://e.org\">hier</a>", notesHtml("<a href=\"https://e.org\">hier</a>"))
    }
}
