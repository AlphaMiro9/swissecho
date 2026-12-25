package ch.swissecho

import androidx.compose.ui.geometry.Offset
import ch.swissecho.visuals.Cluster
import ch.swissecho.visuals.Dot
import ch.swissecho.visuals.bubble
import ch.swissecho.visuals.untangle
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.random.Random

class MapTest {
    private val station = uniffi.swissecho.Station(
        id = "x", name = "x", url = "", homepage = "", genres = emptyList(), region = uniffi.swissecho.Region.DE, canton = "",
        codec = "", bitrate = 0u, hls = false, lat = null, lon = null, logo = "", low = "", channel = "", feeds = emptyList(),
        alternates = emptyList(), aliases = emptyList(),
    )

    @Test
    fun bubblesNeverOverlapAndKeepEveryStation() {
        val random = Random(7)
        repeat(50) {
            val start = List(60) {
                val at = Offset(random.nextFloat() * 400, random.nextFloat() * 250)
                Cluster(at, List(1 + random.nextInt(12)) { Dot(station, at) })
            }
            val done = untangle(start, 1f)
            assertEquals(start.sumOf { it.members.size }, done.sumOf { it.members.size })
            for (a in done) for (b in done) if (a !== b) {
                assertTrue((a.at - b.at).getDistance() >= bubble(a.members.size) + bubble(b.members.size))
            }
        }
    }
}
