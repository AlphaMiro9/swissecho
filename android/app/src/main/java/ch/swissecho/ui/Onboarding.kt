package ch.swissecho.ui

import android.Manifest
import android.os.Build
import androidx.activity.compose.PredictiveBackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import ch.swissecho.R
import ch.swissecho.Repository
import ch.swissecho.Settings
import ch.swissecho.visuals.EchoRadio
import ch.swissecho.visuals.StationArt
import uniffi.swissecho.Station

/** Zwei Schritte: Sprache antippen, Favoriten bestätigen. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun Onboarding(repository: Repository, settings: Settings) {
    var step by rememberSaveable { mutableIntStateOf(0) }
    var back by remember { mutableFloatStateOf(0f) }
    // Die Berechtigung fragt Android am Ende selbst; auch ein Nein schliesst die Einrichtung ab.
    val finish = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { settings.onboarded = true }
    PredictiveBackHandler(step > 0) { events ->
        try {
            events.collect { back = it.progress }
            step = 0
        } finally {
            back = 0f
        }
    }
    var chosen by rememberSaveable { mutableStateOf(false) }
    fun choose(region: String) {
        // Doch eine andere Sprache: Die Auswahl der ersten bliebe sonst ungesehen in den Favoriten.
        if (chosen && region != settings.region) {
            repository.starters().filter { it.id in repository.favorites }.forEach { repository.toggleFavorite(it.id) }
        }
        settings.region = region
        if (repository.favorites.isEmpty()) {
            repository.starters().take(2).forEach { repository.toggleFavorite(it.id) }
            chosen = true
        }
        step = 1
    }
    AnimatedContent(
        step,
        modifier = Modifier.fillMaxSize().safeDrawingPadding().graphicsLayer {
            translationX = back * size.width * 0.15f
            alpha = 1f - back * 0.4f
        },
        transitionSpec = {
            val direction = if (targetState > initialState) 1 else -1
            (slideInHorizontally { it / 2 * direction } + fadeIn()) togetherWith (slideOutHorizontally { -it / 2 * direction } + fadeOut())
        },
        label = "step",
    ) { shown ->
        Column(Modifier.fillMaxSize()) {
            Column(
                Modifier.fillMaxWidth().weight(1f).verticalScroll(rememberScrollState()).padding(horizontal = 24.dp, vertical = 16.dp),
                verticalArrangement = Arrangement.spacedBy(if (shown == 0) 14.dp else 8.dp, Alignment.CenterVertically),
            ) {
                if (shown == 0) EchoRadio(Modifier.fillMaxWidth().height(250.dp))
                Text(
                    stringResource(if (shown == 0) R.string.welcome else R.string.setup_favorites),
                    Modifier.padding(bottom = 6.dp), style = MaterialTheme.typography.displaySmallEmphasized,
                )
                if (shown == 0) {
                    Text(stringResource(R.string.setup_region), style = MaterialTheme.typography.titleLarge)
                    REGIONS.forEach { (region, name) ->
                        FilledTonalButton({ choose(region.name) }, Modifier.fillMaxWidth().height(72.dp)) {
                            Text(name, style = MaterialTheme.typography.titleLarge)
                        }
                    }
                    TextButton({ choose("") }, Modifier.align(Alignment.CenterHorizontally)) { Text(stringResource(R.string.all)) }
                } else {
                    val picks = remember(settings.region) { repository.starters() }
                    picks.forEach { s -> Pick(s, s.id in repository.favorites) { repository.toggleFavorite(s.id) } }
                }
            }
            // Bleibt stehen, während die Liste darüber scrollt.
            if (shown == 1) {
                Button(
                    onClick = {
                        if (Build.VERSION.SDK_INT >= 33) finish.launch(Manifest.permission.POST_NOTIFICATIONS) else settings.onboarded = true
                    },
                    modifier = Modifier.padding(horizontal = 24.dp, vertical = 12.dp).fillMaxWidth().height(72.dp),
                ) { Text(stringResource(R.string.done), style = MaterialTheme.typography.titleLarge) }
            }
        }
    }
}

@Composable
private fun Pick(station: Station, liked: Boolean, onClick: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    val content = if (liked) colors.onPrimaryContainer else colors.onSurface
    Row(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(if (liked) 36.dp else 20.dp))
            .background(if (liked) colors.primaryContainer else colors.surfaceContainerHigh.copy(alpha = 0.6f))
            .toggleable(liked, role = Role.Checkbox) { onClick() }.padding(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        StationArt(station, Modifier.size(52.dp).clip(RoundedCornerShape(if (liked) 26.dp else 14.dp)))
        Text(
            station.name, Modifier.weight(1f).padding(horizontal = 14.dp), color = content,
            style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis,
        )
        Icon(
            painterResource(if (liked) R.drawable.ic_heart else R.drawable.ic_heart_outline), null,
            Modifier.padding(end = 10.dp), tint = content,
        )
    }
}
