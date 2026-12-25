package ch.swissecho.ui

import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.carousel.CarouselState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import kotlinx.coroutines.flow.drop

/** Ein Klick pro Sender, der bei «Für dich» durchläuft, wie bei der Senderwahl im Player. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ScrollTicks(state: CarouselState) {
    val haptics = LocalHapticFeedback.current
    LaunchedEffect(state) {
        // Springt die Reihe von selbst an den Anfang, bleibt es still.
        snapshotFlow { state.currentItem }.drop(1).collect {
            if (state.isScrollInProgress) haptics.performHapticFeedback(HapticFeedbackType.VirtualKey)
        }
    }
}
