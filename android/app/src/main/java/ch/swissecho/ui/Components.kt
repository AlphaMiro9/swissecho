package ch.swissecho.ui

import androidx.annotation.DrawableRes
import androidx.compose.animation.AnimatedVisibilityScope
import androidx.compose.animation.SharedTransitionScope
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ButtonGroupDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.ToggleButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import ch.swissecho.PlayerViewModel
import ch.swissecho.R
import ch.swissecho.downloads
import ch.swissecho.visuals.StationArt
import coil3.compose.AsyncImage
import java.util.Locale
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import uniffi.swissecho.Region
import uniffi.swissecho.Station

val REGIONS = listOf(
    Region.DE to "Deutsch", Region.FR to "Français", Region.IT to "Italiano", Region.RM to "Rumantsch",
)

/** Name ohne Zusatz in Klammern, wo wenig Platz ist. */
fun shortName(s: Station): String = s.name.substringBefore(" (").ifEmpty { s.name }

/** Region, Kanton und Genre in einer Zeile. */
fun subtitle(s: Station): String {
    val region = when (s.region) {
        Region.DE -> "Deutschschweiz"
        Region.FR -> "Romandie"
        Region.IT -> "Svizzera italiana"
        Region.RM -> "Rumantsch"
        Region.OTHER -> null
    }
    return listOfNotNull(region, s.canton.ifEmpty { null }, s.genres.firstOrNull()).joinToString(" · ")
}

/** Verbindet das Senderbild zwischen kleinem und grossem Player; null, wo es nicht mitfliegt. */
class Flight(val shared: SharedTransitionScope, val visible: AnimatedVisibilityScope)

val LocalFlight = compositionLocalOf<Flight?> { null }

@Composable
fun Modifier.sharedArt(): Modifier {
    val flight = LocalFlight.current ?: return this
    return with(flight.shared) { sharedElement(rememberSharedContentState("art"), flight.visible, boundsTransform = { _, _ -> tween(TURN) }) }
}

/** Verbundene Auswahlknöpfe; die gewählten ändern ihre Form. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun <T> Choice(
    options: List<Pair<T, String>>,
    selected: (T) -> Boolean,
    onSelect: (T) -> Unit,
    modifier: Modifier = Modifier,
) {
    Row(
        modifier.horizontalScroll(rememberScrollState()),
        horizontalArrangement = Arrangement.spacedBy(ButtonGroupDefaults.ConnectedSpaceBetween),
    ) {
        options.forEachIndexed { i, (value, label) ->
            ToggleButton(
                checked = selected(value),
                onCheckedChange = { onSelect(value) },
                shapes = when (i) {
                    0 -> ButtonGroupDefaults.connectedLeadingButtonShapes()
                    options.lastIndex -> ButtonGroupDefaults.connectedTrailingButtonShapes()
                    else -> ButtonGroupDefaults.connectedMiddleButtonShapes()
                },
                modifier = Modifier.semantics { role = Role.Checkbox },
            ) { Text(label) }
        }
    }
}

/** Knopf, dessen Form beim Drücken nachgibt. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun ShapeButton(
    @DrawableRes icon: Int,
    label: String,
    modifier: Modifier = Modifier,
    container: Color = MaterialTheme.colorScheme.secondaryContainer,
    content: Color = MaterialTheme.colorScheme.onSecondaryContainer,
    iconSize: Int = 26,
    enabled: Boolean = true,
    /** Eigene Form, etwa in einer Knopfgruppe; ohne Angabe rund. */
    shape: RoundedCornerShape? = null,
    onClick: () -> Unit,
) {
    FilledIconButton(
        onClick = onClick,
        shapes = if (shape == null) IconButtonDefaults.shapes() else IconButtonDefaults.shapes(shape, RoundedCornerShape(16.dp)),
        colors = IconButtonDefaults.filledIconButtonColors(
            containerColor = container, contentColor = content,
            // Deckend, damit gemusterte Hintergründe nicht durchscheinen.
            disabledContainerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
        ),
        modifier = modifier,
        enabled = enabled,
    ) {
        Icon(painterResource(icon), label, Modifier.size(iconSize.dp))
    }
}

/** Antippen wie gewohnt; langes Drücken bietet mit [remove] das Entfernen an. */
@Composable
fun Removable(remove: String, onRemove: (() -> Unit)?, onClick: () -> Unit, modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    var menu by remember { mutableStateOf(false) }
    val haptics = LocalHapticFeedback.current
    Box(
        if (onRemove == null) modifier.clickable(onClick = onClick)
        else modifier.combinedClickable(
            onLongClickLabel = remove,
            onLongClick = { haptics.performHapticFeedback(HapticFeedbackType.LongPress); menu = true },
            onClick = onClick,
        ),
    ) {
        content()
        if (onRemove != null) RemoveMenu(menu, remove, { menu = false }, onRemove)
    }
}

