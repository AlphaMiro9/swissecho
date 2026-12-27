package ch.swissecho.ui

import androidx.annotation.StringRes
import ch.swissecho.settings
import ch.swissecho.metered
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.semantics.Role
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.animation.core.Animatable
import ch.swissecho.visuals.artColor
import android.text.format.DateUtils
import android.widget.Toast
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.foundation.background
import androidx.compose.foundation.basicMarquee
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.gestures.snapping.rememberSnapFlingBehavior
import androidx.compose.foundation.interaction.DragInteraction
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LoadingIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.preferredFrameRate
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import ch.swissecho.Airing
import ch.swissecho.Episode
import ch.swissecho.PlayerViewModel
import ch.swissecho.Programme
import ch.swissecho.R
import ch.swissecho.Repository
import ch.swissecho.Settings
import ch.swissecho.Show
import ch.swissecho.devices
import ch.swissecho.downloads
import ch.swissecho.moment
import ch.swissecho.playback.CLIP
import ch.swissecho.playback.pickSpeaker
import ch.swissecho.playback.systemPicksSpeaker
import ch.swissecho.visuals.AudioFrame
import ch.swissecho.visuals.NoSignal
import ch.swissecho.visuals.SoundRing
import ch.swissecho.visuals.StationArt
import kotlin.math.roundToInt
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlin.reflect.KMutableProperty0
import uniffi.swissecho.Station

/** Seitenrand und Abstand innerhalb einer Knopfgruppe. */
private val SIDE = 24.dp
private val GAP = 6.dp

/** Der grosse Player. Nach unten ziehen oder "Zurück" schliesst ihn. */
@Composable
fun PlayerScreen(
    player: PlayerViewModel,
    repository: Repository,
    settings: Settings,
    frame: State<AudioFrame>,
    /** Meldet beim Herunterziehen, wie weit der Player schon geschlossen ist. */
    onDrag: (Float) -> Unit,
    onRelease: (Boolean) -> Unit,
    modifier: Modifier,
) {
    var panel by rememberSaveable { mutableStateOf<Panel?>(null) }
    val gesture = modifier
        .pointerInput(Unit) {
            var drag = 0f
            var up = 0f
            detectVerticalDragGestures(
                onDragStart = { drag = 0f; up = 0f },
                onDragEnd = {
                    onRelease(drag > size.height * 0.16f)
                    // Überall hochwischen genügt; ganz unten gehört die Geste dem System.
                    if (drag == 0f && up > 48.dp.toPx()) {
                        if (player.clip != null) settings.episodesFolded = false else settings.dialFolded = false
                    }
                },
                onDragCancel = { onRelease(false) },
            ) { _, delta ->
                up -= delta
                drag = (drag + delta).coerceAtLeast(0f)
                onDrag((drag / size.height).coerceAtMost(0.95f))
            }
        }
        .safeDrawingPadding()
    BoxWithConstraints(gesture) {
        if (maxWidth > maxHeight) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Artwork(player, frame, Modifier.weight(1f).fillMaxHeight())
                Column(
                    Modifier.weight(1f).fillMaxHeight().verticalScroll(rememberScrollState()),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.Center,
                ) {
                    PlayerBar(player) { panel = Panel.CAST }
                    Titles(player, repository) { panel = Panel.PROGRAMME }
                    if (player.clip != null) ClipProgress(player) else Timeline(player)
                    Extras(player, repository, { panel = Panel.SLEEP }) { panel = Panel.MORE }
                    Transport(player)
                }
            }
        } else {
            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                PlayerBar(player) { panel = Panel.CAST }
                Artwork(player, frame, Modifier.weight(1f).fillMaxWidth())
                Titles(player, repository) { panel = Panel.PROGRAMME }
                if (player.clip != null) ClipProgress(player) else Timeline(player)
                Extras(player, repository, { panel = Panel.SLEEP }) { panel = Panel.MORE }
                Transport(player)
                val dial = remember(repository.groups, repository.all, settings.region, settings.genres) {
                    val favorites = repository.favoriteStations()
                    // Favoriten zuerst, danach Vorschläge passend zur Tageszeit, damit die Skala nie leer wirkt.
                    (favorites + repository.forYou(moment(), 60, repository.favorites).filter { it.id !in repository.favorites }).take(60)
                }
                // Ein Sender von anderswo (Karte, Suche) kommt dazu und bleibt, damit die Skala beim Weiterdrehen nicht springt,
                // auch wenn gerade eine neue Senderliste eintrifft.
                var guest by remember { mutableStateOf<Station?>(null) }
                player.station?.let { playing -> if (playing != guest && dial.none { it.id == playing.id }) guest = playing }
                val shown = remember(dial, guest) { withGuest(dial, guest?.takeIf { g -> dial.none { it.id == g.id } }, repository.favoriteStations().size) }
                when {
                    player.clip == null -> Foldable(settings::dialFolded, R.string.dial_show, R.string.dial_hide) { Dial(shown, player) }
                    // Eine Aufnahme ohne angefangene Folgen hat nichts, was sich einklappen liesse.
                    repository.started.isEmpty() -> Spacer(Modifier.height(176.dp))
                    else -> Foldable(settings::episodesFolded, R.string.episodes_show, R.string.episodes_hide) { MoreEpisodes(player, repository) }
                }
            }
        }
    }
    val close = { panel = null }
    when (panel) {
        Panel.MORE -> MoreSheet(player, settings, { panel = it }, close)
        Panel.PROGRAMME -> player.station?.let { ProgrammeSheet(it, player, close) }
        Panel.EQUALIZER -> EqualizerSheet(player, settings, close)
        Panel.SLEEP -> SleepSheet(player, close)
        Panel.TITLES -> TitlesSheet(repository, close)
        Panel.CAST -> CastSheet(player, close)
        null -> Unit
    }
}

