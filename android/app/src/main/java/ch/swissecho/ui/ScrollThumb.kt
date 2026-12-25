package ch.swissecho.ui

import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import kotlinx.coroutines.flow.drop
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.grid.LazyGridState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.filterNotNull
import kotlin.math.roundToInt

/** Ausschnitt einer Liste in Zeilen: [first] steht oben, [visible] passen auf den Schirm. */
internal data class Window(val first: Float, val visible: Float, val total: Int) {
    val scrollable get() = total > visible * 1.5f
    val place get() = (first / (total - visible).coerceAtLeast(0.01f)).coerceIn(0f, 1f)
}

/** Erster Eintrag der Zeile [line]; Zeile 0 ist die Überschrift über die ganze Breite. */
internal fun itemAt(line: Int, columns: Int): Int = if (line <= 0) 0 else 1 + (line - 1) * columns

internal fun lineOf(item: Int, columns: Int): Int = if (item <= 0) 0 else 1 + (item - 1) / columns

private fun LazyGridState.window(): Window? {
    val info = layoutInfo
    val row = info.visibleItemsInfo.lastOrNull()?.size?.height?.takeIf { it > 0 } ?: return null
    val columns = info.maxSpan.coerceAtLeast(1)
    val top = info.visibleItemsInfo.first().size.height.coerceAtLeast(1)
    return Window(
        lineOf(firstVisibleItemIndex, columns) + firstVisibleItemScrollOffset.toFloat() / top,
        (info.viewportEndOffset - info.afterContentPadding).toFloat() / row,
        lineOf(info.totalItemsCount - 1, columns) + 1,
    )
}

/** Griff am rechten Rand, um lange Listen schnell durchzuziehen. Die Sprachausgabe blättert in der Liste selbst. */
@Composable
fun ScrollThumb(state: LazyGridState, bottom: Dp, onGrab: () -> Unit, modifier: Modifier = Modifier) {
    val window by remember(state) { derivedStateOf { state.window() } }
    val shown = window?.takeIf { it.scrollable } ?: return
    val grabbed by rememberUpdatedState(onGrab)
    // Solange der Finger zieht, bestimmt er den Ort, nicht die geschätzte Zeilenhöhe.
    var held by remember { mutableStateOf<Float?>(null) }
    LaunchedEffect(state) {
        snapshotFlow { held }.filterNotNull().collectLatest { place ->
            val w = state.window() ?: return@collectLatest
            val line = place * (w.total - w.visible).coerceAtLeast(0f)
            val row = state.layoutInfo.visibleItemsInfo.lastOrNull()?.size?.height ?: 0
            state.scrollToItem(itemAt(line.toInt(), state.layoutInfo.maxSpan.coerceAtLeast(1)), ((line % 1f) * row).roundToInt())
        }
    }
    val haptics = LocalHapticFeedback.current
    LaunchedEffect(state) {
        // Feine Rasten über den ganzen Weg, nicht pro Zeile: Das wären Hunderte.
        snapshotFlow { held?.let { (it * 24).toInt() } }.filterNotNull().drop(1)
            .collect { haptics.performHapticFeedback(HapticFeedbackType.SegmentFrequentTick) }
    }
    val active = held != null || state.isScrollInProgress
    val width by animateDpAsState(if (held != null) 10.dp else 5.dp, label = "breite")
    val alpha by animateFloatAsState(if (active) 1f else 0.45f, label = "griff")
    BoxWithConstraints(modifier.fillMaxHeight().padding(bottom = bottom)) {
        val size = 56.dp
        val way = constraints.maxHeight - with(LocalDensity.current) { size.toPx() }
        val range by rememberUpdatedState(way.coerceAtLeast(1f))
        val place by rememberUpdatedState(held ?: shown.place)
        Box(
            Modifier.offset { IntOffset(0, (place * range).roundToInt()) }.width(28.dp).height(size).testTag("scroll")
                .pointerInput(state) {
                    detectVerticalDragGestures(
                        onDragStart = { held = place; grabbed() },
                        onDragEnd = { held = null },
                        onDragCancel = { held = null },
                    ) { change, delta ->
                        change.consume()
                        held = ((held ?: place) + delta / range).coerceIn(0f, 1f)
                    }
                },
            contentAlignment = Alignment.CenterEnd,
        ) {
            Box(Modifier.padding(end = 3.dp).width(width).fillMaxHeight().alpha(alpha).clip(CircleShape).background(MaterialTheme.colorScheme.primary))
        }
    }
}
