package ch.swissecho.visuals

import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.material3.TextField
import androidx.compose.material3.IconButton
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.background
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Column
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.LaunchedEffect
import androidx.activity.compose.PredictiveBackHandler
import ch.swissecho.ui.shortName
import androidx.compose.ui.input.pointer.positionChanged
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitEachGesture
import android.content.Context
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.toSize
import ch.swissecho.R
import ch.swissecho.position
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.swissecho.Station
import kotlin.math.floor
import kotlin.math.ln
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.sqrt
import kotlin.random.Random

/** Auf 47° Breite ist ein Längengrad rund 0,68 Breitengrade lang. */
private const val ASPECT = 0.68f
private const val WIDTH = (10.55f - 5.92f) * ASPECT
private const val HEIGHT = 47.84f - 45.79f
private const val MAX_ZOOM = 24f

/** Kartenkoordinaten: Breitengrade als Einheit, Ursprung oben links. */
private fun world(lon: Float, lat: Float) = Offset((lon - 5.92f) * ASPECT, 47.84f - lat)

private class Shapes(val country: Path, val cantons: Path, val lakes: Path)

/**
 * Grenzen und Seen aus assets/map.txt; Zeilen "Art Name lon,lat lon,lat …".
 * Punkte, die näher als [gap] am vorigen liegen, fallen weg.
 */
private fun loadShapes(context: Context, gap: Float): Shapes {
    val shapes = Shapes(Path(), Path(), Path())
    context.assets.open("map.txt").bufferedReader().forEachLine { line ->
        val parts = line.split(' ')
        val path = when (parts[0]) {
            "B" -> shapes.country
            "C" -> shapes.cantons
            "L" -> shapes.lakes
            else -> return@forEachLine
        }
        var last = Offset.Zero
        for (i in 2 until parts.size) {
            val comma = parts[i].indexOf(',')
            val p = world(parts[i].substring(0, comma).toFloat(), parts[i].substring(comma + 1).toFloat())
            if (i == 2) {
                path.moveTo(p.x, p.y)
            } else if (i < parts.lastIndex && (p - last).getDistance() < gap) {
                continue
            } else {
                path.lineTo(p.x, p.y)
            }
            last = p
        }
        // Kantonsgrenzen sind offene Linienstücke.
        if (parts[0] != "C") path.close()
    }
    return shapes
}

internal class Dot(val station: Station, val at: Offset)

private fun dots(stations: List<Station>): List<Dot> = stations.mapNotNull { s ->
    val (x, y) = s.position() ?: return@mapNotNull null
    if (s.lat != null && s.lon != null) return@mapNotNull Dot(s, world(x, y))
    // Fest gestreut, damit Sender desselben Orts einzeln antippbar sind.
    val r = Random(s.id.hashCode())
    Dot(s, world(x + (r.nextFloat() - 0.5f) * 0.16f, y + (r.nextFloat() - 0.5f) * 0.11f))
}

internal class Cluster(val at: Offset, val members: List<Dot>)

/** Fasst Punkte zusammen, die näher als [distance] beieinander liegen. */
internal fun cluster(dots: List<Dot>, distance: Float): List<Cluster> {
    val cells = HashMap<Pair<Int, Int>, MutableList<MutableList<Dot>>>()
    val groups = ArrayList<MutableList<Dot>>()
    for (dot in dots) {
        val x = floor(dot.at.x / distance).toInt()
        val y = floor(dot.at.y / distance).toInt()
        val near = (-1..1).asSequence()
            .flatMap { dx -> (-1..1).asSequence().flatMap { dy -> cells[x + dx to y + dy].orEmpty() } }
            .firstOrNull { (it.first().at - dot.at).getDistance() < distance }
        if (near != null) {
            near.add(dot)
        } else {
            mutableListOf(dot).also { cells.getOrPut(x to y) { ArrayList() }.add(it); groups.add(it) }
        }
    }
    return groups.map(::centred)
}