@Composable
private fun PlayerBar(player: PlayerViewModel, onCast: () -> Unit) {
    val context = LocalContext.current
    val colors = MaterialTheme.colorScheme
    val on = player.castName.isNotEmpty()
    Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        IconButton(onClick = { player.expanded = false }) {
            Icon(painterResource(R.drawable.ic_close), stringResource(R.string.close), Modifier.size(32.dp), tint = colors.onSurface)
        }
        Text(
            player.castName, Modifier.weight(1f).padding(start = 16.dp, end = 4.dp), color = colors.onSurface,
            style = MaterialTheme.typography.labelLarge, textAlign = TextAlign.End, maxLines = 1, overflow = TextOverflow.Ellipsis,
        )
        IconButton(
            onClick = {
                if (systemPicksSpeaker && !on && context.devices.view.devices.isEmpty()) {
                    pickSpeaker(context, player::castTo) { Toast.makeText(context, R.string.cast_failed, Toast.LENGTH_SHORT).show() }
                } else {
                    onCast()
                }
            },
        ) {
            Icon(painterResource(if (on) R.drawable.ic_cast_on else R.drawable.ic_cast), stringResource(R.string.cast), tint = colors.onSurface)
        }
    }
}

/** Senderbild in seiner Blüte. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun Artwork(player: PlayerViewModel, frame: State<AudioFrame>, modifier: Modifier) {
    BoxWithConstraints(modifier, contentAlignment = Alignment.Center) {
        val side = minOf(maxWidth, maxHeight)
        SoundRing(frame, player.station?.id.orEmpty(), player.playing, artColor(player.station, player.clip?.image), Modifier.size(side).preferredFrameRate(60f))
        val art = Modifier.size(side * 0.47f).sharedArt().clip(CircleShape)
        val clip = player.clip
        val station = player.station
        if (player.failed) NoSignal(Modifier.size(side * 0.47f).clip(CircleShape).background(MaterialTheme.colorScheme.surfaceContainer))
        else if (clip != null) ClipArt(clip.image, art) else if (station != null) StationArt(station, art, circle = true)
        if (player.buffering) LoadingIndicator(Modifier.size(120.dp), color = MaterialTheme.colorScheme.primary)
    }
}

/** Laufende Sendung; sie wird neu geholt, sobald sie zu Ende ist. */
@Composable
private fun airing(station: Station?): Airing? {
    val owner = LocalLifecycleOwner.current
    val now by produceState<Airing?>(null, station?.id) {
        value = null
        if (station == null || !Programme.scheduled(station)) return@produceState
        owner.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (true) {
                val found = Programme.now(station)?.first
                value = found
                val left = (found?.end ?: 0) - System.currentTimeMillis()
                delay(left.coerceIn(60_000, 900_000))
            }
        }
    }
    return now
}

