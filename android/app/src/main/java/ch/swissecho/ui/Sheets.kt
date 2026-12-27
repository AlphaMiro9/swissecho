package ch.swissecho.ui

import android.app.SearchManager
import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.text.format.DateUtils
import android.widget.Toast
import androidx.compose.foundation.selection.selectable
import androidx.compose.material3.RadioButton
import androidx.compose.ui.semantics.Role
import ch.swissecho.devices
import ch.swissecho.playback.pickSpeaker
import ch.swissecho.playback.systemPicksSpeaker
import uniffi.swissecho.DuetSide
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.BottomSheetDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.ToggleButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.content.FileProvider
import ch.swissecho.Airing
import ch.swissecho.Episode
import ch.swissecho.Played
import ch.swissecho.PlayerViewModel
import ch.swissecho.Programme
import ch.swissecho.playback.Speaker
import ch.swissecho.playback.SpeakerSearch
import ch.swissecho.R
import ch.swissecho.Repository
import ch.swissecho.Settings
import ch.swissecho.Show
import ch.swissecho.downloads
import ch.swissecho.playback.BANDS
import ch.swissecho.playback.MAX_GAIN
import ch.swissecho.playback.Recorder
import ch.swissecho.playback.Recording
import ch.swissecho.playback.parseGains
import ch.swissecho.visuals.Microphone
import ch.swissecho.visuals.NoSignal
import ch.swissecho.visuals.SleepingMoon
import java.io.File
import kotlin.math.roundToInt
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.swissecho.Station

private val PRESETS = listOf(
    "0,0,0,0,0" to R.string.eq_flat,
    "6,4,0,0,1" to R.string.eq_bass,
    "-4,0,4,3,0" to R.string.eq_voice,
    "0,0,1,4,6" to R.string.eq_treble,
)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun EqualizerSheet(player: PlayerViewModel, settings: Settings, close: () -> Unit) {
    ModalBottomSheet(onDismissRequest = close) {
        Column(Modifier.padding(horizontal = 20.dp).padding(bottom = 24.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(stringResource(R.string.equalizer), style = MaterialTheme.typography.headlineSmall)
            val gains = parseGains(settings.equalizer)
            Choice(
                PRESETS.map { (value, label) -> value to stringResource(label) },
                { parseGains(it) == gains },
                { settings.equalizer = it; player.applyEqualizer() },
            )
            BANDS.forEachIndexed { i, hz ->
                val name = if (hz >= 1000) "${hz / 1000f} kHz" else "$hz Hz"
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(name, Modifier.width(72.dp), style = MaterialTheme.typography.labelLarge)
                    Slider(
                        value = gains[i],
                        onValueChange = { v ->
                            settings.equalizer = gains.toMutableList().also { it[i] = v.roundToInt().toFloat() }.joinToString(",")
                        },
                        onValueChangeFinished = player::applyEqualizer,
                        valueRange = -MAX_GAIN..MAX_GAIN,
                        modifier = Modifier.weight(1f).semantics { contentDescription = name },
                    )
                    Text("%+d dB".format(gains[i].toInt()), Modifier.width(56.dp), style = MaterialTheme.typography.labelMedium)
                }
            }
        }
    }
}

/** Blätter, die der Player öffnen kann. */
enum class Panel { MORE, PROGRAMME, EQUALIZER, TITLES, SLEEP, CAST }

@Composable
private fun SheetTitle(text: String, modifier: Modifier = Modifier) {
    Text(text, modifier.padding(horizontal = 20.dp, vertical = 8.dp).semantics { heading() }, style = MaterialTheme.typography.headlineSmall)
}

@Composable
private fun Entry(icon: Int, label: String, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().clickable(onClick = onClick).padding(horizontal = 20.dp, vertical = 16.dp),
        horizontalArrangement = Arrangement.spacedBy(20.dp), verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(painterResource(icon), null, tint = MaterialTheme.colorScheme.primary)
        Text(label, style = MaterialTheme.typography.titleMedium)
    }
}

