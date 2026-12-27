package ch.swissecho.ui

import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.consumeWindowInsets
import ch.swissecho.visuals.artColor
import kotlinx.coroutines.flow.filterNotNull
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.foundation.interaction.DragInteraction
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.TextButton
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.animation.AnimatedVisibility
import android.content.Context
import android.os.Build
import androidx.activity.compose.PredictiveBackHandler
import androidx.annotation.DrawableRes
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.SharedTransitionLayout
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.SeekableTransitionState
import androidx.compose.animation.core.rememberTransition
import androidx.compose.animation.scaleOut
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.graphics.graphicsLayer
import kotlinx.coroutines.launch
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialExpressiveTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.MotionScheme
import androidx.compose.material3.NavigationRail
import androidx.compose.material3.NavigationRailItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.preferredFrameRate
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalViewConfiguration
import androidx.compose.ui.platform.ViewConfiguration
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import ch.swissecho.PlayerViewModel
import ch.swissecho.R
import ch.swissecho.Repository
import ch.swissecho.Settings
import ch.swissecho.devices
import ch.swissecho.repository
import ch.swissecho.settings
import ch.swissecho.visuals.AudioFrame
import ch.swissecho.visuals.Backdrop
import ch.swissecho.visuals.Scene
import ch.swissecho.visuals.SwissMap
import ch.swissecho.visuals.rememberAudioFrame

private class Tab(@DrawableRes val icon: Int, val label: Int)

private val TABS = listOf(
    Tab(R.drawable.ic_home, R.string.home),
    Tab(R.drawable.ic_search, R.string.discover),
    Tab(R.drawable.ic_mic, R.string.podcasts_tab),
    Tab(R.drawable.ic_map, R.string.map),
    Tab(R.drawable.ic_heart, R.string.favorites),
)

/** Die Einstellungen stehen nicht in der Leiste; das Zahnrad auf der Startseite öffnet sie. */
private const val SETTINGS = 5
private const val PODCASTS = 2
private const val MAP = 3

/** Hintergrund je Seite, in der Reihenfolge der Leiste. */
private val SCENES = listOf(Scene.HOME, Scene.SEARCH, Scene.PODCASTS, Scene.MAP, Scene.FAVORITES, Scene.SETTINGS)

/** Die SwissEcho-Farben für Geräte vor Android 12, die keine Systemfarben kennen. */
private val FALLBACK_LIGHT = lightColorScheme(
    primary = Color(0xFF006B54),
    primaryContainer = Color(0xFF7FF8D3),
    onPrimaryContainer = Color(0xFF002018),
    secondaryContainer = Color(0xFFDCE1FF),
    tertiary = Color(0xFF9C2B55),
    background = Color(0xFFF8F9FF),
    surface = Color(0xFFF8F9FF),
    surfaceContainer = Color(0xFFECEEF8),
)
private val FALLBACK_DARK = darkColorScheme(
    primary = Color(0xFF5CF2C4),
    onPrimary = Color(0xFF00382A),
    primaryContainer = Color(0xFF00513E),
    secondaryContainer = Color(0xFF2E3D6B),
    tertiary = Color(0xFFFF8FB1),
    background = Color(0xFF04050F),
    surface = Color(0xFF0B0E1F),
    surfaceContainer = Color(0xFF141830),
)

