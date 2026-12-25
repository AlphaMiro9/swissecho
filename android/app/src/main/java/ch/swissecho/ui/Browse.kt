package ch.swissecho.ui

import kotlinx.coroutines.withContext
import kotlinx.coroutines.Dispatchers
import ch.swissecho.Settings
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.runtime.produceState
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.border
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.DragInteraction
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import ch.swissecho.PlayerViewModel
import ch.swissecho.R
import ch.swissecho.Repository
import ch.swissecho.visuals.AudioFrame
import ch.swissecho.visuals.Equalizer
import ch.swissecho.visuals.StationArt
import ch.swissecho.visuals.Telescope
import kotlinx.coroutines.flow.drop
import uniffi.swissecho.Region
import uniffi.swissecho.Station

@Composable
private fun StationRow(
    s: Station,
    active: Boolean,
    frame: State<AudioFrame>,
    liked: Boolean,
    onPlay: () -> Unit,
    onLike: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    val shape = RoundedCornerShape(if (active) 36.dp else 20.dp)
    Row(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 12.dp, vertical = 3.dp)
            .clip(shape)
            .background(if (active) colors.secondaryContainer else colors.surfaceContainerHigh.copy(alpha = 0.7f))
            .clickable(onClick = onPlay)
            .padding(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        StationArt(s, Modifier.size(52.dp).clip(if (active) CircleShape else RoundedCornerShape(14.dp)), circle = active)
        Column(Modifier.weight(1f).padding(horizontal = 12.dp)) {
            Text(
                s.name, maxLines = 1, overflow = TextOverflow.Ellipsis,
                style = if (active) MaterialTheme.typography.titleMedium else MaterialTheme.typography.bodyLarge,
            )
            Text(subtitle(s), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
        }
        if (active) Equalizer(frame, colors.primary, Modifier.size(width = 22.dp, height = 18.dp))
        IconButton(onClick = onLike) {
            Icon(
                painterResource(if (liked) R.drawable.ic_heart else R.drawable.ic_heart_outline),
                stringResource(R.string.favorite),
                tint = if (liked) colors.tertiary else MaterialTheme.colorScheme.onSurface,
            )
        }
    }
}

@Composable
fun DiscoverScreen(
    player: PlayerViewModel,
    repository: Repository,
    settings: Settings,
    frame: State<AudioFrame>,
    genre: String?,
    onGenre: (String?) -> Unit,
    /** Die Suche wurde eben angetippt: Tastatur sofort öffnen, danach [onTyping] melden. */
    typing: Boolean,
    onTyping: () -> Unit,
    bottom: Dp,
    modifier: Modifier,
) {
    var query by rememberSaveable { mutableStateOf("") }
    var region by rememberSaveable { mutableStateOf<Region?>(null) }
    var canton by rememberSaveable { mutableStateOf<String?>(null) }
    val currentGenre by rememberUpdatedState(genre)
    val genres = remember(repository.all) { repository.all.flatMap { it.genres }.distinct().sorted() }
    val cantons = remember(repository.all) { repository.all.map { it.canton }.filter { it.isNotEmpty() }.distinct().sorted() }
    // Gesucht wird im Hintergrund, damit das Tippen flüssig bleibt; null heisst: noch nichts da.
    val untouched = query.isBlank() && region == null && genre == null && canton == null
    val found by produceState(if (untouched) repository.all else null, query, region, genre, canton, repository.all) {
        value = if (untouched) repository.all else withContext(Dispatchers.Default) { repository.search(query, region, genre, canton) }
    }
    val results = found.orEmpty()
    val list = rememberLazyGridState()
    LaunchedEffect(Unit) {
        // Neue Suche, neuer Anfang; beim Zurückkommen bleibt die Stelle erhalten.
        snapshotFlow { listOf(query, region, canton) to currentGenre }.drop(1).collect { list.scrollToItem(0) }
    }
    val focus = remember { FocusRequester() }
    val keyboard = LocalSoftwareKeyboardController.current
    val manager = LocalFocusManager.current
    LaunchedEffect(typing) {
        if (typing) {
            focus.requestFocus()
            keyboard?.show()
            onTyping()
        }
    }
    // Wer durch die Treffer blättert, braucht die Tastatur nicht mehr.
    fun read() {
        keyboard?.hide()
        manager.clearFocus()
    }
    LaunchedEffect(Unit) {
        list.interactionSource.interactions.collect { if (it is DragInteraction.Start) read() }
    }
    Column(modifier) {
        TextField(
            query, { query = it },
            placeholder = { Text(stringResource(R.string.search)) },
            leadingIcon = { Icon(painterResource(R.drawable.ic_search), null) },
            trailingIcon = {
                if (query.isNotEmpty()) {
                    IconButton(onClick = { query = "" }) { Icon(painterResource(R.drawable.ic_clear), stringResource(R.string.clear)) }
                }
            },
            singleLine = true,
            shape = CircleShape,
            colors = TextFieldDefaults.colors(
                focusedIndicatorColor = Color.Transparent, unfocusedIndicatorColor = Color.Transparent,
            ),
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
            keyboardActions = KeyboardActions(onSearch = { manager.clearFocus() }),
            modifier = Modifier.fillMaxWidth().padding(12.dp).focusRequester(focus),
        )
        Row(Modifier.padding(start = 12.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            Row(Modifier.weight(1f).horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Filter(stringResource(R.string.genre), genres.map { it to it }, genre) { onGenre(it); if (it != null) query = "" }
                Filter(stringResource(R.string.region_short), REGIONS, region) { region = it }
                Filter(stringResource(R.string.canton), cantons.map { it to it }, canton) { canton = it }
            }
            IconButton(onClick = { settings.tiles = !settings.tiles }) {
                Icon(
                    painterResource(if (settings.tiles) R.drawable.ic_list else R.drawable.ic_tiles),
                    stringResource(if (settings.tiles) R.string.list_show else R.string.tiles_show),
                )
            }
        }
        if (found?.isEmpty() == true) {
            Column(Modifier.fillMaxWidth().padding(32.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                Telescope(Modifier.height(170.dp))
                Text(stringResource(R.string.search_empty), textAlign = TextAlign.Center, style = MaterialTheme.typography.titleMedium)
                FilledTonalButton(onClick = { query = ""; region = null; canton = null; onGenre(null) }, Modifier.padding(top = 16.dp)) {
                    Text(stringResource(R.string.search_reset))
                }
            }
        }
        Box(Modifier.weight(1f)) {
            LazyVerticalGrid(
                if (settings.tiles) GridCells.Adaptive(104.dp) else GridCells.Fixed(1), Modifier.fillMaxSize().testTag("results"), list,
                contentPadding = PaddingValues(start = if (settings.tiles) 12.dp else 0.dp, end = if (settings.tiles) 12.dp else 0.dp, bottom = bottom),
                horizontalArrangement = Arrangement.spacedBy(if (settings.tiles) 10.dp else 0.dp),
            ) {
                if (results.isNotEmpty()) item(span = { GridItemSpan(maxLineSpan) }) {
                    Text(
                        stringResource(R.string.stations, results.size),
                        Modifier.padding(horizontal = if (settings.tiles) 4.dp else 16.dp, vertical = 8.dp),
                        style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                items(results, key = { it.id }) { s ->
                    val active = s.id == player.station?.id
                    val liked = s.id in repository.favorites
                    val play = { player.open(s, results) }
                    val like = { repository.toggleFavorite(s.id) }
                    if (settings.tiles) StationTile(s, active, frame, liked, play, like) else StationRow(s, active, frame, liked, play, like)
                }
            }
            ScrollThumb(list, bottom, ::read, Modifier.align(Alignment.TopEnd))
        }
    }
}

/** Auswahl eines Filters: zeigt den gewählten Wert und klappt die Möglichkeiten auf. */
@Composable
private fun <T> Filter(title: String, options: List<Pair<T, String>>, selected: T?, onSelect: (T?) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box {
        FilterChip(
            selected != null, { open = true }, { Text(options.firstOrNull { it.first == selected }?.second ?: title) },
            trailingIcon = { Icon(painterResource(R.drawable.ic_expand), null, Modifier.size(18.dp)) },
        )
        DropdownMenu(open, { open = false }) {
            DropdownMenuItem({ Text(stringResource(R.string.all)) }, { onSelect(null); open = false })
            options.forEach { (value, label) -> DropdownMenuItem({ Text(label) }, { onSelect(value); open = false }) }
        }
    }
}

/** Kachel: Das Logo trägt; langes Drücken merkt den Sender, ein Herz zeigt die Favoriten. */
@Composable
private fun StationTile(
    s: Station,
    active: Boolean,
    frame: State<AudioFrame>,
    liked: Boolean,
    onPlay: () -> Unit,
    onLike: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    val haptics = LocalHapticFeedback.current
    val shape = RoundedCornerShape(if (active) 40.dp else 26.dp)
    Column(
        Modifier.clip(RoundedCornerShape(26.dp)).combinedClickable(
            onLongClickLabel = stringResource(if (liked) R.string.favorite_remove else R.string.favorite_add),
            onLongClick = { haptics.performHapticFeedback(HapticFeedbackType.LongPress); onLike() },
            onClick = onPlay,
        ).semantics { selected = active },
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Box(Modifier.fillMaxWidth().aspectRatio(1f)) {
            StationArt(s, Modifier.fillMaxSize().then(if (active) Modifier.border(3.dp, colors.primary, shape).padding(6.dp) else Modifier).clip(shape))
            if (liked) {
                Icon(
                    painterResource(R.drawable.ic_heart), stringResource(R.string.favorite),
                    Modifier.align(Alignment.TopEnd).padding(6.dp).size(26.dp).clip(CircleShape).background(colors.surfaceContainer).padding(5.dp),
                    tint = colors.tertiary,
                )
            }
            if (active) {
                Box(
                    Modifier.align(Alignment.BottomCenter).padding(bottom = 2.dp).clip(CircleShape).background(colors.primary)
                        .padding(horizontal = 10.dp, vertical = 5.dp),
                ) { Equalizer(frame, colors.onPrimary, Modifier.size(width = 20.dp, height = 12.dp)) }
            }
        }
        Text(
            shortName(s), Modifier.padding(start = 4.dp, end = 4.dp, top = 6.dp, bottom = 12.dp), textAlign = TextAlign.Center,
            style = MaterialTheme.typography.labelLarge, maxLines = 2, overflow = TextOverflow.Ellipsis,
        )
    }
}
