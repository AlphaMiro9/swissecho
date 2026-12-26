package ch.swissecho

import android.content.Context
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

@RunWith(RobolectricTestRunner::class)
class OwnStationTest {
    private val context = RuntimeEnvironment.getApplication()
    private fun fresh() = Repository(context, context.settings, context.learning)

    @Test
    fun differentAddressesNeverShareAnId() {
        // Beide haben denselben 32-Bit-Hash.
        val a = "https://e.org/Aa"
        val b = "https://e.org/BB"
        assertEquals(a.hashCode(), b.hashCode())
        val repository = context.repository
        repository.saveOwn(repository.customStation("A", a))
        repository.saveOwn(repository.customStation("B", b))
        assertEquals(2, repository.ownCount)
        repository.clearOwn()
    }

    @Test
    fun favoritesOfOlderVersionsStay() {
        val url = "https://e.org/live"
        val old = "custom-" + url.hashCode().toUInt().toString(16)
        val prefs = context.getSharedPreferences("swissecho", Context.MODE_PRIVATE)
        prefs.edit().putString("own", """[{"name":"Meiner","url":"$url"}]""")
            .putString("groups", """[{"name":"","ids":["$old"]}]""").putString("recent", old).commit()
        val repository = fresh()
        assertEquals(listOf("Meiner"), repository.favoriteStations().map { it.name })
        assertEquals(listOf("Meiner"), repository.recent.map { it.name })
        // Umgestellt, damit Herz und Entfernen denselben Sender meinen.
        val id = repository.station(old)!!.id
        assertTrue(id != old && id in repository.favorites)
    }

    @Test
    fun oldBackupsFindTheirStations() {
        val url = "https://e.org/sicherung"
        val old = "custom-" + url.hashCode().toUInt().toString(16)
        val repository = context.repository
        assertTrue(repository.importBackup("""{"swissecho":1,"favorites":["$old"],"own":[{"name":"Alt","url":"$url"}],"region":"","genres":[]}"""))
        val station = repository.station(old)!!
        assertTrue(station.id in repository.favorites)
        repository.clearOwn()
        assertFalse(station.id in repository.favorites)
    }
}