/** Die Farben des Systems, wo es welche gibt. */
internal fun systemColors(context: Context, dark: Boolean): ColorScheme = when {
    Build.VERSION.SDK_INT >= 31 -> if (dark) dynamicDarkColorScheme(context) else dynamicLightColorScheme(context)
    else -> if (dark) FALLBACK_DARK else FALLBACK_LIGHT
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun SwissEchoApp(player: PlayerViewModel) {
    val context = LocalContext.current
    val settings = context.settings
    val repository = context.repository
    val dark = isSystemInDarkTheme()
    val colors = systemColors(context, dark)
    MaterialExpressiveTheme(colorScheme = colors, motionScheme = MotionScheme.expressive()) {
        val frame = rememberAudioFrame(player.playing)
        var tab by rememberSaveable { mutableIntStateOf(0) }
        LaunchedEffect(player.inboxWanted) {
            if (!player.inboxWanted) return@LaunchedEffect
            player.expanded = false
            tab = PODCASTS
        }
        val holder = rememberSaveableStateHolder()
        val scope = rememberCoroutineScope()
        // Lässt sich mit dem Finger führen: Herunterziehen und Zurück-Geste zeigen das Schliessen vorab.
        val sheet = remember { SeekableTransitionState(player.expanded) }
        LaunchedEffect(player.expanded) { sheet.animateTo(player.expanded) }
        val transition = rememberTransition(sheet, label = "player")
        BackPreview(sheet, settings.onboarded && player.expanded, false) { player.expanded = false }
        // Beim ersten Start richtet man die App erst ein; das genügt für den Anfang.
        val known = remember { settings.onboarded }
        val scene = when {
            !settings.onboarded -> Scene.SETUP
            sheet.targetState -> Scene.PLAYER
            else -> SCENES[tab]
        }
        CompositionLocalProvider(LocalContentColor provides colors.onSurface) {
            Box(Modifier.fillMaxSize().background(colors.surface)) {
                // Die Animation läuft mit 60 Bildern; mehr soll die Anzeige dafür nicht leisten müssen.
                Backdrop(scene, artColor(player.station, player.clip?.image) ?: colors.primary, frame, Modifier.preferredFrameRate(60f))
                if (!settings.onboarded) {
                    Onboarding(repository, settings)
                    return@Box
                }
                // Die Ebene zeichnet im Takt der Musik mit; ohne Vorgabe hielte sie die Anzeige auf 120 Hz.
                SharedTransitionLayout(Modifier.preferredFrameRate(60f)) {
                    transition.AnimatedContent(
                        transitionSpec = {
                            if (targetState) {
                                (slideInVertically { it / 3 } + fadeIn()) togetherWith (fadeOut() + scaleOut(targetScale = 0.94f))
                            } else {
                                (fadeIn() + scaleIn(initialScale = 0.94f)) togetherWith
                                    (slideOutVertically { it / 3 } + scaleOut(targetScale = 0.86f) + fadeOut())
                            }
                        },
                    ) { expanded ->
                        CompositionLocalProvider(LocalFlight provides remember(this) { Flight(this@SharedTransitionLayout, this) }) {
                            holder.SaveableStateProvider(expanded) {
                                if (expanded) {
                                    PlayerScreen(
                                        player, repository, settings, frame,
                                        onDrag = { scope.launch { sheet.seekTo(it, targetState = false) } },
                                        onRelease = { close ->
                                            if (close) player.expanded = false else scope.launch { sheet.animateTo(true) }
                                        },
                                        modifier = Modifier.fillMaxSize(),
                                    )
                                } else {
                                    Tabs(player, repository, settings, frame, tab) { tab = it }
                                }
                            }
                        }
                    }
                }
                AnimatedVisibility(
                    player.alarming, Modifier.align(Alignment.TopCenter),
                    enter = slideInVertically { -it } + fadeIn(), exit = slideOutVertically { -it } + fadeOut(),
                ) { AlarmBanner(player) }
                val devices = context.devices
                devices.invitation?.let { ConnectSheet(it) { devices.invitation = null } }
                if (known) Pairing(settings, !player.alarming)
                VideoScreen(player)
            }
        }
    }
}

/** Schlägt ein einziges Mal vor, den Computer zu verbinden: beim zweiten Start, wenn noch keiner verbunden ist. */
@Composable
private fun Pairing(settings: Settings, free: Boolean) {
    val devices = LocalContext.current.devices
    var asking by rememberSaveable { mutableStateOf(false) }
    var connecting by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(free) {
        if (!free || settings.pairingOffered) return@LaunchedEffect
        settings.pairingOffered = true
        // Wer über den Link vom Computer kam, ist schon dabei.
        asking = !devices.paired && devices.invitation == null
    }
    if (asking) AlertDialog(
        onDismissRequest = { asking = false },
        icon = { Icon(painterResource(R.drawable.ic_devices), null) },
        title = { Text(stringResource(R.string.pair_title)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Text(stringResource(R.string.pair_text))
                Text(stringResource(R.string.pair_hint), style = MaterialTheme.typography.bodySmall)
            }
        },
        confirmButton = { TextButton({ asking = false; connecting = true }) { Text(stringResource(R.string.connect_go)) } },
        dismissButton = { TextButton({ asking = false }) { Text(stringResource(R.string.pair_no)) } },
    )
    if (connecting) ConnectSheet("") { connecting = false }
}

/** Während der Wecker läutet: Schlummern oder aus, beides gross genug für verschlafene Finger. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun AlarmBanner(player: PlayerViewModel) {
    val colors = MaterialTheme.colorScheme
    Surface(
        Modifier.statusBarsPadding().padding(12.dp).fillMaxWidth(), shape = RoundedCornerShape(36.dp),
        color = colors.primaryContainer, contentColor = colors.onPrimaryContainer, shadowElevation = 8.dp,
    ) {
        Column(Modifier.padding(20.dp)) {
            Text(stringResource(R.string.alarm_rings), style = MaterialTheme.typography.titleLargeEmphasized)
            Row(Modifier.padding(top = 16.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Button(player::snooze, Modifier.weight(1f).height(64.dp)) {
                    Icon(painterResource(R.drawable.ic_moon), null, Modifier.padding(end = 8.dp))
                    Text(stringResource(R.string.snooze), maxLines = 1)
                }
                FilledTonalButton(player::stopAlarm, Modifier.weight(1f).height(64.dp)) { Text(stringResource(R.string.alarm_stop), maxLines = 1) }
            }
        }
    }
}

/** Startseite und Listen; auf breiten Anzeigen mit Leiste links statt unten. */
@Composable
private fun Tabs(
    player: PlayerViewModel,
    repository: Repository,
    settings: Settings,
    frame: State<AudioFrame>,
    tab: Int,
    onTab: (Int) -> Unit,
) {
    var genre by rememberSaveable { mutableStateOf<String?>(null) }
    // Zählt hoch, wenn die Startseite ein Genre öffnet: Die Suche beginnt dann leer.
    var visit by rememberSaveable { mutableIntStateOf(0) }
    // Wahr, bis die eben angetippte Suche die Tastatur geöffnet hat.
    var typing by remember { mutableStateOf(false) }
    val pager = rememberPagerState(tab.coerceIn(TABS.indices)) { TABS.size }
    // Wahr, solange der Finger die Seite bestimmt und nicht die Leiste.
    var swiping by remember { mutableStateOf(false) }
    fun open(i: Int) {
        swiping = false
        typing = i == 1
        onTab(i)
    }
    val focus = LocalFocusManager.current
    LaunchedEffect(tab) {
        // Die Tastatur gehört zur Suche und bleibt nicht auf der nächsten Seite stehen.
        if (tab != 1) focus.clearFocus()
        if (tab in TABS.indices && pager.targetPage != tab) pager.animateScrollToPage(tab)
    }
    LaunchedEffect(pager) {
        pager.interactionSource.interactions.collect { if (it is DragInteraction.Start) swiping = true }
    }
    val choose by rememberUpdatedState(onTab)
    LaunchedEffect(pager) {
        snapshotFlow { pager.targetPage.takeIf { swiping } }.filterNotNull().collect { choose(it) }
    }
    val holder = rememberSaveableStateHolder()
    var back by remember { mutableFloatStateOf(0f) }
    PredictiveBackHandler(tab != 0 && tab != SETTINGS) { events ->
        try {
            events.collect { back = it.progress }
            onTab(0)
        } finally {
            back = 0f
        }
    }
    val shrink by animateFloatAsState(back, label = "back")
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val wide = maxWidth >= 600.dp
        Row {
            if (wide) {
                NavigationRail(
                    containerColor = MaterialTheme.colorScheme.surfaceContainer,
                    modifier = Modifier.verticalScroll(rememberScrollState()),
                ) {
                    TABS.forEachIndexed { i, item ->
                        NavigationRailItem(
                            selected = tab == i,
                            onClick = { open(i) },
                            icon = { Icon(painterResource(item.icon), null) },
                            label = { Text(stringResource(item.label)) },
                        )
                    }
                }
            }
            Scaffold(
                containerColor = Color.Transparent,
                contentColor = MaterialTheme.colorScheme.onSurface,
                bottomBar = {
                    Column(
                        Modifier.fillMaxWidth().navigationBarsPadding().padding(bottom = 10.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        // Auf jeder Seite am selben Ort.
                        NowBar(player)
                        if (!wide) FloatingBar(tab, ::open)
                    }
                },
            ) { padding ->
                // Der Inhalt läuft unter der schwebenden Leiste durch.
                val bottom = padding.calculateBottomPadding() + 12.dp
                val modifier = Modifier.fillMaxSize().padding(top = padding.calculateTopPadding())
                val page: @Composable (Int) -> Unit = { shown ->
                    holder.SaveableStateProvider(if (shown == 1) "search$visit" else "$shown") {
                        when (shown) {
                            0 -> HomeScreen(player, repository, settings, { genre = it; visit++; swiping = false; onTab(1) }, { onTab(SETTINGS) }, bottom, modifier)
                            1 -> DiscoverScreen(player, repository, settings, frame, genre, { genre = it }, typing, { typing = false }, bottom, modifier)
                            PODCASTS -> PodcastsScreen(player, repository, bottom, modifier)
                            MAP -> SwissMap(
                                repository.all, player.station?.id, frame,
                                onPick = { player.play(it) },
                                search = { repository.search(it, null, null, null) },
                                modifier = modifier.padding(bottom = bottom).consumeWindowInsets(PaddingValues(bottom = bottom)).imePadding(),
                            )
                            4 -> FavoritesScreen(player, repository, bottom, modifier)
                            else -> SettingsScreen(player, repository, settings, { onTab(0) }, bottom, modifier)
                        }
                    }
                }
                // Die Einstellungen liegen über der Startseite; die Zurück-Geste schiebt sie weg.
                BackPages(
                    tab == SETTINGS, false, { if (it) 1 else 0 }, { onTab(0) },
                    modifier = Modifier.graphicsLayer {
                        scaleX = 1f - 0.1f * shrink
                        scaleY = scaleX
                        alpha = 1f - 0.3f * shrink
                    },
                    enter = fadeIn(tween(TURN)) + scaleIn(tween(TURN), initialScale = 0.94f),
                ) { shown ->
                    val touch = LocalViewConfiguration.current
                    // Auf der Karte wischt man oft nur ein wenig oder setzt den zweiten Finger später auf; das ist noch kein Seitenwechsel.
                    val firm = remember(touch) { FirmTouch(touch) }
                    if (shown) page(SETTINGS) else CompositionLocalProvider(LocalViewConfiguration provides if (pager.settledPage == MAP) firm else touch) {
                        HorizontalPager(pager, Modifier.fillMaxSize().testTag("tabs")) {
                            CompositionLocalProvider(LocalViewConfiguration provides touch) { page(it) }
                        }
                    }
                }
            }
        }
    }
}

/** Verlangt einen deutlich längeren Weg, bevor ein Wischen beginnt. */
private class FirmTouch(usual: ViewConfiguration) : ViewConfiguration by usual {
    override val touchSlop = usual.touchSlop * 4
}

/** Schwebende Leiste: Der gewählte Eintrag dehnt sich federnd zum Schild mit Namen. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun FloatingBar(tab: Int, onTab: (Int) -> Unit) {
    val colors = MaterialTheme.colorScheme
    val spatial = MaterialTheme.motionScheme.fastSpatialSpec<IntSize>()
    Surface(shape = CircleShape, color = colors.surfaceContainerHigh, shadowElevation = 8.dp) {
        Row(
            Modifier.selectableGroup().padding(8.dp),
            horizontalArrangement = Arrangement.spacedBy(4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            TABS.forEachIndexed { i, item ->
                val chosen = tab == i
                val label = stringResource(item.label)
                val background by animateColorAsState(if (chosen) colors.primary else Color.Transparent, label = "tab")
                val content = if (chosen) colors.onPrimary else colors.onSurfaceVariant
                Row(
                    Modifier.clip(CircleShape).drawBehind { drawRect(background) }
                        .selectable(chosen, role = Role.Tab) { onTab(i) }
                        .semantics { if (!chosen) contentDescription = label }
                        .height(52.dp).padding(horizontal = 15.dp).animateContentSize(spatial),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(painterResource(item.icon), null, tint = content)
                    if (chosen) {
                        Text(label, Modifier.padding(start = 8.dp), color = content, maxLines = 1, style = MaterialTheme.typography.labelLargeEmphasized)
                    }
                }
            }
        }
    }
}
