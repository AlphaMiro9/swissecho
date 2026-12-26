package ch.swissecho

import android.content.res.XmlResourceParser
import java.net.URL
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.xmlpull.v1.XmlPullParser

@RunWith(RobolectricTestRunner::class)
class NetworkTest {
    private val context = RuntimeEnvironment.getApplication()

    /** Server, zu denen nie unverschlüsselt verbunden wird. */
    private fun secured(): Set<String> {
        val xml: XmlResourceParser = context.resources.getXml(R.xml.network)
        val found = mutableSetOf<String>()
        var strict = false
        while (xml.next() != XmlPullParser.END_DOCUMENT) {
            if (xml.eventType == XmlPullParser.START_TAG && xml.name == "domain-config") {
                strict = !xml.getAttributeBooleanValue(null, "cleartextTrafficPermitted", true)
            } else if (xml.eventType == XmlPullParser.TEXT && strict) {
                found += xml.text.trim()
            }
        }
        return found
    }

    @Test
    fun ownServicesAreAlwaysEncrypted() {
        assertTrue(secured().containsAll(listOf("github.com", "githubusercontent.com", "itunes.apple.com", "srgssr.ch", "api.laut.fm", "radio-browser.info")))
    }

    @Test
    fun noStationLosesAnAddress() {
        val secured = secured()
        val lost = context.repository.all.flatMap { listOf(it.url, it.low) + it.alternates + it.feeds }.filter { it.startsWith("http://") }
            .filter { url -> URL(url).host.let { h -> secured.any { h == it || h.endsWith(".$it") } } }
        assertEquals(emptyList<String>(), lost)
    }

    @Test
    fun redirectsNeverDropEncryption() {
        fun to(from: String, location: String) = Programme.redirected(URL(from), location)
        assertEquals("https://b.ch/x", to("https://a.ch/f", "http://b.ch/x"))
        assertEquals("http://b.ch/x", to("http://a.ch/f", "http://b.ch/x"))
        assertEquals("https://a.ch/neu", to("https://a.ch/f", "/neu"))
        assertTrue(runCatching { to("https://a.ch/f", "file:///etc/hosts") }.isFailure)
    }
}