/** Alles, was man seltener braucht. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun MoreSheet(player: PlayerViewModel, settings: Settings, onOpen: (Panel) -> Unit, close: () -> Unit) {
    ModalBottomSheet(onDismissRequest = close) {
        Column(Modifier.verticalScroll(rememberScrollState()).padding(bottom = 24.dp)) {
            if (player.clip == null && player.station?.let(Programme::available) == true) {
                Entry(R.drawable.ic_mic, stringResource(R.string.programme)) { onOpen(Panel.PROGRAMME) }
            }
            if (player.clip != null) {
                Row(Modifier.padding(horizontal = 20.dp, vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(20.dp), verticalAlignment = Alignment.CenterVertically) {
                    Icon(painterResource(R.drawable.ic_speed), null, tint = MaterialTheme.colorScheme.primary)
                    Text(stringResource(R.string.speed), style = MaterialTheme.typography.titleMedium)
                }
                Choice(
                    listOf(80, 100, 125, 150, 200).map { it to "%s×".format((it / 100f).toString().removeSuffix(".0")) },
                    { it == settings.speed }, { settings.speed = it }, Modifier.padding(start = 20.dp, end = 20.dp, bottom = 8.dp),
                )
            }
            Entry(R.drawable.ic_history, stringResource(R.string.history)) { onOpen(Panel.TITLES) }
            Entry(R.drawable.ic_equalizer, stringResource(R.string.equalizer)) { onOpen(Panel.EQUALIZER) }
        }
    }
}

/** Schlaftimer mit Zeiten zum Antippen. */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun SleepSheet(player: PlayerViewModel, close: () -> Unit) {
    ModalBottomSheet(onDismissRequest = close) {
        Column(Modifier.fillMaxWidth().padding(horizontal = 20.dp).padding(bottom = 28.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            SleepingMoon(Modifier.height(150.dp))
            Text(stringResource(R.string.sleep), Modifier.padding(vertical = 12.dp).semantics { heading() }, style = MaterialTheme.typography.headlineMediumEmphasized)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally)) {
                for (minutes in listOf(0, 15, 30, 60, 90)) {
                    ToggleButton(minutes == player.sleepMinutes, { player.setSleep(minutes); close() }) {
                        Text(if (minutes == 0) stringResource(R.string.off) else stringResource(R.string.minutes, minutes))
                    }
                }
            }
        }
    }
}

/** So viele Millisekunden verschiebt ein Druck. */
private const val SHIFT_STEP = 5

