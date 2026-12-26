package ch.swissecho

import android.content.ContentProvider
import android.content.ContentValues
import android.content.res.AssetFileDescriptor
import android.graphics.Bitmap
import android.net.Uri
import android.os.Binder
import android.os.ParcelFileDescriptor
import ch.swissecho.playback.familiar
import uniffi.swissecho.Station
import java.io.FileNotFoundException

/** Reicht Sender-Icons an Benachrichtigung und Android Auto weiter. Nur lesend, nur eigene Icons. */
@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
class LogoProvider : ContentProvider() {
    override fun onCreate() = true
    override fun getType(uri: Uri) = "image/png"

    override fun openAssetFile(uri: Uri, mode: String): AssetFileDescriptor {
        val name = uri.lastPathSegment.orEmpty()
        if (mode != "r" || !NAME.matches(name)) throw FileNotFoundException(name)
        val context = requireNotNull(context)
        // Sonst liesse sich erfragen, welche eigenen Sender jemand hinzugefügt hat.
        if (name.startsWith("custom-") && !familiar(context, callingPackage.orEmpty(), Binder.getCallingUid())) throw FileNotFoundException(name)
        runCatching { return context.assets.openFd("logos/$name") }
        val station = context.repository.station(name.removeSuffix(".png")) ?: throw FileNotFoundException(name)
        val pipe = openPipeHelper(uri, "image/png", null, context.repository.loadLogo(station)) { out, _, _, _, bitmap ->
            // Bricht der Empfänger ab, ist das kein Fehler.
            runCatching { ParcelFileDescriptor.AutoCloseOutputStream(out).use { bitmap?.compress(Bitmap.CompressFormat.PNG, 100, it) } }
        }
        return AssetFileDescriptor(pipe, 0, AssetFileDescriptor.UNKNOWN_LENGTH)
    }

    override fun query(uri: Uri, p: Array<String>?, s: String?, a: Array<String>?, o: String?) = null
    override fun insert(uri: Uri, values: ContentValues?) = null
    override fun delete(uri: Uri, s: String?, a: Array<String>?) = 0
    override fun update(uri: Uri, values: ContentValues?, s: String?, a: Array<String>?) = 0

    companion object {
        private val NAME = Regex("[A-Za-z0-9-]+\\.png")
        fun uri(station: Station): Uri =
            Uri.parse("content://${BuildConfig.APPLICATION_ID}.logos/${station.id}.png")
    }
}
