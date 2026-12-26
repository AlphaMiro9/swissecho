package ch.swissecho

import android.content.ComponentName
import android.graphics.Bitmap
import ch.swissecho.playback.PlaybackService
import org.robolectric.Shadows.shadowOf
import java.nio.ByteBuffer

/** Ohne Gerät gibt es keinen Wiedergabedienst; die Oberfläche kommt auch ohne aus. */
@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
class TestApp : App() {
    override fun onCreate() {
        // Robolectric sucht die Puffer-Klassen erst beim ersten Gebrauch; geschieht das in einem Hintergrund-Thread,
        // findet es sie nicht und reisst den Testprozess mit.
        Bitmap.createBitmap(1, 1, Bitmap.Config.ARGB_8888).copyPixelsToBuffer(ByteBuffer.allocateDirect(4))
        super.onCreate()
        shadowOf(this).declareComponentUnbindable(ComponentName(this, PlaybackService::class.java))
        // Sonst holt die App mitten im Test die echte Senderliste aus dem Netz.
        getSharedPreferences("update", MODE_PRIVATE).edit().putLong("checked", System.currentTimeMillis()).commit()
    }
}
