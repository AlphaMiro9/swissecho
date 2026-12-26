package ch.swissecho

import java.io.FileNotFoundException
import org.robolectric.Robolectric
import org.robolectric.shadows.ShadowBinder
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

@RunWith(RobolectricTestRunner::class)
class LogoProviderTest {
    private val context = RuntimeEnvironment.getApplication()

    @Test
    fun strangersCannotAskForOwnStations() {
        val provider = Robolectric.buildContentProvider(LogoProvider::class.java).create().get()
        val station = context.repository.run { customStation("Meiner", "https://e.org/x").also(::saveOwn) }
        val own = LogoProvider.uri(station)
        provider.openAssetFile(own, "r").close()
        ShadowBinder.setCallingUid(10_321)
        try {
            assertTrue(runCatching { provider.openAssetFile(own, "r") }.exceptionOrNull() is FileNotFoundException)
            // Mitgelieferte Icons sind kein Geheimnis.
            provider.openAssetFile(LogoProvider.uri(context.repository.all.first()), "r").close()
        } finally {
            ShadowBinder.reset()
            context.repository.clearOwn()
        }
    }
}
