package ch.swissecho.ui

import androidx.compose.ui.text.style.TextAlign
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.DropdownMenu
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.background
import ch.swissecho.moveTo
import ch.swissecho.dropped
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyGridScope
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import ch.swissecho.Line
import ch.swissecho.PlayerViewModel
import ch.swissecho.R
import ch.swissecho.Repository
import ch.swissecho.downloads
import ch.swissecho.groups
import ch.swissecho.playback.Recorder
import ch.swissecho.playback.Recording
import ch.swissecho.rows
import ch.swissecho.visuals.HeartWithHeadphones
import ch.swissecho.visuals.StationArt
import ch.swissecho.visuals.TapeReels
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import sh.calvin.reorderable.ReorderableItem
import sh.calvin.reorderable.rememberReorderableLazyGridState

private val Line.key: String get() = if (this is Line.Item) id else "g:" + (this as Line.Header).name

private const val EMPTY = "leer:"

private fun LazyGridScope.wide(key: String, content: @Composable () -> Unit) =
    item(key = key, span = { GridItemSpan(maxLineSpan) }) { content() }

/**
 * Favoriten in Gruppen, darunter geladene Folgen und die Aufnahmen. Gedrückt halten und ziehen ordnet um;
 * ein Sender gehört zur Überschrift über ihm.
 */
