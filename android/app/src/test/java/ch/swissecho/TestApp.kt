package ch.swissecho

import android.content.ComponentName
import ch.swissecho.playback.PlaybackService
import org.robolectric.Shadows.shadowOf

/** Ohne Gerät gibt es keinen Wiedergabedienst; die Oberfläche kommt auch ohne aus. */
@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
class TestApp : App() {
    override fun onCreate() {
        super.onCreate()
        shadowOf(this).declareComponentUnbindable(ComponentName(this, PlaybackService::class.java))
    }
}
