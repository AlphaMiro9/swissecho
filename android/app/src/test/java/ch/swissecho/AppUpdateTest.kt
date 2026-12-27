package ch.swissecho

import android.content.Intent
import android.content.pm.PackageInstaller
import java.io.File
import java.io.IOException
import java.security.MessageDigest
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import uniffi.swissecho.Package
import uniffi.swissecho.releasePackage

@RunWith(RobolectricTestRunner::class)
class AppUpdateTest {
    private val context = RuntimeEnvironment.getApplication()
    private val file = File(context.cacheDir, "test.apk")

    private fun answer(status: Int) = AppUpdate.answered(Intent().putExtra(PackageInstaller.EXTRA_STATUS, status))

    @After
    fun reset() = answer(PackageInstaller.STATUS_SUCCESS)

    private fun fetch(data: ByteArray, found: Package) = runBlocking { AppUpdate.fetch(data.inputStream(), found, file) {} }

    @Test
    fun onlyTheAnnouncedFileIsAccepted() {
        val data = ByteArray(300_000) { it.toByte() }
        val sum = MessageDigest.getInstance("SHA-256").digest(data).joinToString("") { "%02x".format(it) }
        val found = Package("", data.size.toULong(), sum)
        fetch(data, found)
        assertArrayEquals(data, file.readBytes())
        assertThrows(IOException::class.java) { fetch(data.copyOf(299_999), found) }
        assertThrows(IOException::class.java) { fetch(data + 1, found) }
        assertThrows(IOException::class.java) { fetch(data.clone().also { it[5] = 0 }, found) }
    }

    @Test
    fun noPackageWithoutChecksumOrNewerVersion() {
        fun answer(digest: String) = """{"tag_name":"v2.0.0","assets":[{"name":"SwissEcho-2.0.0.apk","size":3,"digest":$digest,
            "browser_download_url":"https://github.com/AlphaMiro9/swissecho/releases/download/v2.0.0/SwissEcho-2.0.0.apk"}]}"""
        assertEquals("ab", releasePackage(answer("\"sha256:AB\""), "1.2.0", ".apk")?.sha256)
        assertNull(releasePackage(answer("null"), "1.2.0", ".apk"))
        assertNull(releasePackage(answer("\"sha256:AB\""), "2.0.0", ".apk"))
    }

    /** Erst die Einstellung für mobile Daten, dann die Erlaubnis: Ohne beide wird nichts geladen. */
    @Test
    fun nothingIsLoadedWithoutPermissionOrOverMobileData() {
        assertTrue("Robolectric stellt mobile Daten nach", context.metered)
        shadowOf(context.packageManager).setCanRequestPackageInstalls(false)
        context.settings.wifiOnly = true
        AppUpdate.start(context)
        assertEquals(AppUpdate.State.Idle, AppUpdate.state)
        context.settings.wifiOnly = false
        AppUpdate.start(context)
        assertEquals(AppUpdate.State.NeedsPermission, AppUpdate.state)
    }

    @Test
    fun theAnswerOfTheSystemDecides() {
        answer(PackageInstaller.STATUS_FAILURE_INVALID)
        assertEquals(AppUpdate.State.Failed, AppUpdate.state)
        answer(PackageInstaller.STATUS_FAILURE_ABORTED)
        assertEquals("Wer Nein sagt, behält das Angebot", AppUpdate.State.Idle, AppUpdate.state)
        val question = Intent("frage")
        AppUpdate.answered(Intent().putExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_PENDING_USER_ACTION).putExtra(Intent.EXTRA_INTENT, question))
        assertTrue(AppUpdate.state is AppUpdate.State.Confirm)
    }
}
