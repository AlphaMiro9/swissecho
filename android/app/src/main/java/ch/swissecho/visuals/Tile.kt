package ch.swissecho.visuals

import android.graphics.Bitmap
import androidx.compose.ui.graphics.Color
import java.util.Collections
import java.util.WeakHashMap
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.sin

/** Ausschnitt eines Bildes; rechts und unten ausschliesslich. */
data class Crop(val left: Int, val top: Int, val right: Int, val bottom: Int) {
    val width: Int get() = right - left
    val height: Int get() = bottom - top
}

/** Wie ein Logo ohne Rand auf seiner Kachel liegt. */
class Tile(
    val color: Color,
    /** Der Teil des Bildes ohne mitgelieferten Rand. */
    val crop: Crop,
    /** Fast quadratisch: füllt die Kachel ganz aus. */
    val fills: Boolean = false,
    /** Rundes Logo: Die Ecken des Bildes bleiben weg. */
    val round: Boolean = false,
    /** Rand genau einfarbig: Das Bild darf kleiner stehen, ohne dass man eine Kante sieht. */
    val seamless: Boolean = false,
    /** Freigestelltes Zeichen: braucht etwas Luft ringsum. */
    val floating: Boolean = false,
)

// Beide heben sich vom hellen wie vom dunklen Seitengrund ab.
private val LIGHT = Color(0xFFFFFFFF)
private val DARK = Color(0xFF34333B)
private val known = Collections.synchronizedMap(WeakHashMap<Bitmap, Tile>())

fun tileFor(logo: Bitmap): Tile = known[logo] ?: run {
    val w = logo.width
    val h = logo.height
    val pixels = IntArray(w * h).also { logo.getPixels(it, 0, w, 0, 0, w, h) }
    tileFor(pixels, w, h).also { known[logo] = it }
}

private class Pixels(val data: IntArray, val w: Int, val h: Int) {
    /** Rahmen um alles, was nicht Grund ist; null, wenn nichts übrig bleibt. */
    fun bounds(within: Crop, ground: (Int) -> Boolean): Crop? {
        var left = within.right
        var right = within.left
        var top = within.bottom
        var bottom = within.top
        for (y in within.top until within.bottom) for (x in within.left until within.right) {
            if (ground(data[y * w + x])) continue
            if (x < left) left = x
            if (x >= right) right = x + 1
            if (y < top) top = y
            if (y >= bottom) bottom = y + 1
        }
        return if (right > left && bottom > top) Crop(left, top, right, bottom) else null
    }

    /** Mittlere Hälfte jeder Kante: Runde Ecken sollen nicht zählen. */
    fun edge(c: Crop) = buildList {
        for (x in c.left + c.width / 4 until c.right - c.width / 4) {
            add(data[c.top * w + x])
            add(data[(c.bottom - 1) * w + x])
        }
        for (y in c.top + c.height / 4 until c.bottom - c.height / 4) {
            add(data[y * w + c.left])
            add(data[y * w + c.right - 1])
        }
    }

    /** Farben auf einem Kreis; [share] 1 berührt die Kanten. */
    fun circle(c: Crop, share: Float) = List(48) {
        val a = it * 2 * PI / 48
        val x = (c.left + c.width * (0.5 + 0.5 * share * cos(a))).toInt().coerceIn(c.left, c.right - 1)
        val y = (c.top + c.height * (0.5 + 0.5 * share * sin(a))).toInt().coerceIn(c.top, c.bottom - 1)
        data[y * w + x]
    }

    fun corners(c: Crop) = listOf(
        data[c.top * w + c.left], data[c.top * w + c.right - 1],
        data[(c.bottom - 1) * w + c.left], data[(c.bottom - 1) * w + c.right - 1],
    )
}

private fun clear(p: Int) = p ushr 24 < 60

/** Nur helle Ränder stören auf dunklem Grund; farbige gehören zum Logo. */
private fun pale(p: Int) = minOf(p shr 16 and 0xFF, p shr 8 and 0xFF, p and 0xFF) > 215

private fun near(a: Int, b: Int) =
    abs((a shr 16 and 0xFF) - (b shr 16 and 0xFF)) + abs((a shr 8 and 0xFF) - (b shr 8 and 0xFF)) + abs((a and 0xFF) - (b and 0xFF)) < 60

/** Häufigste deckende Farbe und ihr Anteil; ein Mittelwert ergäbe bei bunten Rändern Matsch. */
private fun common(pixels: List<Int>): Pair<Int, Float>? {
    val solid = pixels.filter { it ushr 24 > 200 }
    if (solid.isEmpty()) return null
    val group = solid.groupBy { it shr 4 and 0x0F0F0F }.maxBy { it.value.size }.value
    fun mean(shift: Int) = group.sumOf { it shr shift and 0xFF } / group.size
    val color = (0xFF shl 24) or (mean(16) shl 16) or (mean(8) shl 8) or mean(0)
    return color to solid.count { near(it, color) } / pixels.size.toFloat()
}

