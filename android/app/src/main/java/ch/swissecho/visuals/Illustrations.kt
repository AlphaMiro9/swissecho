package ch.swissecho.visuals

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.platform.LocalContext
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.min
import kotlin.math.sin

/*
 * Flache Illustrationen in den Systemfarben. Alle sind auf einer Fläche von 200 × 140 gezeichnet
 * und reiner Schmuck: Der Text daneben sagt dasselbe, darum haben sie keine Beschreibung.
 */

private const val WIDTH = 200f
private const val HEIGHT = 140f

@Composable
private fun still(): Boolean {
    val resolver = LocalContext.current.contentResolver
    return !motion || android.provider.Settings.Global.getFloat(resolver, android.provider.Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f
}

/** Sekunden seit dem Erscheinen; steht, wenn das Gerät Bewegung reduziert oder [running] aus ist. */
@Composable
private fun rememberSeconds(running: Boolean = true): State<Float> {
    val time = remember { mutableFloatStateOf(0f) }
    val still = still()
    LaunchedEffect(running, still) {
        if (!running || still) return@LaunchedEffect
        var last = 0L
        while (true) {
            withFrameNanos { now ->
                // 30 Bilder pro Sekunde genügen für ruhige Bewegung.
                if (last == 0L || now - last > 30_000_000) {
                    if (last != 0L) time.floatValue += ((now - last) / 1e9f).coerceAtMost(0.1f)
                    last = now
                }
            }
        }
    }
    return time
}

/** Läuft beim Erscheinen einmal federnd von 0 nach 1. */
@Composable
private fun rememberEntry(): Animatable<Float, *> {
    val still = still()
    val value = remember { Animatable(if (still) 1f else 0f) }
    LaunchedEffect(Unit) { value.animateTo(1f, spring(Spring.DampingRatioLowBouncy, Spring.StiffnessVeryLow)) }
    return value
}

/** Ruhiger Flächenton; der "Container" des Systems ist je nach Hintergrundbild grell. */
private val ColorScheme.soft: Color get() = mix(surface, tertiary, 0.3f)

@Composable
private fun Picture(modifier: Modifier, draw: DrawScope.(ColorScheme) -> Unit) {
    val colors = MaterialTheme.colorScheme
    // Wo nur die Höhe feststeht, ergibt sich die Breite aus dem Seitenverhältnis.
    Canvas(modifier.aspectRatio(WIDTH / HEIGHT, matchHeightConstraintsFirst = true)) {
        val factor = min(size.width / WIDTH, size.height / HEIGHT)
        withTransform({
            translate((size.width - WIDTH * factor) / 2, (size.height - HEIGHT * factor) / 2)
            scale(factor, factor, Offset.Zero)
        }) { draw(colors) }
    }
}

private fun DrawScope.dot(x: Float, y: Float, r: Float, color: Color) = drawCircle(color, r, Offset(x, y))

private fun DrawScope.box(x: Float, y: Float, w: Float, h: Float, r: Float, color: Color) =
    drawRoundRect(color, Offset(x, y), Size(w, h), CornerRadius(r))

private fun DrawScope.stroke(x1: Float, y1: Float, x2: Float, y2: Float, width: Float, color: Color) =
    drawLine(color, Offset(x1, y1), Offset(x2, y2), width, StrokeCap.Round)

private fun line(width: Float) = Stroke(width, cap = StrokeCap.Round, join = StrokeJoin.Round)

private fun shape(data: String): Path = PathParser().parsePathString(data).toPath()

/** Blüte wie im Ring des Players. */
private fun DrawScope.cookie(x: Float, y: Float, r: Float, petals: Int, depth: Float, color: Color, turn: Float = 0f) {
    val path = Path()
    for (i in 0 until 120) {
        val t = i * 2f * PI.toFloat() / 120
        val d = r * (1 + depth * cos(petals * t))
        val px = x + d * cos(t + turn)
        val py = y + d * sin(t + turn)
        if (i == 0) path.moveTo(px, py) else path.lineTo(px, py)
    }
    path.close()
    drawPath(path, color)
}

private val HEART = shape("M100,104C50,74 62,38 84,40C94,41 100,50 100,54C100,50 106,41 116,40C138,38 150,74 100,104Z")
private val HEADBAND = shape("M62,76C54,22 146,22 138,76")
private val CAP = shape("M66,52Q92,6 142,34Q124,34 132,50Z")
private val EYES = shape("M84,68q6,6 12,0M106,68q6,6 12,0")
private val STAND = shape("M70,70C70,110 130,110 130,70M100,102V120")
private val PEAK_LEFT = shape("M4,132L48,56Q54,48 60,56L104,132Z")
private val PEAK_RIGHT = shape("M96,132L140,56Q146,48 152,56L196,132Z")
private val HILL_FRONT = shape("M0,140Q34,98 78,116T150,106T200,140Z")
private val TAPE_FOOT = shape("M56,120L62,102H138L144,120Z")

/** 1. Willkommen: die Blüte des Players sendet Echo-Wellen aus, in ihrer Mitte das Radio. */
@Composable
fun EchoRadio(modifier: Modifier = Modifier) {
    val time = rememberSeconds()
    val entry = rememberEntry()
    Picture(modifier) { c ->
        val t = time.value
        val up = entry.value
        for (i in 0..2) {
            val now = (t * 0.16f + i / 3f) % 1f
            cookie(100f, 70f, 62f + 44f * now, 9, 0.07f, c.primary.copy(alpha = 0.26f * (1f - now)), t * 0.05f)
        }
        val breath = 1f + 0.02f * sin(t * 1.7f)
        cookie(100f, 70f, 66f * up * breath, 9, 0.08f, c.primaryContainer, t * 0.08f)
        cookie(100f, 70f, 55f * up, 9, 0.07f, mix(c.primaryContainer, c.primary, 0.45f), -t * 0.11f)
        withTransform({ scale(up, up, Offset(100f, 70f)) }) {
            stroke(82f, 50f, 122f, 26f, 4f, c.onSurface)
            dot(122f, 26f, 4f, c.onSurface)
            box(62f, 48f, 76f, 50f, 15f, c.onSurface)
            dot(84f, 73f, 15f, c.surface)
            cookie(84f, 73f, 8f, 6, 0.12f, c.primary, t * 0.9f)
            box(107f, 60f, 22f, 6f, 3f, c.surface)
            dot(112f, 82f, 5f, c.surface)
            dot(125f, 82f, 5f, c.primary)
        }
    }
}

/** 2. Leere Favoriten: ein Herz mit Kopfhörern, das ruhig schlägt. */
@Composable
fun HeartWithHeadphones(modifier: Modifier = Modifier) {
    val time = rememberSeconds()
    Picture(modifier) { c ->
        cookie(100f, 70f, 60f, 9, 0.07f, c.soft, time.value * 0.1f)
        val beat = 1f + 0.03f * sin(time.value * 2.6f)
        withTransform({ scale(beat, beat, Offset(100f, 72f)) }) { drawPath(HEART, c.primary) }
        drawPath(HEADBAND, c.onSurface, style = line(6f))
        box(54f, 66f, 15f, 28f, 7f, c.onSurface)
        box(131f, 66f, 15f, 28f, 7f, c.onSurface)
    }
}

/** 3. Leere Aufnahmen: Tonband, dessen Spulen beim Aufnehmen drehen. */
@Composable
fun TapeReels(recording: Boolean, modifier: Modifier = Modifier) {
    val time = rememberSeconds(recording)
    Picture(modifier) { c ->
        box(24f, 20f, 152f, 100f, 14f, c.primary)
        // Etikett mit Schriftzeile, darin das Fenster mit den Spulen.
        box(36f, 31f, 128f, 60f, 8f, c.onSurface)
        box(46f, 38f, if (recording) 84f else 108f, 5f, 2.5f, c.outline)
        if (recording) dot(150f, 40.5f, 5f, c.error)
        box(50f, 51f, 100f, 32f, 16f, c.surface)
        // Links ist mehr Band aufgewickelt als rechts.
        dot(68f, 67f, 15f, c.outline)
        dot(132f, 67f, 11f, c.outline)
        for (x in listOf(68f, 132f)) cookie(x, 67f, 7.5f, 6, 0.2f, c.onSurface, time.value * 1.6f)
        drawPath(TAPE_FOOT, c.onPrimary)
        for (x in listOf(72f, 128f)) dot(x, 111f, 3f, c.primary)
    }
}

/** 4. Suche ohne Treffer: Ein Fernrohr sucht den Himmel ab. */
@Composable
fun Telescope(modifier: Modifier = Modifier) {
    val time = rememberSeconds()
    Picture(modifier) { c ->
        dot(158f, 30f, 14f, c.tertiary)
        drawPath(HILL_FRONT, c.secondaryContainer)
        stroke(92f, 70f, 76f, 114f, 5f, c.onSurfaceVariant)
        stroke(92f, 70f, 108f, 114f, 5f, c.onSurfaceVariant)
        rotate(-26f + 9f * sin(time.value * 0.8f), Offset(92f, 66f)) {
            box(52f, 56f, 68f, 20f, 8f, c.primary)
            box(112f, 52f, 24f, 28f, 8f, c.primaryContainer)
        }
        dot(92f, 68f, 6f, c.onSurface)
    }
}

/** 5. Keine Verbindung: zwei Berge, dazwischen reisst das Funksignal ab. */
@Composable
fun NoSignal(modifier: Modifier = Modifier) {
    val time = rememberSeconds()
    Picture(modifier) { c ->
        drawPath(PEAK_LEFT, c.secondaryContainer)
        drawPath(PEAK_RIGHT, c.primaryContainer)
        dot(54f, 38f, 7f, c.primary)
        dot(146f, 38f, 7f, c.primary)
        // Punkte laufen von beiden Seiten los und verblassen vor der Mitte.
        for (i in 0..1) {
            val p = (time.value * 0.5f + i * 0.5f + 0.35f) % 1f
            val color = c.onSurfaceVariant.copy(alpha = 1f - p)
            dot(66f + 26f * p, 38f, 4f, color)
            dot(134f - 26f * p, 38f, 4f, color)
        }
    }
}

/** 7. Wecker, der beim Einschalten wackelt. */
@Composable
fun AlarmClock(on: Boolean, modifier: Modifier = Modifier) {
    val shake = remember { Animatable(0f) }
    val known = remember { mutableStateOf(on) }
    LaunchedEffect(on) {
        if (on && !known.value) {
            shake.snapTo(1f)
            shake.animateTo(0f, tween(1100))
        }
        known.value = on
    }
    Picture(modifier) { c ->
        rotate(14f * shake.value * sin(shake.value * 45f), Offset(100f, 76f)) {
            dot(62f, 32f, 14f, if (on) c.tertiary else c.outline)
            dot(138f, 32f, 14f, if (on) c.tertiary else c.outline)
            stroke(72f, 116f, 64f, 128f, 7f, c.onSurfaceVariant)
            stroke(128f, 116f, 136f, 128f, 7f, c.onSurfaceVariant)
            cookie(100f, 76f, 50f, 12, 0.045f, if (on) c.primary else c.outline)
            dot(100f, 76f, 36f, c.surface)
            stroke(100f, 76f, 100f, 52f, 5f, c.onSurface)
            stroke(100f, 76f, 117f, 85f, 5f, c.onSurface)
            dot(100f, 76f, 4.5f, c.onSurface)
        }
    }
}

/** 8. Schlaftimer: Der Mond schläft mit Zipfelmütze über den Hügeln. */
@Composable
fun SleepingMoon(modifier: Modifier = Modifier) {
    val time = rememberSeconds()
    Picture(modifier) { c ->
        translate(0f, 2.5f * sin(time.value * 1.2f)) {
            dot(100f, 64f, 36f, c.tertiary)
            drawPath(CAP, c.primary)
            dot(145f, 38f, 8f, c.onSurface)
            drawPath(EYES, c.onTertiary, style = line(4f))
        }
        drawPath(HILL_FRONT, c.secondaryContainer)
    }
}

/** 10. Sendungen und Podcasts: Mikrofon, das spricht, solange geladen wird. */
@Composable
fun Microphone(modifier: Modifier = Modifier) {
    val time = rememberSeconds()
    Picture(modifier) { c ->
        cookie(100f, 72f, 58f, 7, 0.08f, c.primaryContainer, time.value * 0.15f)
        box(82f, 28f, 36f, 60f, 18f, c.primary)
        drawPath(STAND, c.onSurface, style = line(6f))
        box(130f, 18f, 52f, 30f, 15f, c.tertiary)
        for (i in 0..2) dot(144f + i * 12f, 33f + 2.5f * sin(time.value * 5f - i), 3.2f, c.onTertiary)
    }
}

private val STAR = shape("M50,8L62,37L93,39L69,59L77,90L50,73L23,90L31,59L7,39L38,37Z")
private val BOLT = shape("M58,4L18,56H46L38,96L82,40H54Z")
private val BEAMED = shape("M34,76V22L80,12V66")
private val HORN = shape("M12,44H52Q70,44 86,20V80Q70,56 52,56H12Z")
private val WAVE = shape("M8,50Q19,14 30,50T52,50T74,50T94,50")

/** 9. Ein eigenes Zeichen je Genre, auf 100 × 100 gezeichnet. */
@Composable
fun GenreSign(genre: String, color: Color, ground: Color, modifier: Modifier = Modifier) {
    Canvas(modifier) {
        val factor = size.minDimension / 100f
        withTransform({ scale(factor, factor, Offset.Zero) }) {
            when (genre) {
                "Pop & Hits" -> drawPath(STAR, color, style = Stroke(10f, join = StrokeJoin.Round)).also { drawPath(STAR, color) }
                "Rock" -> drawPath(BOLT, color).also { drawPath(BOLT, color, style = line(8f)) }
                "Electronic" -> drawPath(WAVE, color, style = line(11f))
                "News & Kultur" -> {
                    box(8f, 16f, 84f, 68f, 14f, color)
                    box(20f, 30f, 26f, 24f, 5f, ground)
                    for (y in listOf(30f, 47f)) box(54f, y, 26f, 7f, 3.5f, ground)
                    box(20f, 64f, 60f, 7f, 3.5f, ground)
                }
                "Retro" -> {
                    dot(50f, 50f, 44f, color)
                    drawCircle(ground, 31f, Offset(50f, 50f), style = Stroke(3f))
                    dot(50f, 50f, 16f, ground)
                    dot(50f, 50f, 5f, color)
                }
                "Hip-Hop & Soul" -> {
                    box(20f, 8f, 60f, 84f, 14f, color)
                    dot(50f, 30f, 11f, ground)
                    dot(50f, 64f, 19f, ground)
                    dot(50f, 64f, 8f, color)
                }
                "Volksmusik & Schlager" -> {
                    // Örgeli: zwei Griffbretter und dazwischen der Balg.
                    box(4f, 18f, 25f, 64f, 8f, color)
                    box(71f, 18f, 25f, 64f, 8f, color)
                    for (i in 0..3) box(33f + i * 9f, 24f, 6f, 52f, 3f, color)
                    for (y in listOf(34f, 50f, 66f)) {
                        dot(16.5f, y, 4f, ground)
                        dot(83.5f, y, 4f, ground)
                    }
                }
                "Latin & World" -> {
                    // Zwei Rasseln.
                    stroke(34f, 44f, 22f, 90f, 9f, color)
                    stroke(68f, 40f, 78f, 88f, 9f, color)
                    dot(37f, 30f, 21f, color)
                    dot(66f, 26f, 18f, color)
                    stroke(22f, 33f, 52f, 27f, 4f, ground)
                    stroke(53f, 24f, 80f, 29f, 4f, ground)
                }
                "Glaube" -> {
                    // Offenes Buch.
                    box(6f, 20f, 42f, 60f, 9f, color)
                    box(52f, 20f, 42f, 60f, 9f, color)
                    for (y in listOf(36f, 50f)) {
                        box(15f, y, 24f, 6f, 3f, ground)
                        box(61f, y, 24f, 6f, 3f, ground)
                    }
                }
                "Jazz & Blues" -> {
                    drawPath(HORN, color, style = line(5f))
                    drawPath(HORN, color)
                    for (x in listOf(26f, 39f, 52f)) stroke(x, 30f, x, 68f, 7f, color)
                }
                else -> {
                    drawPath(BEAMED, color, style = line(10f))
                    dot(24f, 77f, 14f, color)
                    dot(70f, 67f, 14f, color)
                }
            }
        }
    }
}
