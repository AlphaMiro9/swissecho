package ch.swissecho.ui

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsDraggedAsState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.wrapContentSize
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.rememberSliderState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.unit.dp

/** Zeitleiste: ein kräftiger, ruhiger Balken mit Griff; beim Ziehen zeigt eine Blase die Stelle. */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun TimeBar(
    /** Anteil von 0 bis 1. */
    value: Float,
    onChange: (Float) -> Unit,
    onDone: () -> Unit,
    bubble: String,
    enabled: Boolean,
    modifier: Modifier = Modifier,
    /** Meldet das Ziehen; auch ein Griff von ausserhalb zeigt so die Blase. */
    source: MutableInteractionSource = remember { MutableInteractionSource() },
) {
    val colors = MaterialTheme.colorScheme
    val dragged by source.collectIsDraggedAsState()
    val grow by animateFloatAsState(if (dragged) 1.2f else 1f, MaterialTheme.motionScheme.fastSpatialSpec(), label = "grow")
    val state = rememberSliderState()
    state.value = value.coerceIn(0f, 1f)
    val rest = colors.onSurface.copy(alpha = 0.2f)
    // Kurz nach dem Start lässt sich noch nichts verschieben; grau sähe das wie ein Fehler aus.
    val tones = SliderDefaults.colors(
        activeTrackColor = colors.primary, inactiveTrackColor = rest, inactiveTickColor = colors.primary,
        disabledActiveTrackColor = colors.primary, disabledInactiveTrackColor = rest, disabledInactiveTickColor = colors.primary,
    )
    Slider(
        state = state,
        onValueChange = onChange,
        onValueChangeFinished = onDone,
        enabled = enabled,
        interactionSource = source,
        modifier = modifier,
        thumb = {
            Box(Modifier.width(4.dp).height(48.dp), contentAlignment = Alignment.Center) {
                Box(Modifier.size(4.dp * grow, 36.dp * grow).clip(CircleShape).background(colors.onSurface))
                if (dragged) {
                    Text(
                        bubble,
                        Modifier.offset(y = (-50).dp).wrapContentSize(unbounded = true).clip(CircleShape)
                            .background(colors.primary).padding(horizontal = 14.dp, vertical = 6.dp),
                        color = colors.onPrimary, style = MaterialTheme.typography.titleMedium, maxLines = 1,
                    )
                }
            }
        },
        track = {
            SliderDefaults.Track(sliderState = it, modifier = Modifier.height(16.dp), enabled = enabled, colors = tones, thumbTrackGapSize = 6.dp, trackCornerSize = 8.dp)
        },
    )
}