/** Bestimmt die Kachel aus ARGB-Bildpunkten: erst durchsichtige, dann einfarbige Ränder abschneiden. */
fun tileFor(pixels: IntArray, w: Int, h: Int): Tile {
    val image = Pixels(pixels, w, h)
    val whole = Crop(0, 0, w, h)
    val box = image.bounds(whole, ::clear) ?: return Tile(LIGHT, whole)
    fun square(c: Crop) = c.width * 100 / c.height in 90..111
    fun disc(c: Crop, ground: (Int) -> Boolean): Tile? {
        if (c.width * 100 / c.height !in 93..107 || !image.corners(c).all(ground)) return null
        val ring = image.circle(c, 0.93f).filterNot(ground)
        val (color, share) = common(ring) ?: return null
        // Einzelne Lücken sind erlaubt, wenn der Ring sonst einfarbig ist, etwa bei einem Kreuz im Kreis.
        if (ring.size < 45 && (ring.size < 32 || share < 0.8f)) return null
        return Tile(Color(color), c, fills = true, round = true)
    }
    disc(box, ::clear)?.let { return it }
    // Rundes Logo auf einfarbigem Grund, auch wenn es die Kanten berührt.
    val corners = image.corners(box)
    if (pale(corners[0]) && corners.all { !clear(it) && near(it, corners[0]) }) {
        val ground = { p: Int -> clear(p) || near(p, corners[0]) }
        image.bounds(box, ground)?.let { disc(it, ground) }?.let { return it }
    }
    val edge = image.edge(box)
    val solid = edge.count { it ushr 24 > 200 } >= edge.size * 0.85f
    val main = common(edge)
    if (solid && main != null) {
        val (ground, share) = main
        if (share > 0.9f && pale(ground)) {
            val plain = { p: Int -> clear(p) || near(p, ground) }
            // Ein kleines Zeichen in der Mitte ist kein gerahmtes Bild.
            val inner = image.bounds(box, plain)?.takeIf { it != box && it.width > box.width * 0.45f && it.height > box.height * 0.3f }
            if (inner != null) {
                val border = image.edge(inner)
                val frame = common(border)
                if (frame != null && !near(frame.first, ground) && border.count(plain) < border.size * 0.1f) {
                    // Die äusserste Reihe ist oft noch mit dem Rand vermischt.
                    val inset = maxOf(1, inner.height / 40)
                    val clean = Crop(inner.left + inset, inner.top + inset, inner.right - inset, inner.bottom - inset)
                    return Tile(Color(frame.first), clean, square(clean))
                }
            }
        }
        val exact = edge.all { p -> (0..16 step 8).all { abs((p shr it and 0xFF) - (ground shr it and 0xFF)) < 6 } }
        return Tile(Color(ground), box, square(box), seamless = exact)
    }
    // Freigestellt: heller Grund für dunkle Zeichen, dunkler für helle.
    var light = 0.0
    var weight = 0.0
    for (p in pixels) {
        val alpha = (p ushr 24) / 255.0
        light += alpha * (0.299 * (p shr 16 and 0xFF) + 0.587 * (p shr 8 and 0xFF) + 0.114 * (p and 0xFF)) / 255
        weight += alpha
    }
    return Tile(if (weight > 0 && light / weight > 0.62) DARK else LIGHT, box, floating = true)
}

/** Kräftigste Farbe eines Logos, für dunklen Grund gedämpft; null bei Schwarzweiss. */
fun accentFor(logo: Bitmap): Color? {
    val w = logo.width
    val h = logo.height
    val pixels = IntArray(w * h).also { logo.getPixels(it, 0, w, 0, 0, w, h) }
    return accentFor(pixels)
}

fun accentFor(pixels: IntArray): Color? {
    val weights = FloatArray(24)
    val hues = FloatArray(24)
    var colourful = 0f
    for (p in pixels) {
        if (p ushr 24 < 128) continue
        val r = (p shr 16 and 0xFF) / 255f
        val g = (p shr 8 and 0xFF) / 255f
        val b = (p and 0xFF) / 255f
        val high = maxOf(r, g, b)
        val range = high - minOf(r, g, b)
        // Grautöne und fast Schwarzes tragen keine Farbe.
        if (range < 0.18f) continue
        val hue = when (high) {
            r -> ((g - b) / range + 6f) % 6f
            g -> (b - r) / range + 2f
            else -> (r - g) / range + 4f
        } * 60f
        val bin = (hue / 15f).toInt().coerceIn(0, 23)
        weights[bin] += range
        hues[bin] += hue * range
        colourful += range
    }
    if (colourful < pixels.size * 0.01f) return null
    val best = weights.indices.maxBy { weights[it] }
    return Color.hsl((hues[best] / weights[best]).coerceIn(0f, 360f), 0.62f, 0.52f)
}
