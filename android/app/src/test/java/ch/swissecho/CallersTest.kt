package ch.swissecho

import android.content.pm.ApplicationInfo
import android.content.pm.PackageInfo
import android.os.Bundle
import android.os.Process
import androidx.media3.common.util.UnstableApi
import androidx.media3.session.MediaSession.ControllerInfo
import ch.swissecho.playback.familiar
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf

@androidx.annotation.OptIn(UnstableApi::class)
@RunWith(RobolectricTestRunner::class)
class CallersTest {
    private val context = RuntimeEnvironment.getApplication()

    private fun install(name: String, uid: Int, system: Boolean = false) {
        val info = ApplicationInfo().apply {
            packageName = name
            this.uid = uid
            flags = if (system) ApplicationInfo.FLAG_SYSTEM else 0
        }
        shadowOf(context.packageManager).apply {
            installPackage(PackageInfo().apply { packageName = name; applicationInfo = info })
            setPackagesForUid(uid, name)
        }
    }

    private fun caller(name: String, uid: Int, trusted: Boolean = false) =
        familiar(context, ControllerInfo.createTestOnlyControllerInfo(name, 0, uid, 1, 1, trusted, Bundle.EMPTY, true))

    @Test
    fun strangersSeeNothing() {
        install("org.example.torch", 10_201)
        assertFalse(caller("org.example.torch", 10_201))
        assertFalse(caller("org.example.unknown", 10_299))
        // Ein geliehener Name hilft nicht.
        assertFalse(caller("com.google.android.projection.gearhead", 10_201))
        assertFalse(caller(context.packageName, 10_201))
    }

    @Test
    fun appSystemCarAndWatchGetIn() {
        install("com.google.android.projection.gearhead", 10_202)
        install("com.example.car.media", 10_203, system = true)
        install("org.example.torch", 10_201)
        assertTrue(caller(context.packageName, Process.myUid()))
        assertTrue(caller("com.android.bluetooth", 1002))
        assertTrue(caller("com.google.android.projection.gearhead", 10_202))
        assertTrue(caller("com.example.car.media", 10_203))
        // Der Nutzer hat ihr den Zugriff auf Mitteilungen gegeben, etwa für eine Uhr.
        assertTrue(caller("org.example.torch", 10_201, trusted = true))
        // Tasten und Mitteilung bis Android 8.1.
        assertTrue(caller(ControllerInfo.LEGACY_CONTROLLER_PACKAGE_NAME, -1))
    }
}
