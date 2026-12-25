package ch.swissecho.ui

import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import kotlinx.coroutines.flow.drop

/** Ein Klick pro Sender, der beim Wischen durchläuft, wie bei der Senderwahl im Player. */
@Composable
fun ScrollTicks(state: LazyListState) {
    val haptics = LocalHapticFeedback.current
    LaunchedEffect(state) {
        // Springt die Reihe von selbst an den Anfang, bleibt es still.
        snapshotFlow { state.firstVisibleItemIndex }.drop(1).collect {
            if (state.isScrollInProgress) haptics.performHapticFeedback(HapticFeedbackType.VirtualKey)
        }
    }
}