@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun FavoritesScreen(player: PlayerViewModel, repository: Repository, bottom: Dp, modifier: Modifier) {
    val context = LocalContext.current
    val downloads = context.downloads
    val haptics = LocalHapticFeedback.current
    val scope = rememberCoroutineScope()
    val colors = MaterialTheme.colorScheme
    var lines by remember(repository.groups) { mutableStateOf(rows(repository.groups)) }
    // Sender, für den gerade eine neue Gruppe entsteht.
    var joining by rememberSaveable { mutableStateOf<String?>(null) }
    // Name der Gruppe im Dialog; leer für eine neue.
    var naming by rememberSaveable { mutableStateOf<String?>(null) }
    var recordings by remember { mutableStateOf<List<Recording>>(emptyList()) }
    var doomed by remember { mutableStateOf<Recording?>(null) }
    suspend fun load() {
        recordings = withContext(Dispatchers.IO) { Recorder.list(context) }
    }
    // Eine laufende Aufnahme erscheint, sobald sie fertig ist.
    LaunchedEffect(player.recordingSince) { load() }

    fun save(changed: List<Line>) {
        repository.arrange(groups(changed))
        lines = rows(repository.groups)
    }
    fun moved(from: Int, to: Int) = lines.toMutableList().apply { add(to, removeAt(from)) }

    // Langes Drücken ohne Ziehen öffnet das Menü dieses Senders.
    var menu by remember { mutableStateOf<String?>(null) }
    var travelled by remember { mutableStateOf(false) }
    // Das Loslassen danach zählt sonst zusätzlich als Antippen, und der Sender startet ungewollt.
    var held by remember { mutableStateOf(false) }

    val grid = rememberLazyGridState()
    val reorder = rememberReorderableLazyGridState(grid) { from, to ->
        val item = lines.firstOrNull { it.key == from.key }
        // Das Feld einer leeren Gruppe zählt wie ihre Überschrift.
        val target = lines.firstOrNull { it.key == to.key || it.key == (to.key as? String)?.removePrefix(EMPTY) }
        if (item != null && target != null) {
            travelled = true
            val next = dropped(lines, item, target)
            if (next != lines) haptics.performHapticFeedback(HapticFeedbackType.SegmentTick)
            lines = next
        }
    }
    val up = stringResource(R.string.move_up)
    val down = stringResource(R.string.move_down)
    val remove = stringResource(R.string.favorite_remove)
    val move = stringResource(R.string.group_move)
    LazyVerticalGrid(GridCells.Adaptive(104.dp), modifier, grid, contentPadding = PaddingValues(start = 8.dp, end = 8.dp, top = 8.dp, bottom = bottom)) {
        wide("top") {
            Column(Modifier.padding(horizontal = 8.dp, vertical = 12.dp)) {
                if (lines.none { it is Line.Item }) HeartWithHeadphones(Modifier.fillMaxWidth().height(170.dp))
                Text(
                    stringResource(R.string.favorites), Modifier.semantics { heading() },
                    style = MaterialTheme.typography.displaySmallEmphasized, color = colors.onSurface,
                )
                val hint = when (lines.count { it is Line.Item }) {
                    0 -> R.string.empty_fav
                    1 -> null
                    else -> R.string.favorites_hint
                }
                hint?.let { Text(stringResource(it), color = colors.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium) }
            }
        }
        // Eine leere Gruppe zeigt ein Feld von der Grösse eines Senders. Als Ziel zählt nur, wessen Mitte überdeckt
        // ist; bei der breiten Überschrift allein müsste man genau die Mitte des Bildschirms treffen.
        val shown = lines.flatMapIndexed { i, line ->
            if (line is Line.Header && lines.getOrNull(i + 1) !is Line.Item) listOf(line.key to line, EMPTY + line.key to line) else listOf(line.key to line)
        }
        items(shown, key = { it.first }, span = { if (it.second is Line.Header && !it.first.startsWith(EMPTY)) GridItemSpan(maxLineSpan) else GridItemSpan(1) }) { (key, line) ->
            ReorderableItem(reorder, key = key) { dragging ->
                if (key.startsWith(EMPTY)) DropField() else when (line) {
                    is Line.Header -> Row(
                        Modifier.fillMaxWidth().padding(top = 12.dp).clip(RoundedCornerShape(16.dp)).clickable { naming = line.name }
                            .padding(horizontal = 8.dp, vertical = 10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            line.name, Modifier.weight(1f).semantics { heading() }, maxLines = 1, overflow = TextOverflow.Ellipsis,
                            style = MaterialTheme.typography.titleLargeEmphasized, color = colors.primary,
                        )
                        Icon(painterResource(R.drawable.ic_edit), stringResource(R.string.group_rename), tint = colors.onSurfaceVariant)
                    }
                    is Line.Item -> {
                        // Ein eigener Sender kann inzwischen gelöscht sein.
                        val s = repository.station(line.id) ?: return@ReorderableItem
                        val active = player.clip == null && s.id == player.station?.id
                        Column(
                            Modifier
                                .longPressDraggableHandle(
                                    onDragStarted = { travelled = false; held = true; haptics.performHapticFeedback(HapticFeedbackType.LongPress) },
                                    onDragStopped = { held = false; if (travelled) save(lines) else menu = s.id },
                                )
                                .graphicsLayer {
                                    scaleX = if (dragging) 1.08f else 1f
                                    scaleY = scaleX
                                }
                                .clip(RoundedCornerShape(28.dp))
                                .clickable { if (!held) player.open(s, repository.favoriteStations()) }
                                .semantics {
                                    val i = lines.indexOf(line)
                                    customActions = listOfNotNull(
                                        CustomAccessibilityAction(up) { save(moved(i, i - 1)); true }.takeIf { i > 0 },
                                        CustomAccessibilityAction(down) { save(moved(i, i + 1)); true }.takeIf { i < lines.lastIndex },
                                        CustomAccessibilityAction(remove) { repository.toggleFavorite(s.id); true },
                                        CustomAccessibilityAction(move) { menu = s.id; true },
                                    )
                                }
                                .padding(6.dp),
                        ) {
                            StationArt(s, Modifier.fillMaxWidth().aspectRatio(1f).clip(RoundedCornerShape(if (active) 48.dp else 24.dp)))
                            Text(
                                shortName(s), Modifier.padding(horizontal = 4.dp, vertical = 6.dp), maxLines = 1, overflow = TextOverflow.Ellipsis,
                                style = MaterialTheme.typography.labelLarge, color = if (active) colors.primary else colors.onSurface,
                            )
                            StationMenu(
                                menu == s.id, repository.groups.filter { s.id !in it.ids && (it.name.isNotEmpty() || lines.first() is Line.Header || it.ids.isNotEmpty()) }.map { it.name },
                                close = { menu = null },
                                onMove = { repository.arrange(moveTo(repository.groups, s.id, it)) },
                                onNew = { joining = s.id; naming = "" },
                            ) { repository.toggleFavorite(s.id) }
                        }
                    }
                }
            }
        }
        if (lines.any { it is Line.Item }) {
            wide("add") {
                Row { TextButton(onClick = { naming = "" }) { Text(stringResource(R.string.group_add)) } }
            }
        }
        // Anders als bei den Aufnahmen steht hier nichts, solange nichts geladen ist: Den Weg zeigen die Podcasts.
        if (downloads.all.isNotEmpty()) {
            wide("downloads") {
                Text(
                    stringResource(R.string.downloads),
                    Modifier.padding(start = 8.dp, end = 8.dp, top = 24.dp, bottom = 8.dp).semantics { heading() },
                    style = MaterialTheme.typography.headlineMediumEmphasized, color = colors.onSurface,
                )
            }
            items(downloads.all, key = { "d:" + it.job }, span = { GridItemSpan(maxLineSpan) }) { d ->
                DownloadCard(d, player, repository, Modifier.animateItem().padding(horizontal = 6.dp, vertical = 3.dp).fillMaxWidth())
            }
        }
        wide("recordings") {
            Column(Modifier.padding(start = 8.dp, end = 8.dp, top = 24.dp, bottom = 8.dp)) {
                Text(
                    stringResource(R.string.recordings), Modifier.semantics { heading() },
                    style = MaterialTheme.typography.headlineMediumEmphasized, color = colors.onSurface,
                )
                if (recordings.isEmpty()) {
                    TapeReels(player.recordingSince > 0, Modifier.fillMaxWidth().padding(vertical = 12.dp).height(140.dp))
                    Text(stringResource(R.string.recordings_empty), color = colors.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
                }
            }
        }
        items(recordings, key = { it.uri.toString() }, span = { GridItemSpan(maxLineSpan) }) { r ->
            val label = stringResource(R.string.recordings)
            RecordingRow(
                r, { player.playClip(r.uri.toString(), r.name, label, "") }, { doomed = r },
                Modifier.animateItem().padding(horizontal = 6.dp, vertical = 3.dp),
            )
        }
    }
    naming?.let { old ->
        GroupDialog(
            old, { naming = null; joining = null },
            onDelete = {
                naming = null
                save(lines.filterNot { it is Line.Header && it.name == old })
            },
        ) { name ->
            naming = null
            val station = joining
            joining = null
            if (station != null) repository.arrange(moveTo(repository.groups, station, name))
            else save(
                if (old.isEmpty()) lines + Line.Header(name)
                else lines.map { if (it is Line.Header && it.name == old) Line.Header(name) else it },
            )
        }
    }
    doomed?.let { r ->
        DeleteRecording(r, { doomed = null }) {
            doomed = null
            scope.launch {
                withContext(Dispatchers.IO) { Recorder.delete(context, r) }
                load()
            }
        }
    }
}

/** Platz einer leeren Gruppe: zeigt, wohin man ziehen kann. */
@Composable
private fun DropField() {
    val colors = MaterialTheme.colorScheme
    Box(
        Modifier.padding(6.dp).fillMaxWidth().aspectRatio(1f).clip(RoundedCornerShape(24.dp)).background(colors.surfaceContainerHigh.copy(alpha = 0.7f)),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            stringResource(R.string.group_drop), Modifier.padding(8.dp), color = colors.onSurfaceVariant,
            style = MaterialTheme.typography.labelLarge, textAlign = TextAlign.Center,
        )
    }
}

