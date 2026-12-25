package ch.swissecho

import androidx.media3.datasource.DataSpec
import ch.swissecho.playback.SavedFirst
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import java.io.File

@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
@RunWith(RobolectricTestRunner::class)
class DownloadsTest {
    @Test
    fun savedEpisodeStaysWithItsSource() {
        val file = File.createTempFile("folge", ".audio")
        var found: File? = null
        val saved = SavedFirst { found }
        fun open(at: Long) = saved.resolveDataSpec(
            DataSpec.Builder().setUri("https://a/1.mp3").setPosition(at).build(),
        ).uri.scheme
        assertEquals("https", open(0))
        // Mitten im Hören fertig geladen: bis zum nächsten Anfang bleibt es beim Netz.
        found = file
        assertEquals("https", open(500))
        assertEquals("file", open(0))
        assertEquals("file", open(500))
        // Gelöscht: wieder aus dem Netz.
        file.delete()
        found = null
        assertEquals("https", open(500))
    }

    @Test
    fun downloadsSurviveStorage() {
        val list = listOf(Download("urn:1", Started("https://a/1.mp3", "Folge", "Podcast", "", 60_000, "itunes:1"), 7, "x.audio", true))
        assertEquals(list, downloadsFrom(downloadsJson(list)))
    }
}
