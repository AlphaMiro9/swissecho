package ch.swissecho

import android.content.pm.ApplicationInfo
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.xmlpull.v1.XmlPullParser

/** Seedvault und Google sichern alles ausser dem, was hier steht. */
@RunWith(RobolectricTestRunner::class)
class BackupRulesTest {
    private val context = RuntimeEnvironment.getApplication()
    private val excluded = setOf("sharedpref/place.xml", "sharedpref/downloads.xml", "external/Podcasts")

    /** Ausnahmen je Abschnitt; eine einzige "include"-Zeile schlösse alles Übrige aus. */
    private fun rules(id: Int): Map<String, Set<String>> {
        val xml = context.resources.getXml(id)
        val found = mutableMapOf<String, MutableSet<String>>()
        var section = ""
        while (xml.next() != XmlPullParser.END_DOCUMENT) {
            if (xml.eventType != XmlPullParser.START_TAG) continue
            assertTrue("include", xml.name != "include")
            if (xml.name == "exclude") found.getOrPut(section) { mutableSetOf() } += xml.getAttributeValue(null, "domain") + "/" + xml.getAttributeValue(null, "path")
            else section = xml.name
            // Seedvault verschlüsselt selbst, meldet das aber nicht jeder Android-Version.
            assertEquals(null, xml.getAttributeValue(null, "disableIfNoEncryptionCapabilities"))
        }
        return found
    }

    @Test
    fun everythingElseIsBackedUp() {
        assertTrue(context.applicationInfo.flags and ApplicationInfo.FLAG_ALLOW_BACKUP != 0)
        assertEquals(mapOf("full-backup-content" to excluded), rules(R.xml.backup))
        assertEquals(mapOf("cloud-backup" to excluded, "device-transfer" to excluded), rules(R.xml.data_extraction))
    }
}