/** Links Sender und Lied, rechts das Herz; bei Folgen Titel und Podcast. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun Titles(player: PlayerViewModel, repository: Repository, onProgramme: () -> Unit) {
    val haptics = LocalHapticFeedback.current
    val colors = MaterialTheme.colorScheme
    val type = MaterialTheme.typography
    val station = player.station
    val clip = player.clip
    // Beim Drehen der Senderwahl nicht für jeden Sender anfragen.
    val show = airing(station.takeIf { clip == null && player.browsing == null })
    Row(Modifier.fillMaxWidth().padding(horizontal = SIDE), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            // Lange Namen werden kleiner, statt abgeschnitten zu werden.
            Text(
                clip?.title ?: station?.name ?: stringResource(R.string.now_on), color = colors.onSurface,
                style = if (clip != null) type.titleLargeEmphasized else type.headlineLargeEmphasized,
                fontWeight = FontWeight.Bold,
                autoSize = if (clip != null) null else TextAutoSize.StepBased(20.sp, type.headlineLargeEmphasized.fontSize),
                maxLines = if (clip != null) 2 else 1, overflow = TextOverflow.Ellipsis,
                modifier = Modifier.semantics { heading() },
            )
            val song = player.songTitle.orEmpty()
            val notice = when {
                clip != null -> null
                player.blocked -> stringResource(R.string.wifi_blocked)
                player.failed -> stringResource(R.string.error)
                else -> song.ifEmpty { null }
            }
            val programme = clip == null && station != null && Programme.available(station)
            Text(
                notice ?: if (clip != null) player.line else show?.title ?: station?.let { subtitle(it) }.orEmpty(),
                color = if (notice != null) colors.primary else colors.onSurfaceVariant,
                style = type.titleMedium, maxLines = 1,
                // Zu lange Zeilen laufen einmal durch.
                modifier = Modifier.clip(CircleShape).clickable(enabled = programme, onClick = onProgramme)
                    .padding(vertical = 6.dp).basicMarquee(iterations = 1).semantics { liveRegion = LiveRegionMode.Polite },
            )
        }
        if (clip == null && station != null) {
            val liked = station.id in repository.favorites
            ShapeButton(
                if (liked) R.drawable.ic_heart else R.drawable.ic_heart_outline, stringResource(R.string.favorite),
                Modifier.padding(start = 16.dp).size(60.dp).semantics { selected = liked },
                container = if (liked) colors.primary else colors.secondaryContainer,
                content = if (liked) colors.onPrimary else colors.onSecondaryContainer,
                shape = RoundedCornerShape(20.dp),
            ) {
                haptics.performHapticFeedback(if (liked) HapticFeedbackType.ToggleOff else HapticFeedbackType.ToggleOn)
                repository.toggleFavorite(station.id)
            }
        }
    }
}

/** Fortschritt einer Folge, zum Springen verschiebbar. */
@Composable
private fun ClipProgress(player: PlayerViewModel) {
    var position by remember { mutableLongStateOf(player.position) }
    var duration by remember { mutableLongStateOf(player.duration) }
    var dragged by remember { mutableStateOf<Float?>(null) }
    LaunchedEffect(player.clip?.id) {
        while (true) {
            position = player.position
            duration = player.duration
            delay(500)
        }
    }
    val shown = dragged?.let { (it * duration).toLong() } ?: position
    val label = stringResource(R.string.position)
    Column(Modifier.fillMaxWidth().padding(horizontal = SIDE).padding(top = 14.dp)) {
        TimeBar(
            value = if (duration > 0) shown.toFloat() / duration else 0f,
            onChange = { dragged = it },
            onDone = {
                dragged?.let { position = (it * duration).toLong(); player.seekTo(position) }
                dragged = null
            },
            bubble = clock(shown), enabled = duration > 0,
            modifier = Modifier.semantics { contentDescription = label },
        )
        Row(Modifier.fillMaxWidth().height(24.dp)) {
            val colors = MaterialTheme.colorScheme
            Text(clock(shown), color = colors.onSurfaceVariant, style = MaterialTheme.typography.labelLarge)
            Spacer(Modifier.weight(1f))
            Text(clock(duration), color = colors.onSurfaceVariant, style = MaterialTheme.typography.labelLarge)
        }
    }
}

