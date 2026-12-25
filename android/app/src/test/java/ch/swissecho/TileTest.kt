package ch.swissecho

import ch.swissecho.visuals.inTone
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import ch.swissecho.visuals.tileFor
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class TileTest {
    private val red = 0xFFB8001C.toInt()

    @Test
    fun solidLogoFillsTileInItsOwnColour() {
        val tile = tileFor(IntArray(64 * 64) { red }, 64, 64)
        assertTrue(tile.fills)
        assertEquals(Color(red), tile.color)
    }

    @Test
    fun wideLogoKeepsItsShapeOnItsEdgeColour() {
        val tile = tileFor(IntArray(160 * 77) { red }, 160, 77)
        assertFalse(tile.fills)
        assertEquals(Color(red), tile.color)
    }

    @Test
    fun framesAreCutAway() {
        val white = 0xFFFFFFFF.toInt()
        val tile = tileFor(IntArray(100 * 100) { if (it / 100 in 10..89 && it % 100 in 10..89) red else white }, 100, 100)
        assertEquals(Color(red), tile.color)
        assertTrue(tile.crop.left >= 10 && tile.crop.right <= 90 && tile.crop.width >= 74)
    }

    @Test
    fun roundLogosLoseTheirCorners() {
        val white = 0xFFFFFFFF.toInt()
        val pixels = IntArray(101 * 101) {
            val x = it % 101 - 50
            val y = it / 101 - 50
            if (x * x + y * y <= 48 * 48) red else white
        }
        val tile = tileFor(pixels, 101, 101)
        assertTrue(tile.round)
        assertEquals(Color(red), tile.color)
    }

    @Test
    fun whiteRingOnColourStaysOnItsColour() {
        val pixels = IntArray(101 * 101) {
            val x = it % 101 - 50
            val y = it / 101 - 50
            if (x * x + y * y in 33 * 33..40 * 40) 0xFFFFFFFF.toInt() else red
        }
        assertEquals(Color(red), tileFor(pixels, 101, 101).color)
    }

    @Test
    fun cutOutLogosStandOnContrast() {
        fun sign(color: Int) = IntArray(64 * 64) { if (it / 64 in 20..40 && it % 64 in 20..it / 64) color else 0 }
        assertTrue(tileFor(sign(0xFFFFFFFF.toInt()), 64, 64).color.luminance() < 0.1f)
        assertTrue(tileFor(sign(0xFF101010.toInt()), 64, 64).color.luminance() > 0.7f)
    }
}

class AccentTest {
    @Test
    fun takesTheColourOfTheLogoNotItsWhite() {
        val logo = IntArray(4000) { if (it % 4 == 0) 0xFFB8001C.toInt() else 0xFFFFFFFF.toInt() }
        val accent = ch.swissecho.visuals.accentFor(logo)!!
        assertTrue(accent.red > 0.6f && accent.green < 0.4f && accent.blue < 0.4f)
    }

    @Test
    fun flowerTakesTheHueButKeepsTheBrightness() {
        fun light(c: Color) = (maxOf(c.red, c.green, c.blue) + minOf(c.red, c.green, c.blue)) / 2
        val red = Color(0xFFB8001C)
        for (system in listOf(Color(0xFFB0C6FF), Color(0xFF2C4678), Color(0xFF445E91))) {
            val tone = system.inTone(red)
            assertEquals(light(system), light(tone), 0.02f)
            assertTrue(tone.red > tone.green && tone.red > tone.blue)
        }
        assertEquals(Color.Red, Color.Red.inTone(Color.Gray))
    }

    @Test
    fun blackAndWhiteLogosHaveNoColour() {
        assertEquals(null, ch.swissecho.visuals.accentFor(IntArray(1000) { if (it % 2 == 0) 0xFF000000.toInt() else 0xFFFFFFFF.toInt() }))
    }
}