/** Geräte im WLAN zum Antippen, oder zurück aufs Handy. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun CastSheet(player: PlayerViewModel, close: () -> Unit) {
    ModalBottomSheet(onDismissRequest = close) {
        Column(Modifier.padding(bottom = 24.dp)) {
            val devices = LocalContext.current.devices
            val side = devices.side
            if (player.castName.isNotEmpty() && side != null) {
                SheetTitle(stringResource(R.string.duet_with, player.castName))
                Text(stringResource(R.string.duet_text), Modifier.padding(horizontal = 20.dp), color = MaterialTheme.colorScheme.onSurfaceVariant)
                for ((one, label) in listOf(DuetSide.BOTH to R.string.duet_both, DuetSide.LEFT to R.string.duet_left, DuetSide.RIGHT to R.string.duet_right)) {
                    Row(
                        Modifier.fillMaxWidth().selectable(side == one, role = Role.RadioButton) { devices.choose(one) }.padding(horizontal = 20.dp, vertical = 12.dp),
                        Arrangement.spacedBy(16.dp), Alignment.CenterVertically,
                    ) {
                        RadioButton(side == one, null)
                        Text(stringResource(label), style = MaterialTheme.typography.bodyLarge)
                    }
                }
                Text(stringResource(R.string.duet_echo), Modifier.padding(horizontal = 20.dp, vertical = 8.dp), color = MaterialTheme.colorScheme.onSurfaceVariant)
                FlowRow(
                    Modifier.fillMaxWidth().padding(horizontal = 20.dp), Arrangement.spacedBy(12.dp),
                    itemVerticalAlignment = Alignment.CenterVertically,
                ) {
                    FilledTonalButton({ devices.move(devices.shift + SHIFT_STEP) }) { Text(stringResource(R.string.duet_sooner)) }
                    Text("${devices.shift} ms")
                    FilledTonalButton({ devices.move(devices.shift - SHIFT_STEP) }) { Text(stringResource(R.string.duet_later)) }
                }
                Entry(R.drawable.ic_cast, stringResource(R.string.duet_end)) { player.castTo(null); close() }
                return@Column
            }
            if (player.castName.isNotEmpty()) {
                SheetTitle(stringResource(R.string.cast_on, player.castName))
                Entry(R.drawable.ic_cast, stringResource(R.string.cast_back)) { player.castTo(null); close() }
                return@Column
            }
            val context = LocalContext.current
            var found by remember { mutableStateOf(emptyList<Speaker>()) }
            DisposableEffect(Unit) {
                val search = if (systemPicksSpeaker) null else SpeakerSearch(context) { found = it }
                onDispose { search?.stop() }
            }
            SheetTitle(stringResource(if (devices.view.devices.isEmpty()) R.string.cast else R.string.cast_where))
            // Verbundene Geräte zuerst: Sie müssen nicht erst gefunden werden.
            for (device in devices.view.devices) {
                Entry(R.drawable.ic_devices, stringResource(R.string.duet_with, device.name)) { devices.playTogether(device.id); close() }
            }
            if (systemPicksSpeaker) {
                Entry(R.drawable.ic_cast, stringResource(R.string.cast_pick)) {
                    pickSpeaker(context, player::castTo) { Toast.makeText(context, R.string.cast_failed, Toast.LENGTH_SHORT).show() }
                    close()
                }
                return@Column
            }
            found.forEach { speaker -> Entry(R.drawable.ic_cast, speaker.name) { player.castTo(speaker); close() } }
            if (found.isEmpty()) {
                Text(stringResource(R.string.cast_searching), Modifier.padding(horizontal = 20.dp, vertical = 8.dp), style = MaterialTheme.typography.titleMedium)
                Text(stringResource(R.string.cast_hint), Modifier.padding(horizontal = 20.dp), color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
}

/** Gespielte und gemerkte Titel; Antippen bietet die Suche in Musikdiensten an. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TitlesSheet(repository: Repository, close: () -> Unit) {
    var saved by rememberSaveable { mutableStateOf(false) }
    ModalBottomSheet(onDismissRequest = close) {
        SheetTitle(stringResource(R.string.history))
        Choice(
            listOf(false to stringResource(R.string.titles_played), true to stringResource(R.string.titles_saved)),
            { it == saved }, { saved = it }, Modifier.padding(horizontal = 20.dp, vertical = 8.dp),
        )
        val list = if (saved) repository.saved else repository.history
        if (list.isEmpty()) {
            Text(stringResource(if (saved) R.string.saved_empty else R.string.history_empty), Modifier.padding(20.dp).padding(bottom = 24.dp))
            return@ModalBottomSheet
        }
        LazyColumn(Modifier.weight(1f, fill = false)) {
            items(list) { TitleRow(it, repository) }
            if (!saved) {
                item {
                    TextButton(onClick = repository::clearHistory, Modifier.padding(horizontal = 8.dp)) {
                        Text(stringResource(R.string.history_clear))
                    }
                }
            }
        }
    }
}

@Composable
private fun TitleRow(entry: Played, repository: Repository) {
    val context = LocalContext.current
    var menu by remember { mutableStateOf(false) }
    fun open(intent: Intent) {
        menu = false
        runCatching { context.startActivity(intent) }
    }
    fun page(address: String) = open(Intent(Intent.ACTION_VIEW, Uri.parse(address + Uri.encode(entry.title.replace(" - ", " ")))))
    Row(Modifier.fillMaxWidth().clickable { menu = true }.padding(start = 20.dp, end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f).padding(vertical = 10.dp)) {
            Text(entry.title, style = MaterialTheme.typography.titleMedium)
            val time = DateUtils.getRelativeTimeSpanString(entry.time, System.currentTimeMillis(), DateUtils.MINUTE_IN_MILLIS)
            Text("${entry.station} · $time", style = MaterialTheme.typography.bodySmall)
            DropdownMenu(menu, { menu = false }) {
                DropdownMenuItem({ Text(stringResource(R.string.open_spotify)) }, { page("https://open.spotify.com/search/") })
                DropdownMenuItem({ Text(stringResource(R.string.open_ytmusic)) }, { page("https://music.youtube.com/search?q=") })
                DropdownMenuItem(
                    { Text(stringResource(R.string.open_web)) },
                    { open(Intent(Intent.ACTION_WEB_SEARCH).putExtra(SearchManager.QUERY, entry.title)) },
                )
            }
        }
        val kept = repository.isSaved(entry.title)
        IconButton(onClick = { repository.toggleSaved(entry.station, entry.title) }, Modifier.semantics { selected = kept }) {
            Icon(painterResource(if (kept) R.drawable.ic_bookmark else R.drawable.ic_bookmark_outline), stringResource(R.string.save_title))
        }
    }
}

/** Eine Aufnahme zum Anhören, Teilen und Löschen. */
@Composable
fun RecordingRow(recording: Recording, onPlay: () -> Unit, onDelete: () -> Unit, modifier: Modifier = Modifier) {
    val context = LocalContext.current
    val colors = MaterialTheme.colorScheme
    Row(
        modifier.fillMaxWidth().clip(RoundedCornerShape(24.dp)).background(colors.surfaceContainerHigh).clickable(onClick = onPlay)
            .padding(start = 12.dp, top = 8.dp, bottom = 8.dp, end = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(
            painterResource(R.drawable.ic_play), stringResource(R.string.play),
            Modifier.clip(CircleShape).background(colors.primaryContainer).padding(12.dp), tint = colors.onPrimaryContainer,
        )
        Column(Modifier.weight(1f).padding(horizontal = 14.dp)) {
            Text(recording.name, style = MaterialTheme.typography.titleMedium, maxLines = 2, overflow = TextOverflow.Ellipsis)
            if (recording.duration > 0) Text(clock(recording.duration), style = MaterialTheme.typography.bodySmall, color = colors.onSurfaceVariant)
        }
        IconButton(onClick = { share(context, recording) }) { Icon(painterResource(R.drawable.ic_share), stringResource(R.string.share)) }
        IconButton(onClick = onDelete) { Icon(painterResource(R.drawable.ic_delete), stringResource(R.string.delete)) }
    }
}

@Composable
fun DeleteRecording(recording: Recording, close: () -> Unit, onConfirm: () -> Unit) {
    AlertDialog(
        onDismissRequest = close,
        title = { Text(stringResource(R.string.delete_recording)) },
        text = { Text(recording.name) },
        confirmButton = { TextButton(onClick = onConfirm) { Text(stringResource(R.string.delete)) } },
        dismissButton = { TextButton(onClick = close) { Text(stringResource(R.string.cancel)) } },
    )
}

private fun share(context: Context, recording: Recording) {
    val uri = if (recording.uri.scheme != "file") recording.uri
    else FileProvider.getUriForFile(context, context.packageName + ".files", File(recording.uri.path!!))
    val send = Intent(Intent.ACTION_SEND).setType("audio/mp4").putExtra(Intent.EXTRA_STREAM, uri).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    send.clipData = ClipData.newRawUri(null, uri)
    runCatching { context.startActivity(Intent.createChooser(send, null)) }
}

/** Laufende und nächste Sendung, darunter alles zum Nachhören. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ProgrammeSheet(station: Station, player: PlayerViewModel, close: () -> Unit) {
    val context = LocalContext.current
    var show by remember { mutableStateOf<Show?>(null) }
    val airing by produceState<Pair<Airing?, Airing?>?>(null, station.id) { value = Programme.now(station) }
    // Erstes false: lädt noch.
    val shows by produceState<Pair<Boolean, List<Show>?>>(false to null, station.id) {
        if (Programme.hasShows(station)) value = true to Programme.shows(station)
    }
    val scope = rememberCoroutineScope()
    var opening by remember { mutableStateOf<String?>(null) }
    var failed by remember { mutableStateOf(false) }
    val list = rememberLazyListState()
    ModalBottomSheet(onDismissRequest = close) {
        BackPages(show, null, { if (it == null) 0 else 1 }, { show = null }, color = BottomSheetDefaults.ContainerColor) { open ->
            Column {
                if (open != null) {
                    val episodes by produceState<Pair<Boolean, List<Episode>?>>(false to null, open.id) { value = true to Programme.episodes(open) }
                    Row(Modifier.padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                        IconButton(onClick = { show = null }) { Icon(painterResource(R.drawable.ic_arrow_back), stringResource(R.string.back)) }
                        Text(open.title, Modifier.weight(1f).semantics { heading() }, style = MaterialTheme.typography.titleLarge, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    }
                    if (failed) Text(stringResource(R.string.load_failed), Modifier.padding(horizontal = 20.dp), color = MaterialTheme.colorScheme.error)
                    Loaded(episodes, R.string.episodes_empty) { list ->
                        LazyColumn(Modifier.weight(1f, fill = false)) {
                            items(list) { e ->
                                val date = if (e.time > 0) DateUtils.formatDateTime(LocalContext.current, e.time, DateUtils.FORMAT_SHOW_DATE or DateUtils.FORMAT_SHOW_YEAR) else null
                                val length = if (e.duration > 0) clock(e.duration) else null
                                MediaRow(e.image, e.title, listOfNotNull(date, length).joinToString(" · "), opening == e.id) {
                                    if (opening != null) return@MediaRow
                                    opening = e.id
                                    failed = false
                                    scope.launch {
                                        val address = context.downloads.address(e)
                                        opening = null
                                        if (address == null) failed = true else {
                                            player.playClip(address, e.title, e.show, e.image, e.duration, open.id)
                                            close()
                                        }
                                    }
                                }
                            }
                        }
                    }
                    return@Column
                }
                LazyColumn(Modifier.weight(1f, fill = false), list) {
                    item { SheetTitle(station.name) }
                    airing?.let { (now, next) ->
                        item {
                            now?.let { AiringRow(R.string.airing_now, it) }
                            next?.let { AiringRow(R.string.airing_next, it) }
                        }
                    }
                    if (Programme.hasShows(station)) {
                        item {
                            Text(
                                stringResource(R.string.podcasts), Modifier.padding(start = 20.dp, top = 16.dp, bottom = 4.dp).semantics { heading() },
                                style = MaterialTheme.typography.titleMedium, color = MaterialTheme.colorScheme.primary,
                            )
                            if (shows.second.isNullOrEmpty()) Loaded(shows, R.string.episodes_empty) {}
                        }
                        items(shows.second.orEmpty()) { s -> MediaRow(s.image, s.title, s.lead, false) { show = s } }
                    }
                }
            }
        }
    }
}

/** Zeigt beim Laden den Fortschritt, danach Inhalt, Leere oder Fehler. */
@Composable
private fun <T> Loaded(state: Pair<Boolean, List<T>?>, empty: Int, content: @Composable (List<T>) -> Unit) {
    val list = state.second
    when {
        !state.first -> Box(Modifier.fillMaxWidth().padding(32.dp), contentAlignment = Alignment.Center) { Microphone(Modifier.height(130.dp)) }
        list == null -> Column(Modifier.fillMaxWidth().padding(20.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            NoSignal(Modifier.height(130.dp))
            Text(stringResource(R.string.load_failed), Modifier.padding(top = 12.dp))
        }
        list.isEmpty() -> Column(Modifier.fillMaxWidth().padding(20.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Microphone(Modifier.height(130.dp))
            Text(stringResource(empty), Modifier.padding(top = 12.dp))
        }
        else -> content(list)
    }
}

@Composable
private fun AiringRow(label: Int, airing: Airing) {
    val context = LocalContext.current
    fun time(at: Long) = DateUtils.formatDateTime(context, at, DateUtils.FORMAT_SHOW_TIME)
    Column(Modifier.padding(horizontal = 20.dp, vertical = 6.dp)) {
        val span = if (airing.start > 0 && airing.end > 0) " · ${time(airing.start)}–${time(airing.end)}" else ""
        Text(stringResource(label) + span, style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
        Text(airing.title, style = MaterialTheme.typography.titleMedium)
    }
}

@Composable
private fun MediaRow(image: String, title: String, detail: String, busy: Boolean, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().clickable(onClick = onClick).padding(horizontal = 20.dp, vertical = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(14.dp), verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(contentAlignment = Alignment.Center) {
            ClipArt(image, Modifier.size(56.dp).clip(RoundedCornerShape(16.dp)))
            if (busy) CircularProgressIndicator(Modifier.size(32.dp))
        }
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.titleMedium, maxLines = 2, overflow = TextOverflow.Ellipsis)
            if (detail.isNotEmpty()) Text(detail, style = MaterialTheme.typography.bodySmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
    }
}
