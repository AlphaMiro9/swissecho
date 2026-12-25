package ch.swissecho.visuals

import coil3.toBitmap
import coil3.request.allowHardware
import coil3.request.ImageRequest
import coil3.SingletonImageLoader
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.MaterialShapes
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.toPath
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.platform.LocalContext
import androidx.graphics.shapes.Morph
import androidx.graphics.shapes.RoundedPolygon
import ch.swissecho.repository
import kotlin.random.Random
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.swissecho.Station

data class Palette(val first: Color, val second: Color)

/** Feste Farben für gestaltete Sender-Icons, abgeleitet aus der ID. */
fun paletteFor(id: String): Palette {
    val random = Random(id.hashCode())
    val hue = random.nextFloat() * 360f
    val other = (hue + 70f + random.nextFloat() * 80f) % 360f
    return Palette(Color.hsl(hue, 0.85f, 0.6f), Color.hsl(other, 0.75f, 0.55f))
}

fun mix(a: Color, b: Color, t: Float) = Color(
    a.red + (b.red - a.red) * t,
    a.green + (b.green - a.green) * t,
    a.blue + (b.blue - a.blue) * t,
)

/**
 * Kräftigste Farbe dessen, was läuft: aus dem Bild der Folge, wenn [image] angegeben ist, sonst aus dem
 * Logo des Senders. Null bei Schwarzweiss und ohne Bild; dann gelten die Systemfarben.
 */
@Composable
fun artColor(station: Station?, image: String?): Color? {
    val context = LocalContext.current
    val found by produceState<Color?>(null, station?.id, image) {
        value = withContext(Dispatchers.IO) {
            val picture = when {
                image == null -> station?.let(context.repository::loadLogo)
                image.isEmpty() -> null
                else -> {
                    val request = ImageRequest.Builder(context).data(image).size(96).allowHardware(false).build()
                    SingletonImageLoader.get(context).execute(request).image?.toBitmap()
                }
            }
            picture?.let(::accentFor)
        }
    }
    return found
}

/** Farbton von [accent] in der Helligkeit von [this]: So bleibt der Kontrast der Systemfarben erhalten. */
fun Color.inTone(accent: Color): Color {
    val high = maxOf(red, green, blue)
    val low = minOf(red, green, blue)
    val r = accent.red
    val g = accent.green
    val b = accent.blue
    val top = maxOf(r, g, b)
    val range = top - minOf(r, g, b)
    if (range == 0f) return this
    val hue = when (top) {
        r -> ((g - b) / range + 6f) % 6f
        g -> (b - r) / range + 2f
        else -> (r - g) / range + 4f
    } * 60f
    return Color.hsl(hue.coerceIn(0f, 360f), 0.6f, (high + low) / 2f)
}

/** Form und Platz des Hintergrunds einer Seite; Lage in Anteilen der Fläche, Grösse in Anteilen der Breite. */
enum class Scene(internal val x: Float, internal val y: Float, internal val size: Float, internal val strength: Float) {
    HOME(0.92f, 0.08f, 1.15f, 0.30f),
    SEARCH(0.02f, 0.90f, 1.25f, 0.20f),
    PODCASTS(0.50f, 0.96f, 1.30f, 0.18f),
    MAP(0.50f, 0.96f, 1.30f, 0.18f),
    FAVORITES(0.95f, 0.74f, 1.25f, 0.22f),
    SETTINGS(0.96f, 0.10f, 0.95f, 0.18f),
    PLAYER(0.50f, 0.27f, 1.65f, 0.34f),
    SETUP(0.50f, 0.18f, 1.45f, 0.26f),
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
private fun shapeOf(scene: Scene): RoundedPolygon = when (scene) {
    Scene.HOME -> MaterialShapes.Cookie9Sided
    Scene.SEARCH -> MaterialShapes.Clover4Leaf
    Scene.PODCASTS -> MaterialShapes.Flower
    Scene.MAP -> MaterialShapes.Cookie6Sided
    Scene.FAVORITES -> MaterialShapes.Heart
    Scene.SETTINGS -> MaterialShapes.Sunny
    Scene.PLAYER -> MaterialShapes.Cookie12Sided
    Scene.SETUP -> MaterialShapes.Cookie7Sided
}

/**
 * Ruhige Fläche mit einer grossen Material-Form in der Farbe des laufenden Senders. Beim Wechsel
 * der Seite wandert die Form und verwandelt sich. Bewegt wird sie nur im Player, sonst steht sie still.
 */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun Backdrop(scene: Scene, color: Color, frame: State<AudioFrame>, modifier: Modifier = Modifier) {
    val surface = MaterialTheme.colorScheme.surface
    val tint by animateColorAsState(color, tween(900), label = "station")
    var from by remember { mutableStateOf(scene) }
    var to by remember { mutableStateOf(scene) }
    val progress = remember { Animatable(1f) }
    LaunchedEffect(scene) {
        if (scene == to) return@LaunchedEffect
        from = to
        to = scene
        progress.snapTo(0f)
        progress.animateTo(1f, spring(Spring.DampingRatioLowBouncy, Spring.StiffnessLow))
    }
    val morph = remember(from, to) { Morph(shapeOf(from), shapeOf(to)) }
    val path = remember { Path() }
    val turn = remember { FloatArray(2) }
    val bass = remember { Pulse(0.06f, 0.35f) }
    val moving by animateFloatAsState(if (scene == Scene.PLAYER) 1f else 0f, tween(600), label = "moving")
    Canvas(modifier.fillMaxSize()) {
        var swell = 0f
        // Nur hier gelesen: Ausserhalb des Players zeichnet der Hintergrund nicht laufend neu.
        if (moving > 0f) {
            val time = frame.value.time
            swell = bass.step(frame.value.bass, time - turn[1]) * moving
            turn[0] += (time - turn[1]).coerceIn(0f, 0.1f) * 2.5f * moving
            turn[1] = time
        }
        val p = progress.value
        // Die Feder schwingt über das Ziel hinaus; die Form selbst darf das nicht.
        val q = p.coerceIn(0f, 1f)
        fun between(a: Float, b: Float) = a + (b - a) * p
        drawRect(mix(surface, tint, 0.05f))
        // Auf breiten Anzeigen zählt die kürzere Seite, sonst füllte die Form alles.
        val side = between(from.size, to.size) * minOf(size.width, size.height * 0.7f) * (1f + 0.07f * swell)
        morph.toPath(q, path)
        withTransform({
            translate(between(from.x, to.x) * size.width, between(from.y, to.y) * size.height)
            rotate(turn[0], androidx.compose.ui.geometry.Offset.Zero)
            scale(side, side, androidx.compose.ui.geometry.Offset.Zero)
            translate(-0.5f, -0.5f)
        }) {
            drawPath(path, mix(surface, tint, from.strength + (to.strength - from.strength) * q))
        }
    }
}
