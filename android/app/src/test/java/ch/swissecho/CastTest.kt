package ch.swissecho

import androidx.media3.common.MediaItem
import androidx.media3.common.util.UnstableApi
import ch.swissecho.playback.CLIP
import ch.swissecho.playback.castMedia
import ch.swissecho.playback.toMediaItem
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

@androidx.annotation.OptIn(UnstableApi::class)
@RunWith(RobolectricTestRunner::class)
class CastTest {
    @Test
    fun stationsAreLiveWithTheRightFormat() {
        val all = RuntimeEnvironment.getApplication().repository.all
        val hls = castMedia(all.first { it.hls }.toMediaItem(), 9000, 1f)!!
        assertEquals("application/x-mpegurl", hls.contentType)
        val aac = all.first { !it.hls && it.codec.startsWith("AAC") }
        val media = castMedia(aac.toMediaItem(), 9000, 1f)!!
        assertEquals(listOf(aac.url, "audio/aac", aac.name), listOf(media.url, media.contentType, media.title))
        assertTrue(media.live)
        // Das Logo liegt nur auf dem Handy; diese Adresse nützt dem Gerät nichts.
        assertEquals("", media.image)
        assertEquals(0.0, media.position, 0.0)
    }

    @Test
    fun episodesContinueWhereTheyWereAndRecordingsStayOnThePhone() {
        val item = Started("https://a/f.mp3", "Folge", "Sendung", "https://a/b.jpg", 60_000).toMediaItem()
        fun MediaItem.playable() = buildUpon().setUri(requestMetadata.mediaUri).build()
        val media = castMedia(item.playable(), 50_500, 1.5f)!!
        assertFalse(media.live)
        assertEquals(50.5, media.position, 0.0)
        assertEquals(1.5, media.speed, 0.0)
        assertEquals(listOf("Folge", "Sendung", "https://a/b.jpg"), listOf(media.title, media.subtitle, media.image))
        val recording = MediaItem.Builder().setMediaId(CLIP + "content://a/1").setUri("content://a/1").build()
        assertNull(castMedia(recording, 0, 1f))
    }
}