/** So viele Sekunden lassen sich gerade zurückspulen, laufend nachgeführt. */
@Composable
private fun rewindable(player: PlayerViewModel): Int {
    var available by remember { mutableIntStateOf(player.available()) }
    LaunchedEffect(player) {
        while (true) {
            available = player.available()
            delay(500)
        }
    }
    return available
}

/** Zeitleiste des laufenden Senders, darunter der Abstand zu Live und die Dauer der Aufnahme. */
@Composable
private fun Timeline(player: PlayerViewModel) {
    LiveBar(rewindable(player), player.shift, player::shiftTo) {
        val since = player.recordingSince
        if (since > 0) {
            var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
            LaunchedEffect(since) {
                while (true) {
                    now = System.currentTimeMillis()
                    delay(500)
                }
            }
            val colors = MaterialTheme.colorScheme
            Icon(painterResource(R.drawable.ic_record), null, Modifier.size(14.dp), tint = colors.error)
            Text(clock(now - since), Modifier.padding(start = 6.dp), color = colors.onSurface, style = MaterialTheme.typography.labelLarge)
        }
    }
}

/** Rechts Live, nach links so weit zurück, wie zugehört wurde ([available] Sekunden). */
@Composable
internal fun LiveBar(available: Int, shift: Int, onShift: (Int) -> Unit, extra: @Composable () -> Unit = {}) {
    val colors = MaterialTheme.colorScheme
    // Sekunden hinter Live, solange der Finger zieht.
    var dragged by remember { mutableStateOf<Float?>(null) }
    val range = available.coerceAtLeast(1).toFloat()
    val behind = dragged ?: shift.toFloat()
    val live = behind < 3
    // Beim Ziehen spürt man, wann man wieder live ist.
    val haptics = LocalHapticFeedback.current
    LaunchedEffect(live) { if (live && dragged != null) haptics.performHapticFeedback(HapticFeedbackType.VirtualKey) }
    val label = stringResource(R.string.timeline)
    val state = if (live) stringResource(R.string.live) else stringResource(R.string.behind_live, clock(behind.toLong() * 1000))
    val done = {
        dragged?.let { onShift(it.roundToInt()) }
        dragged = null
    }
    val source = remember { MutableInteractionSource() }
    var width by remember { mutableIntStateOf(0) }
    // Live steht der Griff ganz am Rand der Leiste. Wer ihn knapp verfehlt oder auf «Live» trifft, zieht ihn trotzdem.
    val grab = Modifier.draggable(
        rememberDraggableState { delta ->
            if (width > 0) dragged = ((dragged ?: shift.toFloat()) - delta * range / width).coerceIn(0f, range)
        },
        Orientation.Horizontal, enabled = available >= 5, interactionSource = source, onDragStopped = { done() },
    )
    Column(Modifier.fillMaxWidth().padding(top = 14.dp)) {
        Row(grab.padding(horizontal = SIDE), verticalAlignment = Alignment.CenterVertically) {
            TimeBar(
                value = (range - behind) / range,
                onChange = { dragged = range * (1f - it) },
                onDone = done,
                bubble = if (live) stringResource(R.string.live) else "−" + clock(behind.toLong() * 1000),
                enabled = available >= 5,
                modifier = Modifier.weight(1f).onSizeChanged { width = it.width }.semantics {
                    contentDescription = label
                    stateDescription = state
                },
                source = source,
            )
            Text(
                stringResource(R.string.live), style = MaterialTheme.typography.labelLarge,
                color = if (live) colors.onPrimary else colors.onSecondaryContainer,
                modifier = Modifier.padding(start = 8.dp).clip(CircleShape).background(if (live) colors.primary else colors.secondaryContainer)
                    .clickable(enabled = !live) { onShift(0) }.padding(horizontal = 14.dp, vertical = 7.dp),
            )
        }
        Row(Modifier.fillMaxWidth().padding(horizontal = SIDE).height(24.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(
                if (live) "" else state,
                Modifier.weight(1f), color = colors.onSurfaceVariant, style = MaterialTheme.typography.labelLarge, maxLines = 1,
            )
            extra()
        }
    }
}

/** Eine grosse Fläche zum Starten und Anhalten, daneben Zurück- und Vorspulen für kleine Schritte. */
@Composable
private fun Transport(player: PlayerViewModel) {
    val haptics = LocalHapticFeedback.current
    val colors = MaterialTheme.colorScheme
    val active = player.playing || player.buffering
    // Läuft der Sender, werden die runden Enden zum abgerundeten Rechteck.
    val corner by animateDpAsState(
        if (active) 30.dp else 46.dp, spring(Spring.DampingRatioMediumBouncy, Spring.StiffnessMedium), label = "play",
    )
    Row(Modifier.fillMaxWidth().padding(horizontal = SIDE).padding(bottom = 14.dp).height(92.dp), horizontalArrangement = Arrangement.spacedBy(GAP)) {
        val side = Modifier.width(80.dp).fillMaxHeight()
        val episode = player.clip != null
        val available = rewindable(player)
        ShapeButton(
            R.drawable.ic_rewind, stringResource(R.string.rewind), side, iconSize = 32,
            enabled = episode || available >= 5 && player.shift < available, shape = groupShape(0, 3),
        ) { player.skip(-1) }
        ShapeButton(
            if (active) R.drawable.ic_pause else R.drawable.ic_play, stringResource(if (active) R.string.pause else R.string.play),
            Modifier.weight(1f).fillMaxHeight(),
            container = colors.primary, content = colors.onPrimary, iconSize = 48, shape = RoundedCornerShape(corner.coerceAtLeast(0.dp)),
        ) { haptics.performHapticFeedback(HapticFeedbackType.VirtualKey); player.toggle() }
        ShapeButton(
            R.drawable.ic_forward, stringResource(R.string.forward), side, iconSize = 32,
            enabled = episode || player.shift > 0, shape = groupShape(2, 3),
        ) { player.skip(1) }
    }
}

/** Verbundene Reihe der kleinen Knöpfe. */
@Composable
private fun Extras(player: PlayerViewModel, repository: Repository, onSleep: () -> Unit, onMore: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    Row(
        Modifier.fillMaxWidth().padding(horizontal = SIDE).padding(top = 2.dp, bottom = GAP).height(52.dp),
        horizontalArrangement = Arrangement.spacedBy(GAP),
    ) {
        val part = Modifier.weight(1f).fillMaxHeight()
        val radio = player.clip == null
        // Folgen lassen sich laden, Aufnahmen liegen schon auf dem Gerät.
        val entry = if (radio) null else repository.started.firstOrNull { CLIP + it.url == player.clip?.id }
        val context = LocalContext.current
        // Der Knopf erscheint nur, wenn der Podcast etwas geschrieben hat.
        val details by produceState<Episode?>(null, entry?.url) {
            value = null
            if (entry != null) value = Programme.details(entry.url, entry.title, entry.showId, !(context.settings.wifiOnly && context.metered))
        }
        val notes = details?.notes.orEmpty()
        // Nur auf Wunsch, und nur solange der Ton aus diesem Handy kommt.
        val video = details?.video.orEmpty().takeIf { context.settings.videos && player.castName.isEmpty() }.orEmpty()
        var watching by rememberSaveable { mutableStateOf(false) }
        if (watching && entry != null && video.isNotEmpty()) VideoScreen(player, video, entry.title) { watching = false }
        var reading by rememberSaveable { mutableStateOf(false) }
        if (reading && entry != null && notes.isNotBlank()) NotesSheet(entry.title, 0, notes) { reading = false }
        val count = (if (radio || entry != null) 3 else 2) + (if (notes.isNotBlank()) 1 else 0) + if (video.isNotEmpty()) 1 else 0
        if (radio) {
            val recording = player.recordingSince > 0
            ShapeButton(
                if (recording) R.drawable.ic_stop else R.drawable.ic_record, stringResource(if (recording) R.string.record_stop else R.string.record),
                part, container = if (recording) colors.errorContainer else colors.secondaryContainer,
                content = if (recording) colors.onErrorContainer else colors.onSecondaryContainer,
                iconSize = 24, enabled = recording || player.playing, shape = groupShape(0, count),
            ) { player.toggleRecording() }
        }
        if (entry != null) {
            Box(part.clip(groupShape(0, count)).background(colors.secondaryContainer), contentAlignment = Alignment.Center) {
                val downloads = LocalContext.current.downloads
                DownloadButton(entry.url, entry.url, colors.onSecondaryContainer, Modifier.fillMaxSize()) { downloads.start(entry.url, entry) }
            }
        }
        if (video.isNotEmpty()) ShapeButton(R.drawable.ic_video, stringResource(R.string.video), part, iconSize = 24, shape = groupShape(1, count)) {
            if (context.settings.wifiOnly && context.metered) Toast.makeText(context, R.string.wifi_blocked, Toast.LENGTH_SHORT).show() else watching = true
        }
        if (notes.isNotBlank()) ShapeButton(R.drawable.ic_info, stringResource(R.string.shownotes), part, iconSize = 24, shape = groupShape(1, count)) { reading = true }
        val asleep = player.sleepMinutes > 0
        ShapeButton(
            R.drawable.ic_moon, stringResource(R.string.sleep), part.semantics { selected = asleep },
            container = if (asleep) colors.primary else colors.secondaryContainer,
            content = if (asleep) colors.onPrimary else colors.onSecondaryContainer,
            iconSize = 24, enabled = asleep || player.playing, shape = groupShape(count - 2, count), onClick = onSleep,
        )
        ShapeButton(R.drawable.ic_more, stringResource(R.string.more), part, iconSize = 24, shape = groupShape(count - 1, count), onClick = onMore)
    }
}

/** Form eines Knopfs in einer Gruppe: aussen rund, zu den Nachbarn hin kantig. */
private fun groupShape(index: Int, count: Int): RoundedCornerShape {
    val start = if (index == 0) 26.dp else 8.dp
    val end = if (index == count - 1) 26.dp else 8.dp
    return RoundedCornerShape(start, end, end, start)
}

/** Bei Folgen statt der Senderwahl: weitere Folgen desselben Podcasts, sonst angefangene. */
@Composable
private fun MoreEpisodes(player: PlayerViewModel, repository: Repository) {
    val colors = MaterialTheme.colorScheme
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val playing = player.clip?.id
    val entry = repository.started.firstOrNull { CLIP + it.url == playing }
    val show = entry?.showId.orEmpty()
    // null: lädt noch.
    val found by produceState<List<Episode>?>(null, show) {
        value = null
        value = if (show.isEmpty()) emptyList() else Programme.episodes(Show(show, entry?.show.orEmpty(), "", "")).orEmpty()
    }
    val list = found?.ifEmpty {
        repository.started.map { Episode(it.url, it.title, it.show, 0, it.duration, it.url, "", it.image) }
    }
    val state = rememberLazyListState()
    LaunchedEffect(list == null, show) {
        val index = list.orEmpty().indexOfFirst { CLIP + it.url == playing }
        if (index > 0) state.scrollToItem(index)
    }
    var opening by remember { mutableStateOf(false) }
    // Mit dem Griff gleich hoch wie die Senderwahl, damit beim Wechsel nichts springt.
    Column(Modifier.fillMaxWidth().height(148.dp)) {
        Text(
            stringResource(R.string.more_episodes), Modifier.padding(start = SIDE, bottom = 8.dp).semantics { heading() },
            color = colors.onSurface, style = MaterialTheme.typography.titleSmall,
        )
        LazyRow(Modifier.testTag("episodes"), state, contentPadding = PaddingValues(horizontal = SIDE), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            val card = Modifier.width(224.dp).height(98.dp).clip(RoundedCornerShape(24.dp))
            if (list == null) items(3) { Box(card.background(colors.surfaceContainerHigh)) }
            items(list.orEmpty(), key = { it.id }) { e ->
                val active = CLIP + e.url == playing
                Column(
                    card.background(if (active) colors.primary else colors.surfaceContainerHigh)
                        .clickable(enabled = !active && !opening) {
                            opening = true
                            scope.launch {
                                val address = context.downloads.address(e)
                                opening = false
                                if (address == null) Toast.makeText(context, R.string.load_failed, Toast.LENGTH_SHORT).show()
                                else player.playClip(address, e.title, e.show, e.image.ifEmpty { entry?.image.orEmpty() }, e.duration, show)
                            }
                        }
                        .semantics { selected = active }.padding(horizontal = 16.dp, vertical = 12.dp),
                    verticalArrangement = Arrangement.Center,
                ) {
                    val date = if (e.time > 0) DateUtils.getRelativeTimeSpanString(e.time, System.currentTimeMillis(), DateUtils.DAY_IN_MILLIS).toString() else e.show
                    val length = if (e.duration > 0) stringResource(R.string.minutes, ((e.duration + 30_000) / 60_000).toInt().coerceAtLeast(1)) else ""
                    Text(
                        listOf(date, length).filter { it.isNotEmpty() }.joinToString(" · "), maxLines = 1, overflow = TextOverflow.Ellipsis,
                        color = if (active) colors.onPrimary else colors.onSurfaceVariant, style = MaterialTheme.typography.labelMedium,
                    )
                    Text(
                        e.title, Modifier.padding(top = 2.dp), color = if (active) colors.onPrimary else colors.onSurface,
                        style = MaterialTheme.typography.titleSmall, maxLines = 2, overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
    }
}

/** Reihe mit Griff: nach unten wischen räumt sie weg, hochwischen oder antippen holt sie zurück. [folded] merkt es sich. */
@Composable
private fun Foldable(folded: KMutableProperty0<Boolean>, @StringRes show: Int, @StringRes hide: Int, content: @Composable () -> Unit) {
    val colors = MaterialTheme.colorScheme
    val haptics = LocalHapticFeedback.current
    val scope = rememberCoroutineScope()
    // 0 offen, 1 weggeräumt; folgt dem Finger.
    val fold = remember { Animatable(if (folded.get()) 1f else 0f) }
    var full by remember { mutableIntStateOf(1) }
    val visible by remember { derivedStateOf { fold.value < 1f } }
    suspend fun settle() = fold.animateTo(if (folded.get()) 1f else 0f, spring(stiffness = Spring.StiffnessMediumLow))
    LaunchedEffect(folded.get()) { settle() }
    fun choose(away: Boolean) {
        if (folded.get() != away) haptics.performHapticFeedback(HapticFeedbackType.VirtualKey)
        folded.set(away)
        scope.launch { settle() }
    }
    val label = stringResource(if (folded.get()) show else hide)
    Column(
        Modifier.fillMaxWidth().pointerInput(Unit) {
            detectVerticalDragGestures(
                // Ein Viertel des Wegs genügt.
                onDragEnd = { choose(fold.value > if (folded.get()) 0.75f else 0.25f) },
                onDragCancel = { choose(folded.get()) },
            ) { change, delta ->
                change.consume()
                scope.launch { fold.snapTo((fold.value + delta / full).coerceIn(0f, 1f)) }
            }
        },
    ) {
        Box(
            Modifier.fillMaxWidth().height(28.dp).testTag("fold")
                .clickable(remember { MutableInteractionSource() }, null, onClickLabel = label, role = Role.Button) { choose(!folded.get()) }
                .semantics { contentDescription = label },
            contentAlignment = Alignment.Center,
        ) { Box(Modifier.size(36.dp, 4.dp).clip(CircleShape).background(colors.onSurfaceVariant.copy(alpha = 0.6f))) }
        if (visible) Box(
            Modifier.clipToBounds().layout { measurable, constraints ->
                val placeable = measurable.measure(constraints)
                full = placeable.height.coerceAtLeast(1)
                layout(placeable.width, (placeable.height * (1f - fold.value)).roundToInt()) { placeable.place(0, 0) }
            }.graphicsLayer { alpha = 1f - fold.value },
        ) { content() }
    }
}

/** Reiht [guest] gleich hinter den Favoriten ein; deren Reihenfolge gehört dem Nutzer. */
fun withGuest(stations: List<Station>, guest: Station?, favorites: Int): List<Station> {
    if (guest == null) return stations
    val at = favorites.coerceAtMost(stations.size)
    return stations.take(at) + guest + stations.drop(at)
}

/** Drehskala: Unter dem Finger wechselt der Sender sofort und tickt spürbar, beim Loslassen spielt er. */
@Composable
private fun Dial(stations: List<Station>, player: PlayerViewModel) {
    val haptics = LocalHapticFeedback.current
    val start = remember(stations) { stations.indexOfFirst { it.id == player.station?.id }.coerceAtLeast(0) }
    val state = rememberLazyListState(start)
    var dragged by remember(state) { mutableStateOf(false) }
    // Bleibt nach dem Loslassen gesetzt, bis der Sender feststeht.
    var turning by remember(stations) { mutableStateOf(false) }
    val itemWidth = 108.dp
    val centre by remember(state) {
        derivedStateOf {
            val info = state.layoutInfo
            val middle = (info.viewportStartOffset + info.viewportEndOffset) / 2
            info.visibleItemsInfo.minByOrNull { kotlin.math.abs(it.offset + it.size / 2 - middle) }?.index ?: -1
        }
    }
    LaunchedEffect(stations, state) {
        // Direkt an der Geste: Ein schneller Wisch beginnt und endet zwischen zwei Bildern.
        state.interactionSource.interactions.collect { interaction ->
            when (interaction) {
                is DragInteraction.Start -> {
                    dragged = true
                    turning = true
                }
                is DragInteraction.Stop, is DragInteraction.Cancel -> dragged = false
            }
        }
    }
    LaunchedEffect(stations) {
        snapshotFlow { centre.takeIf { turning } }.filterNotNull().collect { index ->
            val target = stations.getOrNull(index) ?: return@collect
            if (target.id != player.station?.id) {
                // Kräftiger Klick; der feine "Segment-Tick" ist auf manchen Geräten kaum zu spüren.
                haptics.performHapticFeedback(HapticFeedbackType.VirtualKey)
                player.browsing = target
            }
        }
    }
    LaunchedEffect(stations) {
        snapshotFlow { Triple(turning, dragged, centre) }.collectLatest { (turned, held, index) ->
            if (!turned || held) return@collectLatest
            // Spielt, sobald die Mitte kurz steht; wandert sie doch weiter, beginnt es von vorn.
            delay(110)
            stations.getOrNull(index)?.takeIf { player.browsing != null }?.let { player.settle(it, stations) }
            // Nach schnellem Wischen kann die Skala zwischen zwei Sendern stehen bleiben: genau einmitten.
            snapshotFlow { state.isScrollInProgress }.first { !it }
            if (index >= 0) state.animateScrollToItem(index)
            turning = false
        }
    }
    DisposableEffect(player) { onDispose { player.browsing = null } }
    // Wechselt der Sender anderswo (Knöpfe, Benachrichtigung), dreht die Skala mit.
    LaunchedEffect(player.station?.id, stations, turning) {
        val index = stations.indexOfFirst { it.id == player.station?.id }
        if (index >= 0 && !turning) state.animateScrollToItem(index)
    }
    BoxWithConstraints {
        LazyRow(
            modifier = Modifier.testTag("dial"),
            state = state,
            flingBehavior = rememberSnapFlingBehavior(state),
            contentPadding = PaddingValues(horizontal = (maxWidth - itemWidth) / 2),
        ) {
            items(stations, key = { it.id }) { s ->
                DialItem(s, player.clip == null && s.id == player.station?.id, Modifier.width(itemWidth)) {
                    player.play(s, stations)
                }
            }
        }
    }
}

/** Der laufende Sender wächst federnd und bekommt Leuchtring und Namensschild. */
@Composable
private fun DialItem(
    station: Station,
    active: Boolean,
    modifier: Modifier,
    onClick: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    val scale by animateFloatAsState(
        if (active) 1.3f else 0.92f, spring(Spring.DampingRatioMediumBouncy, Spring.StiffnessMedium), label = "scale",
    )
    val ring by animateColorAsState(if (active) colors.primary else Color.Transparent, label = "ring")
    Column(
        modifier.clickable(onClick = onClick).semantics { selected = active }.padding(top = 4.dp, bottom = 20.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        val shape = if (active) CircleShape else RoundedCornerShape(20.dp)
        Box(
            Modifier
                .padding(top = 12.dp, bottom = 22.dp)
                .size(68.dp)
                .preferredFrameRate(60f)
                .graphicsLayer {
                    scaleX = scale
                    scaleY = scale
                }
                .border(3.dp, ring, shape),
            contentAlignment = Alignment.BottomCenter,
        ) {
            StationArt(station, Modifier.size(68.dp).padding(5.dp).clip(shape), circle = active)
        }
        Text(
            shortName(station), maxLines = 1, overflow = TextOverflow.Ellipsis,
            style = MaterialTheme.typography.labelMedium,
            fontWeight = if (active) FontWeight.Bold else FontWeight.Normal,
            color = if (active) colors.onPrimary else MaterialTheme.colorScheme.onSurface,
            modifier = Modifier
                .clip(CircleShape)
                .background(if (active) colors.primary else Color.Transparent)
                .padding(horizontal = 10.dp, vertical = 3.dp),
        )
    }
}