private fun centred(dots: List<Dot>) = Cluster(dots.fold(Offset.Zero) { sum, d -> sum + d.at } / dots.size.toFloat(), dots)

/** Radius einer Blase in dp. */
internal fun bubble(members: Int): Float = if (members == 1) 7f else 13f + min(sqrt(members.toFloat()), 9f)

/** Legt Blasen zusammen, bis sich keine zwei mehr berühren; [unit] ist ein dp in Kartenkoordinaten. */
internal fun untangle(clusters: List<Cluster>, unit: Float): List<Cluster> {
    val open = clusters.toMutableList()
    var i = 0
    while (i < open.size) {
        val a = open[i]
        val j = open.indices.firstOrNull { j ->
            j != i && (open[j].at - a.at).getDistance() < (bubble(open[j].members.size) + bubble(a.members.size) + 3f) * unit
        }
        if (j == null) {
            i++
            continue
        }
        val merged = centred(a.members + open[j].members)
        open.removeAt(maxOf(i, j))
        open[minOf(i, j)] = merged
        // Die neue Blase ist grösser und liegt anders: von vorn prüfen.
        i = 0
    }
    return open
}

/** Zoombare Karte. Dicht liegende Sender erscheinen als ein Punkt mit Anzahl. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SwissMap(
    stations: List<Station>,
    current: String?,
    frame: State<AudioFrame>,
    onPick: (Station) -> Unit,
    /** Sucht Sender; die Treffer erscheinen auf der Karte. */
    search: (String) -> List<Station>,
    modifier: Modifier = Modifier,
) {
    var searching by rememberSaveable { mutableStateOf(false) }
    var query by rememberSaveable { mutableStateOf("") }
    val found by produceState<List<Station>?>(null, query, stations) {
        value = if (query.isBlank()) null else withContext(Dispatchers.Default) { search(query) }
    }
    val manager = LocalFocusManager.current
    val context = LocalContext.current
    val colors = MaterialTheme.colorScheme
    val density = LocalDensity.current.density
    val scope = rememberCoroutineScope()
    // Fein nur beim Hineinzoomen; in der Übersicht wären die Einzelheiten kleiner als ein Bildpunkt.
    val shapes by produceState<Pair<Shapes, Shapes>?>(null) {
        value = withContext(Dispatchers.IO) { loadShapes(context, 0.012f) to loadShapes(context, 0f) }
    }
    val dots = remember(stations, found) { dots(found ?: stations) }
    var size by remember { mutableStateOf(Size.Zero) }
    var zoom by remember { mutableFloatStateOf(1f) }
    var pan by remember { mutableStateOf(Offset.Zero) }
    var listed by remember { mutableStateOf<List<Station>?>(null) }
    val fit = min(size.width / WIDTH, size.height / HEIGHT) * 0.94f

    fun origin(z: Float, p: Offset) = Offset(size.width - WIDTH * fit * z, size.height - HEIGHT * fit * z) / 2f + p
    fun limited(z: Float, p: Offset): Offset {
        // Das Land bleibt immer im Bild.
        val x = (WIDTH * fit * z / 2).coerceAtLeast(0f) * (1 - 1 / z)
        val y = (HEIGHT * fit * z / 2).coerceAtLeast(0f) * (1 - 1 / z)
        return Offset(p.x.coerceIn(-x, x), p.y.coerceIn(-y, y))
    }
    fun flyTo(target: Offset, z: Float) {
        val fromZoom = zoom
        val fromPan = pan
        val to = limited(z, Offset(WIDTH / 2 - target.x, HEIGHT / 2 - target.y) * (fit * z))
        scope.launch {
            Animatable(0f).animateTo(1f, spring(stiffness = Spring.StiffnessLow)) {
                zoom = fromZoom * (z / fromZoom).pow(value)
                pan = fromPan + (to - fromPan) * value
            }
        }
    }

    fun leave() {
        searching = false
        query = ""
        flyTo(Offset(WIDTH, HEIGHT) / 2f, 1f)
    }
    var back by remember { mutableFloatStateOf(0f) }
    PredictiveBackHandler(searching) { events ->
        try {
            events.collect { back = it.progress }
            leave()
        } finally {
            back = 0f
        }
    }
    val fading by animateFloatAsState(back, label = "back")
    LaunchedEffect(found) {
        // Zu den Treffern fliegen, aber nur so nah, dass man noch erkennt, wo sie liegen.
        if (found == null || dots.isEmpty() || fit <= 0) return@LaunchedEffect
        val (centre, z) = frameOf(dots.map { it.at })
        flyTo(centre, z)
    }

    // Gruppen nur bei spürbar anderem Zoom neu bilden, nicht bei jedem Bild.
    val step = floor(ln(zoom) / ln(2f) * 3).toInt()
    val clusters = remember(dots, step, fit) {
        // Gerechnet für den kleinsten Zoom dieser Stufe; darüber rücken die Blasen nur auseinander.
        val unit = density / (fit * 2f.pow(step / 3f))
        if (fit > 0) untangle(cluster(dots, 34 * unit), unit) else emptyList()
    }
    val hint = stringResource(R.string.map_hint)
    val measurer = rememberTextMeasurer(cacheSize = 64)
    val label = MaterialTheme.typography.labelMedium.copy(color = colors.onPrimary)
    val caption = MaterialTheme.typography.labelLarge.copy(color = colors.onSurface)

    Box(modifier.onSizeChanged { size = it.toSize() }) {
        // Diese Ebene zeichnet nur bei Zoom oder Verschieben neu, nicht im Takt der Musik.
        Canvas(
            Modifier.fillMaxSize().clipToBounds()
                .semantics { contentDescription = hint }
                .pointerInput(fit) {
                    // Ganz herausgezoomt gehört das Wischen mit einem Finger den Seiten.
                    detectMapGestures({ zoom > 1.01f }) { centroid, move, factor ->
                        val next = (zoom * factor).coerceIn(1f, MAX_ZOOM)
                        val middle = Offset(size.width, size.height) / 2f
                        pan = limited(next, centroid - middle - (centroid - middle - pan) * (next / zoom) + move)
                        zoom = next
                    }
                }
                .pointerInput(clusters) {
                    detectTapGestures { tap ->
                        manager.clearFocus()
                        val scale = fit * zoom
                        val hit = clusters.minByOrNull { (origin(zoom, pan) + it.at * scale - tap).getDistanceSquared() }
                            ?: return@detectTapGestures
                        if ((origin(zoom, pan) + hit.at * scale - tap).getDistance() > 28 * density) return@detectTapGestures
                        when {
                            hit.members.size == 1 -> onPick(hit.members[0].station)
                            hit.members.size <= 12 || zoom > MAX_ZOOM * 0.7f -> listed = hit.members.map { it.station }
                            else -> flyTo(hit.at, (zoom * 2.8f).coerceAtMost(MAX_ZOOM))
                        }
                    }
                },
        ) {
            val scale = fit * zoom
            val start = origin(zoom, pan)
            shapes?.let { (coarse, fine) ->
                val s = if (zoom < 3f) coarse else fine
                withTransform({
                    translate(start.x, start.y)
                    scale(scale, scale, Offset.Zero)
                }) {
                    fun line(width: Float) = Stroke(width * density / scale, join = StrokeJoin.Round)
                    drawPath(s.country, colors.surfaceContainerHighest.copy(alpha = 0.85f))
                    drawPath(s.lakes, colors.primary.copy(alpha = 0.32f))
                    drawPath(s.cantons, colors.outline.copy(alpha = 0.7f), style = line(0.8f))
                    drawPath(s.country, colors.primary, style = line(1.8f))
                }
            }
            // Belegte Stellen: zuerst alle Punkte, dann die Namen.
            val named = clusters.mapTo(ArrayList()) { Rect(start + it.at * scale, bubble(it.members.size) * density) }
            clusters.forEach { c ->
                val at = start + c.at * scale
                if (at.x < -60 || at.y < -60 || at.x > size.width + 60 || at.y > size.height + 60) return@forEach
                val n = c.members.size
                if (n == 1) {
                    drawCircle(colors.surface, 7 * density, at)
                    drawCircle(colors.primary, 5 * density, at)
                    if (found != null) {
                        // Treffer tragen ihren Namen, solange er nichts anderes verdeckt.
                        val text = measurer.measure(shortName(c.members[0].station), caption)
                        val place = Rect(at + Offset(-text.size.width / 2f, 10 * density), text.size.toSize())
                        if (named.none { it.overlaps(place) }) {
                            named += place
                            drawRoundRect(colors.surface.copy(alpha = 0.75f), place.topLeft - Offset(6 * density, 0f), Size(place.width + 12 * density, place.height), CornerRadius(8 * density))
                            drawText(text, topLeft = place.topLeft)
                        }
                    }
                } else {
                    val radius = (bubble(n) - 2f) * density
                    drawCircle(colors.surface.copy(alpha = 0.6f), radius + 2 * density, at)
                    drawCircle(colors.primary, radius, at)
                    val text = measurer.measure(n.toString(), label)
                    drawText(text, topLeft = at - Offset(text.size.width / 2f, text.size.height / 2f))
                }
            }
        }
        val playing = remember(dots, current) { dots.firstOrNull { it.station.id == current } }
        if (playing != null) {
            Canvas(Modifier.fillMaxSize().clipToBounds()) {
                val f = frame.value
                val at = origin(zoom, pan) + playing.at * (fit * zoom)
                for (i in 0..2) {
                    val t = (f.time * 0.6f + i / 3f) % 1f
                    drawCircle(colors.tertiary.copy(alpha = 1f - t), (8 + 40 * t) * density, at, style = Stroke(2 * density))
                }
                drawCircle(colors.tertiary, (6 + 3 * f.beat) * density, at)
            }
        }
        // Die Suche weicht mit dem Finger nach oben, die Karte darunter kommt frei.
        val away = Modifier.graphicsLayer { translationY = -fading * 48.dp.toPx(); alpha = 1f - 0.7f * fading }
        if (searching) MapSearch(query, { query = it }, found, ::leave, away) { s ->
            manager.clearFocus()
            dots.firstOrNull { it.station.id == s.id }?.let { flyTo(it.at, 6f) }
            onPick(s)
        } else Row(Modifier.align(Alignment.TopEnd).padding(16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if (zoom > 1.05f) {
                FilledTonalIconButton(onClick = { flyTo(Offset(WIDTH, HEIGHT) / 2f, 1f) }, Modifier.size(52.dp)) {
                    Icon(painterResource(R.drawable.ic_map), stringResource(R.string.map_reset))
                }
            }
            FilledTonalIconButton({ searching = true }, Modifier.size(52.dp)) {
                Icon(painterResource(R.drawable.ic_search), stringResource(R.string.search))
            }
        }
    }
    listed?.let { list ->
        ModalBottomSheet(onDismissRequest = { listed = null }) {
            Text(
                stringResource(R.string.stations_here), Modifier.padding(horizontal = 20.dp, vertical = 8.dp),
                style = MaterialTheme.typography.headlineSmall,
            )
            LazyColumn {
                items(list, key = { it.id }) { s ->
                    Row(
                        Modifier.fillMaxWidth().clickable { listed = null; onPick(s) }.padding(horizontal = 20.dp, vertical = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        StationArt(s, Modifier.size(48.dp).clip(RoundedCornerShape(16.dp)))
                        Text(s.name, Modifier.padding(start = 14.dp), style = MaterialTheme.typography.titleMedium)
                    }
                }
            }
        }
    }
}

/** Mitte und Zoom, mit denen alle [points] gut ins Bild passen. */
internal fun frameOf(points: List<Offset>): Pair<Offset, Float> {
    val left = points.minOf { it.x }
    val right = points.maxOf { it.x }
    val top = points.minOf { it.y }
    val bottom = points.maxOf { it.y }
    val zoom = min(WIDTH / (right - left).coerceAtLeast(0.01f), HEIGHT / (bottom - top).coerceAtLeast(0.01f)) * 0.7f
    // Mehrere Treffer am selben Ort brauchen mehr Nähe, um einzeln zu erscheinen.
    return Offset(left + right, top + bottom) / 2f to zoom.coerceIn(1f, if (points.size == 1) 5f else 14f)
}

/** Suchfeld über der Karte und darunter die Treffer als schmale Reihe; manche Sender haben keinen Ort. */
@Composable
private fun MapSearch(query: String, onQuery: (String) -> Unit, found: List<Station>?, onClose: () -> Unit, modifier: Modifier, onPick: (Station) -> Unit) {
    val colors = MaterialTheme.colorScheme
    val manager = LocalFocusManager.current
    val focus = remember { FocusRequester() }
    var arrived by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        if (!arrived) focus.requestFocus()
        arrived = true
    }
    Column(modifier, verticalArrangement = Arrangement.spacedBy(8.dp)) {
        TextField(
            query, onQuery, Modifier.fillMaxWidth().padding(start = 12.dp, end = 12.dp, top = 12.dp).focusRequester(focus),
            placeholder = { Text(stringResource(R.string.search)) }, singleLine = true, shape = CircleShape,
            leadingIcon = { IconButton(onClose) { Icon(painterResource(R.drawable.ic_arrow_back), stringResource(R.string.back)) } },
            trailingIcon = { if (query.isNotEmpty()) IconButton({ onQuery("") }) { Icon(painterResource(R.drawable.ic_clear), stringResource(R.string.clear)) } },
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search), keyboardActions = KeyboardActions(onSearch = { manager.clearFocus() }),
            colors = TextFieldDefaults.colors(focusedIndicatorColor = Color.Transparent, unfocusedIndicatorColor = Color.Transparent),
        )
        if (found?.isEmpty() == true) {
            Text(
                stringResource(R.string.search_empty), Modifier.padding(horizontal = 16.dp).clip(CircleShape).background(colors.surfaceContainerHigh)
                    .padding(horizontal = 16.dp, vertical = 10.dp),
            )
        }
        LazyRow(contentPadding = PaddingValues(horizontal = 12.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            items(found.orEmpty().take(40), key = { it.id }) { s ->
                Row(
                    Modifier.clip(CircleShape).background(colors.surfaceContainerHigh).clickable { onPick(s) }.padding(start = 6.dp, end = 16.dp, top = 6.dp, bottom = 6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    StationArt(s, Modifier.size(40.dp).clip(CircleShape), circle = true)
                    Text(shortName(s), Modifier.padding(start = 10.dp), style = MaterialTheme.typography.titleSmall, maxLines = 1)
                }
            }
        }
    }
}

/** Verschieben und Zoomen; mit einem Finger nur, wenn [movable] es erlaubt. */
private suspend fun PointerInputScope.detectMapGestures(movable: () -> Boolean, onGesture: (Offset, Offset, Float) -> Unit) = awaitEachGesture {
    awaitFirstDown(requireUnconsumed = false)
    var travelled = Offset.Zero
    var started = false
    do {
        val event = awaitPointerEvent()
        if (event.changes.any { it.isConsumed }) break
        val fingers = event.changes.count { it.pressed }
        if (fingers < 2 && !movable()) continue
        val move = event.calculatePan()
        travelled += move
        // Erst nach einem kleinen Weg, damit Antippen ein Antippen bleibt.
        if (fingers > 1 || travelled.getDistance() > viewConfiguration.touchSlop) started = true
        if (!started) continue
        val factor = event.calculateZoom()
        if (move != Offset.Zero || factor != 1f) onGesture(event.calculateCentroid(useCurrent = false), move, factor)
        event.changes.forEach { if (it.positionChanged()) it.consume() }
    } while (event.changes.any { it.pressed })
}
