package ch.swissecho.profile

import androidx.benchmark.macro.MacrobenchmarkScope
import androidx.benchmark.macro.junit4.BaselineProfileRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.uiautomator.By
import androidx.test.uiautomator.Until
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/** Zeichnet auf, welcher Code beim Start und beim Blättern läuft. */
@RunWith(AndroidJUnit4::class)
class StartProfile {
    @get:Rule
    val rule = BaselineProfileRule()

    @Test
    fun startAndBrowse() = rule.collect("ch.swissecho.bench", maxIterations = 4, stableIterations = 2, includeInStartupProfile = true) {
        pressHome()
        startActivityAndWait()
        setUp()
        scroll()
        for (page in listOf("Podcasts", "Karte|Map", "Favoriten|Favourites", "Entdecken|Discover")) {
            device.wait(Until.findObject(By.desc(page.toPattern())), 3000)?.click() ?: error("$page fehlt")
            device.waitForIdle(1500)
            // Die Suche öffnet die Tastatur; sie verdeckt sonst die Leiste.
            if ("mInputShown=true" in device.executeShellCommand("dumpsys input_method")) device.pressBack()
            scroll()
        }
    }

    /** Einrichtung nur beim allerersten Start; die Mitteilungsfrage ist vorab beantwortet. */
    private fun MacrobenchmarkScope.setUp() {
        // Trifft eine Geste doch einen Sender, bleibt die Testversion still und stört keine andere Wiedergabe.
        for (op in listOf("TAKE_AUDIO_FOCUS", "PLAY_AUDIO")) device.executeShellCommand("appops set ch.swissecho.bench $op ignore")
        device.executeShellCommand("pm grant ch.swissecho.bench android.permission.POST_NOTIFICATIONS")
        val home = By.desc("Entdecken|Discover".toPattern())
        if (device.wait(Until.hasObject(home), 2500)) return
        device.wait(Until.findObject(By.text("Alle|All".toPattern())), 3000).click()
        device.wait(Until.findObject(By.text("Los geht.s|Let.s go".toPattern())), 5000).click()
        check(device.wait(Until.hasObject(home), 5000)) { "Startseite nicht erreicht" }
    }

    /** Wischt über die ganze Seite; auf einem flachen Karussell würde eine Geste zum Antippen. */
    private fun MacrobenchmarkScope.scroll() {
        val (x, top, bottom) = Triple(device.displayWidth / 2, device.displayHeight / 4, device.displayHeight * 3 / 4)
        for ((from, to) in listOf(bottom to top, bottom to top, top to bottom)) {
            device.swipe(x, from, x, to, 12)
            device.waitForIdle(800)
        }
    }
}