/** Lädt eine Folge herunter, zeigt den Fortschritt und löscht sie nach Rückfrage im Menü wieder. */
@Composable
fun DownloadButton(id: String, url: String, tint: Color, modifier: Modifier = Modifier, onStart: () -> Unit) {
    val downloads = LocalContext.current.downloads
    val known = downloads.find(id, url)
    var menu by remember { mutableStateOf(false) }
    IconButton({ if (known == null) onStart() else menu = true }, modifier) {
        when {
            known == null -> Icon(painterResource(R.drawable.ic_save), stringResource(R.string.download), tint = tint)
            known.done -> Icon(painterResource(R.drawable.ic_check), stringResource(R.string.downloaded), tint = tint)
            else -> {
                val label = stringResource(R.string.download_running)
                val part = downloads.progress[known.job] ?: 0f
                // Ohne Grössenangabe des Servers dreht sich der Kreis.
                val ring = Modifier.size(24.dp).semantics { contentDescription = label }
                if (part > 0) CircularProgressIndicator({ part }, ring, tint, 3.dp) else CircularProgressIndicator(ring, tint, 3.dp)
            }
        }
        if (known != null) {
            RemoveMenu(menu, stringResource(if (known.done) R.string.download_delete else R.string.download_cancel), { menu = false }) { downloads.remove(known) }
        }
    }
}

@Composable
fun RemoveMenu(open: Boolean, label: String, close: () -> Unit, onRemove: () -> Unit) {
    DropdownMenu(open, close, shape = RoundedCornerShape(20.dp)) {
        DropdownMenuItem({ Text(label) }, { close(); onRemove() }, leadingIcon = { Icon(painterResource(R.drawable.ic_delete), null) })
    }
}

/** So lange wartet ein Bild nach jedem Fehlschlag; danach erst wieder, wenn es neu ins Bild kommt. */
private val RETRY = longArrayOf(2_000, 8_000, 30_000, 120_000)

/**
 * Bild eines Podcasts oder einer Folge; ohne eines, etwa bei Aufnahmen, steht ein Mikrofon da. In einem Funkloch gescheiterte
 * Bilder holt es nach, sonst blieben sie leer, bis man die Seite verlässt.
 */
@Composable
fun ClipArt(image: String, modifier: Modifier = Modifier) {
    Box(modifier.background(MaterialTheme.colorScheme.secondaryContainer), contentAlignment = Alignment.Center) {
        var attempt by remember(image) { mutableIntStateOf(0) }
        // Erst nach einem Fehlschlag: Beim Laden blitzte das Mikrofon sonst vor jedem Bild auf.
        var missing by remember(image) { mutableStateOf(image.isEmpty()) }
        if (missing) Icon(painterResource(R.drawable.ic_mic), null, Modifier.fillMaxSize(0.45f), tint = MaterialTheme.colorScheme.onSecondaryContainer)
        if (image.isNotEmpty()) key(image, attempt) {
            val scope = rememberCoroutineScope()
            AsyncImage(
                image, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop,
                onSuccess = { missing = false },
                onError = {
                    missing = true
                    RETRY.getOrNull(attempt)?.let { wait -> scope.launch { delay(wait); attempt++ } }
                },
            )
        }
    }
}

/** Zeit als 1:02:03 oder 2:03. */
fun clock(millis: Long): String {
    val s = (millis / 1000).coerceAtLeast(0)
    return if (s >= 3600) "%d:%02d:%02d".format(Locale.ROOT, s / 3600, s / 60 % 60, s % 60) else "%d:%02d".format(Locale.ROOT, s / 60, s % 60)
}

/** Kleiner Player über der Navigation; Antippen öffnet den grossen. */
@Composable
fun NowBar(player: PlayerViewModel, modifier: Modifier = Modifier) {
    // Wer mit einem Podcast beginnt, hat noch keinen Sender.
    val station = player.station
    if (station == null && player.clip == null) return
    Row(
        modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 8.dp).clip(RoundedCornerShape(28.dp))
            .background(MaterialTheme.colorScheme.secondaryContainer)
            .clickable { player.expanded = true }.padding(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val clip = player.clip
        val art = Modifier.size(48.dp).sharedArt().clip(RoundedCornerShape(16.dp))
        if (clip != null) ClipArt(clip.image, art) else if (station != null) StationArt(station, art)
        Column(Modifier.weight(1f).padding(horizontal = 12.dp)) {
            Text(clip?.title ?: station?.name.orEmpty(), maxLines = 1, overflow = TextOverflow.Ellipsis, color = MaterialTheme.colorScheme.onSurface)
            Text(player.line.ifEmpty { station?.let { subtitle(it) }.orEmpty() }, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        ShapeButton(
            if (player.playing || player.buffering) R.drawable.ic_pause else R.drawable.ic_play,
            stringResource(if (player.playing || player.buffering) R.string.pause else R.string.play),
        ) { player.toggle() }
    }
}
