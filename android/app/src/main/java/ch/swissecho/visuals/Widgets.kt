package ch.swissecho.visuals

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.painter.BitmapPainter
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import ch.swissecho.repository
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.min
import kotlin.math.sin
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.swissecho.Station

private const val POINTS = 180
private const val WAVES = 5
private const val WAVE_SECONDS = 1.9f

/** Zahl der Blütenblätter und wie tief sie eingeschnitten sind. */
private val FLOWERS = listOf(8 to 0.075f, 9 to 0.07f, 10 to 0.06f, 7 to 0.08f, 12 to 0.05f, 6 to 0.085f)

/**
 * Blüte aus drei Lagen, die langsam gegeneinander drehen und mit der Musik atmen. Von ihr lösen
 * sich Wellen in derselben Form; laute Stellen schicken grössere. Jeder Sender hat seine Blüte.
 */
@Composable
fun SoundRing(frame: State<AudioFrame>, station: String, playing: Boolean, accent: Color?, modifier: Modifier = Modifier) {
    val colors = MaterialTheme.colorScheme
    // Die Lagen nehmen den Farbton des Bildes an, damit es mit seiner Blüte eine Einheit bildet.
    @Composable
    fun tone(color: Color, name: String) = animateColorAsState(accent?.let(color::inTone) ?: color, tween(700), label = name)
    val outer by tone(colors.primaryContainer, "aussen")
    val middle by tone(mix(colors.primaryContainer, colors.primary, 0.45f), "mitte")
    val inner by tone(colors.primary, "innen")
    val target = FLOWERS[station.hashCode().mod(FLOWERS.size)]
    var from by remember { mutableStateOf(target) }
    var to by remember { mutableStateOf(target) }
    val change = remember { Animatable(1f) }
    LaunchedEffect(target) {
        if (target == to) return@LaunchedEffect
        from = to
        to = target
        change.snapTo(0f)
        change.animateTo(1f, spring(Spring.DampingRatioLowBouncy, Spring.StiffnessLow))
    }
    val alive by animateFloatAsState(if (playing) 1f else 0f, tween(900), label = "alive")
    val path = remember { Path() }
    val bass = remember { Pulse(0.05f, 0.35f) }
    val mid = remember { Pulse(0.08f, 0.45f) }
    val high = remember { Pulse(0.07f, 0.35f) }
    // Je Welle Startzeit und Stärke; dann Zeit des letzten Bildes, der letzten Welle und letzter Schlag.
    val born = remember { FloatArray(WAVES) { -99f } }
    val power = remember { FloatArray(WAVES) }
    val last = remember { floatArrayOf(-1f, -99f, 0f) }
    Canvas(modifier) {
        val f = frame.value
        val side = min(size.width, size.height)
        val level = (f.bass * 0.6f + f.mid * 0.4f).coerceIn(0f, 1f)
        val dt = if (last[0] < 0f) 0f else f.time - last[0]
        last[0] = f.time
        val b = bass.step(f.bass, dt) * alive
        val m = mid.step(f.mid, dt) * alive
        val h = high.step(f.high, dt) * alive
        // Jeder kräftige Schlag löst eine Welle; ohne Schläge kommt trotzdem ab und zu eine.
        val hit = f.beat > 0.95f && last[2] <= 0.95f
        last[2] = f.beat
        val since = f.time - last[1]
        if (playing && (hit && since > 0.4f || since > 2.4f)) {
            val slot = born.indices.minBy { born[it] }
            born[slot] = f.time
            power[slot] = if (hit) 0.55f + 0.45f * level else 0.25f
            last[1] = f.time
        }
        val blend = change.value
        fun flower(radius: Float, depth: Float, turn: Float, color: Color) {
            path.rewind()
            for (i in 0 until POINTS) {
                val t = i * 2f * PI.toFloat() / POINTS
                val a = from.second * cos(from.first * t)
                val b = to.second * cos(to.first * t)
                val r = side * radius * (1f + depth * (a + (b - a) * blend))
                val x = center.x + r * cos(t + turn)
                val y = center.y + r * sin(t + turn)
                if (i == 0) path.moveTo(x, y) else path.lineTo(x, y)
            }
            path.close()
            drawPath(path, color)
        }
        for (i in 0 until WAVES) {
            val now = (f.time - born[i]) / WAVE_SECONDS
            if (now !in 0f..1f) continue
            val out = 1f - (1f - now) * (1f - now)
            val fade = (1f - now) * (0.25f + 0.45f * power[i]) * alive
            flower(0.36f + (0.10f + 0.12f * power[i]) * out, 1f, f.time * 0.06f + i, (if (i % 2 == 0) inner else middle).copy(alpha = fade))
        }
        // Aussen der Bass, in der Mitte die Stimmen, innen die Höhen: Jede Lage schlägt für sich aus.
        flower(0.365f + 0.058f * b, 1f + 0.6f * b, f.time * 0.08f, outer)
        flower(0.318f + 0.040f * m, 1f + 0.6f * m, -f.time * 0.11f, middle)
        flower(0.272f + 0.024f * h, 0.8f + 0.5f * h, f.time * 0.14f, inner)
    }
}

/** Icon eines Senders, randlos: Die Kachel nimmt die Farbe auf, die das Logo am Rand hat. */
@Composable
fun StationArt(station: Station, modifier: Modifier = Modifier, circle: Boolean = false) {
    val repository = LocalContext.current.repository
    // An den Sender gebunden, damit beim Wechsel nie kurz das alte Bild steht.
    var logo by remember(station.id) { mutableStateOf(repository.cachedLogo(station)) }
    LaunchedEffect(station.id) {
        if (logo == null) logo = withContext(Dispatchers.IO) { repository.loadLogo(station).also(::tileFor) }
    }
    val tile = remember(logo) { logo?.let(::tileFor) }
    Box(modifier.background(tile?.color ?: Color.Transparent), contentAlignment = Alignment.Center) {
        val bitmap = logo ?: return@Box
        // Im Kreis rückt das Bild etwas zusammen, damit Schrift in den Ecken lesbar bleibt.
        val share = when {
            tile!!.floating -> if (circle) 0.66f else 0.76f
            circle && tile.seamless && !tile.round -> 0.84f
            else -> 1f
        }
        val image = Modifier.fillMaxSize(share)
        Image(
            BitmapPainter(bitmap.asImageBitmap(), IntOffset(tile.crop.left, tile.crop.top), IntSize(tile.crop.width, tile.crop.height)),
            null, if (tile.round) image.clip(CircleShape) else image,
            contentScale = if (tile.fills) ContentScale.Crop else ContentScale.Fit,
        )
    }
}

/** Drei hüpfende Balken als Zeichen für "läuft gerade". */
@Composable
fun Equalizer(frame: State<AudioFrame>, color: Color, modifier: Modifier = Modifier) {
    Canvas(modifier) {
        val f = frame.value
        val width = size.width / 5
        listOf(f.bass, f.mid, f.high).forEachIndexed { i, level ->
            val wobble = 0.5f + 0.5f * sin(f.time * (7f + i * 2) + i * 2)
            val height = size.height * (0.25f + 0.75f * (level * 0.6f + wobble * 0.4f)).coerceAtMost(1f)
            drawRoundRect(
                color, Offset(i * 2 * width, size.height - height), Size(width, height), CornerRadius(width / 2),
            )
        }
    }
}