/** Menü nach langem Drücken: in eine andere Gruppe verschieben oder entfernen. */
@Composable
private fun StationMenu(open: Boolean, others: List<String>, close: () -> Unit, onMove: (String) -> Unit, onNew: () -> Unit, onRemove: () -> Unit) {
    DropdownMenu(open, close, shape = RoundedCornerShape(20.dp)) {
        Text(
            stringResource(R.string.group_move), Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
            style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        for (name in others) {
            DropdownMenuItem({ Text(name.ifEmpty { stringResource(R.string.group_none) }, maxLines = 1, overflow = TextOverflow.Ellipsis) }, { close(); onMove(name) }, leadingIcon = { Icon(painterResource(R.drawable.ic_heart), null) })
        }
        DropdownMenuItem({ Text(stringResource(R.string.group_new)) }, { close(); onNew() }, leadingIcon = { Icon(painterResource(R.drawable.ic_add), null) })
        HorizontalDivider(Modifier.padding(vertical = 4.dp))
        DropdownMenuItem({ Text(stringResource(R.string.favorite_remove)) }, { close(); onRemove() }, leadingIcon = { Icon(painterResource(R.drawable.ic_delete), null) })
    }
}

@Composable
private fun GroupDialog(old: String, close: () -> Unit, onDelete: () -> Unit, onName: (String) -> Unit) {
    var name by rememberSaveable { mutableStateOf(old) }
    AlertDialog(
        onDismissRequest = close,
        title = { Text(stringResource(if (old.isEmpty()) R.string.group_add else R.string.group_rename)) },
        text = {
            Column {
                OutlinedTextField(name, { name = it.take(40) }, label = { Text(stringResource(R.string.group_name)) }, singleLine = true)
                if (old.isNotEmpty()) {
                    FilledTonalButton(onClick = onDelete, Modifier.padding(top = 12.dp)) { Text(stringResource(R.string.group_delete)) }
                }
            }
        },
        confirmButton = {
            TextButton(onClick = { onName(name.trim()) }, enabled = name.isNotBlank()) { Text(stringResource(R.string.save)) }
        },
        dismissButton = { TextButton(onClick = close) { Text(stringResource(R.string.cancel)) } },
    )
}
