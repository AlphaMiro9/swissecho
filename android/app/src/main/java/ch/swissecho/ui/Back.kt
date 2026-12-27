package ch.swissecho.ui

import androidx.activity.compose.PredictiveBackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedContentScope
import androidx.compose.animation.ContentTransform
import androidx.compose.animation.EnterExitState
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.core.SeekableTransitionState
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.rememberTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

/**
 * Dauer aller Bewegungen zwischen Seiten. Die Geste rechnet in Anteilen der längsten: Dauerte eine länger, etwa der Flug
 * eines Titelbilds, eilte die Karte dem Finger voraus und spränge, sobald das Bild mittendrin dazukommt.
 */
const val TURN = 350

/** Die Zurück-Geste führt den Übergang zu [previous] mit dem Finger; erst das Loslassen ruft [onBack]. */
@Composable
fun <T> BackPreview(state: SeekableTransitionState<T>, enabled: Boolean, previous: T, onBack: () -> Unit) {
    val scope = rememberCoroutineScope()
    PredictiveBackHandler(enabled) { events ->
        try {
            // Nicht bis ans Ende: Man soll noch sehen, was man gerade verlässt.
            events.collect { state.seekTo(it.progress * 0.6f, previous) }
            onBack()
        } catch (e: CancellationException) {
            scope.launch { state.animateTo(state.currentState) }
            throw e
        }
    }
}

/**
 * Seiten, die übereinander liegen; [depth] sagt, wie tief eine liegt. Vorwärts blenden sie über. Zurück schiebt
 * sich die offene als deckende Karte weg und gibt die vorige frei, sonst läge Schrift auf Schrift.
 */
@Composable
fun <T> BackPages(
    current: T,
    previous: T,
    depth: (T) -> Int,
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
    color: Color = MaterialTheme.colorScheme.surface,
    enter: EnterTransition = fadeIn(tween(TURN)),
    content: @Composable AnimatedContentScope.(T) -> Unit,
) {
    val state = remember { SeekableTransitionState(current) }
    LaunchedEffect(current) { state.animateTo(current) }
    BackPreview(state, depth(current) > depth(previous), previous, onBack)
    val pages = rememberTransition(state, label = "pages")
    pages.AnimatedContent(
        modifier,
        transitionSpec = {
            // Die tiefere Seite liegt oben; der Abstand hält alle unter der ersten, die immer bei 0 liegt.
            val layer = depth(targetState) - 100f
            if (depth(targetState) < depth(initialState)) ContentTransform(EnterTransition.None, slideOutHorizontally(tween(TURN)) { it }, layer)
            else ContentTransform(enter, fadeOut(tween(TURN)), layer)
        },
    ) { shown ->
        val out by transition.animateFloat({ tween(TURN) }, label = "card") { if (it == EnterExitState.PostExit) 1f else 0f }
        var card by remember { mutableStateOf(false) }
        if (depth(pages.targetState) < depth(shown)) card = true
        Box(
            Modifier.graphicsLayer {
                if (!card) return@graphicsLayer
                clip = out > 0f
                shape = RoundedCornerShape(32.dp * (out * 8).coerceAtMost(1f))
            }.drawBehind { if (card) drawRect(color, alpha = (out * 8).coerceAtMost(1f)) },
        ) { content(shown) }
    }
}
