package ch.swissecho.ui

import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.ui.unit.sp
import androidx.compose.foundation.text.TextAutoSize
import java.util.Locale
import android.Manifest
import android.text.format.DateUtils
import android.widget.Toast
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialShapes
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.carousel.HorizontalMultiBrowseCarousel
import androidx.compose.material3.carousel.rememberCarouselState
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.material3.pulltorefresh.PullToRefreshDefaults
import androidx.compose.material3.pulltorefresh.rememberPullToRefreshState
import androidx.compose.material3.toShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import ch.swissecho.Airing
import ch.swissecho.CANTONS
import ch.swissecho.Charts
import ch.swissecho.Episode
import ch.swissecho.PlayerViewModel
import ch.swissecho.Podcasts
import ch.swissecho.Programme
import ch.swissecho.R
import ch.swissecho.Repository
import ch.swissecho.Settings
import ch.swissecho.Show
import ch.swissecho.Started
import ch.swissecho.downloads
import ch.swissecho.learning
import ch.swissecho.metered
import ch.swissecho.moment
import ch.swissecho.near
import ch.swissecho.playback.CLIP
import ch.swissecho.visuals.GenreSign
import ch.swissecho.visuals.StationArt
import ch.swissecho.visuals.mix
import ch.swissecho.whereabouts
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import uniffi.swissecho.Kind
import uniffi.swissecho.Moment
import uniffi.swissecho.Station

@Composable
fun Heading(text: String, modifier: Modifier = Modifier) {
    Text(
        text, modifier.padding(start = 20.dp, end = 20.dp, top = 20.dp, bottom = 10.dp).semantics { heading() },
        style = MaterialTheme.typography.titleLarge, color = MaterialTheme.colorScheme.onSurface,
    )
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun HomeScreen(
    player: PlayerViewModel,
    repository: Repository,
    settings: Settings,
    onGenre: (String) -> Unit,
    onSettings: () -> Unit,
    bottom: Dp,
    modifier: Modifier,
) {
    val popular = repository.popular()
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var refreshing by remember { mutableStateOf(false) }
    val owner = LocalLifecycleOwner.current
    // Vorschläge ordnen sich nur beim Öffnen der App neu, nie unter dem Finger.
    var opened by remember { mutableStateOf(moment()) }
    LaunchedEffect(owner) {
        owner.repeatOnLifecycle(Lifecycle.State.STARTED) { opened = moment() }
    }
    LaunchedEffect(owner) {
        // Beim Öffnen der App und danach stündlich, solange sie sichtbar ist.
        owner.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (true) {
                if (System.currentTimeMillis() - repository.popularTime > Charts.HOUR) Charts.refresh(repository)
                delay(Charts.HOUR / 6)
            }
        }
    }
    // Was in einer anderen Reihe steht, braucht hier keinen zweiten Platz, ausser es ist jetzt Gewohnheit.
    val learning = context.learning
    val suggested = remember(repository.all, popular, repository.groups, settings.region, settings.genres, opened, learning.revision) {
        repository.forYou(opened, 14, popular.map { it.id } + repository.favorites)
    }
    var waking by rememberSaveable { mutableStateOf(false) }
    if (waking) {
        ModalBottomSheet({ waking = false }, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
            Column(Modifier.verticalScroll(rememberScrollState()).padding(bottom = 24.dp)) { AlarmCard(player, repository, settings) }
        }
    }
    val casts = homeEpisodes(player, repository, settings, opened)
    // Wer um diese Zeit viel Podcast hört, findet sie weiter oben.
    val podcastsFirst = remember(opened, learning.revision) { learning.taste.podcastShare(opened) >= 0.4f }
    val genres = remember(repository.all) {
        repository.all.flatMap { it.genres }.groupingBy { it }.eachCount().entries.sortedByDescending { it.value }.map { it.key }.take(12)
    }
    val favorites = remember(repository.groups, repository.all) { repository.favoriteStations() }
    val aired = airedNow(remember(favorites, popular, settings.region) {
        // Nur wenige Sender nennen ihre Sendung; darum auch die der eigenen Region.
        val region = repository.all.filter { settings.region.isEmpty() || it.region.name == settings.region }
        (favorites + popular + region).filter(Programme::scheduled).distinctBy { it.id }.take(8)
    })
    val pull = rememberPullToRefreshState()
    PullToRefreshBox(
        refreshing,
        onRefresh = {
            refreshing = true
            scope.launch {
                val ok = Charts.refresh(repository)
                refreshing = false
                if (!ok) Toast.makeText(context, R.string.popular_failed, Toast.LENGTH_SHORT).show()
            }
        },
        modifier, pull,
        indicator = { PullToRefreshDefaults.LoadingIndicator(pull, refreshing, Modifier.align(Alignment.TopCenter)) },
    ) {
        LazyColumn(Modifier.fillMaxSize().testTag("home"), contentPadding = PaddingValues(bottom = bottom)) {
            item { Greeting(opened.hour.toInt(), settings, player::surprise, { waking = true }, onSettings) }
            repository.newer?.let { item { AppUpdateCard(it, Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) } }
            item { Heading(stringResource(R.string.for_you)) }
            item { Highlights(suggested, player, if (settings.personal) { s -> learning.less(Kind.STATION, s.id, s.name) } else null) }
            if (podcastsFirst) episodes(casts, player, repository)
            item { Heading(stringResource(R.string.popular)) }
            item { StationStrip(popular, player, ranked = true) }
            if (aired.isNotEmpty()) {
                item { Heading(stringResource(R.string.on_air)) }
                item { OnAir(aired, player) }
            }
            if (!podcastsFirst) episodes(casts, player, repository)
            item { Nearby(repository, player) }
            if (favorites.isNotEmpty()) {
                item { Heading(stringResource(R.string.favorites)) }
                item { StationStrip(favorites, player, onRemove = { repository.toggleFavorite(it.id) }) }
            }
            if (repository.recent.isNotEmpty()) {
                item { Heading(stringResource(R.string.recent)) }
                item { StationStrip(repository.recent, player, remove = R.string.remove, onRemove = { repository.forgetRecent(it.id) }) }
            }
            item { Heading(stringResource(R.string.genre)) }
            item {
                Column(Modifier.padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    genres.chunked(3).forEach { row ->
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            row.forEach { GenreCard(it, genres.indexOf(it), Modifier.weight(1f)) { onGenre(it) } }
                        }
                    }
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun Greeting(hour: Int, settings: Settings, onSurprise: () -> Unit, onAlarm: () -> Unit, onSettings: () -> Unit) {
    val text = when (hour) {
        in 5..11 -> R.string.good_morning
        in 12..17 -> R.string.good_day
        else -> R.string.good_evening
    }
    Row(Modifier.padding(start = 20.dp, end = 16.dp, top = 12.dp, bottom = 12.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(
            stringResource(text), Modifier.weight(1f).padding(end = 8.dp), color = MaterialTheme.colorScheme.onSurface, style = MaterialTheme.typography.headlineLargeEmphasized,
            maxLines = 1, overflow = TextOverflow.Ellipsis, autoSize = TextAutoSize.StepBased(20.sp, MaterialTheme.typography.headlineLargeEmphasized.fontSize),
        )
        // Gestellt leuchtet der Wecker; die Zeit nennt auch die Sprachausgabe.
        val on = settings.alarmEnabled
        val time = "%02d:%02d".format(Locale.ROOT, settings.alarmMinutes / 60, settings.alarmMinutes % 60)
        ShapeButton(
            R.drawable.ic_alarm, stringResource(R.string.alarm) + if (on) " $time" else "", Modifier.padding(end = 8.dp).size(48.dp),
            if (on) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.surfaceContainerHigh,
            if (on) MaterialTheme.colorScheme.onPrimary else MaterialTheme.colorScheme.onSurface, iconSize = 24, onClick = onAlarm,
        )
        ShapeButton(R.drawable.ic_shuffle, stringResource(R.string.surprise), Modifier.size(48.dp), MaterialTheme.colorScheme.surfaceContainerHigh, MaterialTheme.colorScheme.onSurface, iconSize = 24, onClick = onSurprise)
        ShapeButton(R.drawable.ic_settings, stringResource(R.string.settings), Modifier.padding(start = 8.dp).size(48.dp), MaterialTheme.colorScheme.surfaceContainerHigh, MaterialTheme.colorScheme.onSurface, iconSize = 24, onClick = onSettings)
    }
}

/** Was auf den Sendern gerade läuft; geholt, solange die Startseite zu sehen ist. */
@Composable
private fun airedNow(stations: List<Station>): List<Pair<Station, Airing>> {
    val owner = LocalLifecycleOwner.current
    val found by produceState(emptyList<Pair<Station, Airing>>(), stations.map { it.id }) {
        owner.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (true) {
                value = coroutineScope {
                    stations.map { s -> async { Programme.now(s)?.first?.let { s to it } } }.awaitAll().filterNotNull()
                }
                // Bis die erste Sendung endet, höchstens eine Viertelstunde.
                val end = value.minOfOrNull { it.second.end } ?: 0
                delay((end - System.currentTimeMillis()).coerceIn(60_000, 900_000))
            }
        }
    }
    return found
}

@Composable
private fun OnAir(aired: List<Pair<Station, Airing>>, player: PlayerViewModel) {
    val stations = aired.map { it.first }
    LazyRow(contentPadding = PaddingValues(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        items(aired, key = { it.first.id }) { (s, show) ->
            Row(
                (if (aired.size == 1) Modifier.fillParentMaxWidth() else Modifier.width(264.dp)).clip(RoundedCornerShape(28.dp)).background(MaterialTheme.colorScheme.surfaceContainerHigh)
                    .clickable { player.open(s, stations) }.padding(12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                StationArt(s, Modifier.size(56.dp).clip(RoundedCornerShape(18.dp)))
                Column(Modifier.padding(start = 12.dp)) {
                    Text(show.title, color = MaterialTheme.colorScheme.onSurface, style = MaterialTheme.typography.titleSmall, minLines = 1, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    Text(s.name, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
        }
    }
}

/** Sender der Umgebung. Der Ort kommt erst auf Antippen: vom Gerät oder als Kanton. */
@Composable
private fun Nearby(repository: Repository, player: PlayerViewModel) {
    val context = LocalContext.current
    val where = context.whereabouts
    val scope = rememberCoroutineScope()
    val place = where.place
    var choosing by remember { mutableStateOf(false) }
    var searching by remember { mutableStateOf(false) }
    fun locate() {
        searching = true
        scope.launch {
            val ok = where.locate()
            searching = false
            if (!ok) Toast.makeText(context, R.string.near_failed, Toast.LENGTH_LONG).show()
        }
    }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        if (granted) locate() else choosing = true
    }
    val stations = remember(place, repository.all) { place?.let { near(repository.all, it) }.orEmpty() }
    Row(verticalAlignment = Alignment.CenterVertically) {
        Heading(stringResource(R.string.near), Modifier.weight(1f))
        if (place != null) {
            TextButton({ choosing = true }, Modifier.padding(end = 12.dp, top = 10.dp)) {
                Icon(painterResource(R.drawable.ic_place), null, Modifier.size(18.dp))
                Text(place.canton.ifEmpty { stringResource(R.string.near_canton) }, Modifier.padding(start = 6.dp))
            }
        }
    }
    if (place != null) {
        StationStrip(stations, player)
    } else {
        Column(
            Modifier.padding(horizontal = 16.dp).fillMaxWidth().clip(RoundedCornerShape(28.dp))
                .background(MaterialTheme.colorScheme.surfaceContainerHigh).padding(16.dp),
        ) {
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                FilledTonalButton({ ask.launch(Manifest.permission.ACCESS_COARSE_LOCATION) }, enabled = !searching) {
                    Icon(painterResource(R.drawable.ic_place), null, Modifier.padding(end = 8.dp).size(18.dp))
                    Text(stringResource(R.string.near_locate))
                }
                TextButton({ choosing = true }) { Text(stringResource(R.string.near_canton)) }
            }
            Text(stringResource(R.string.near_text), color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodySmall)
        }
    }
    if (choosing) PlaceSheet(place?.canton.orEmpty(), { choosing = false; ask.launch(Manifest.permission.ACCESS_COARSE_LOCATION) }, { choosing = false; where.choose(it) }) { choosing = false }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun PlaceSheet(selected: String, onLocate: () -> Unit, onCanton: (String) -> Unit, close: () -> Unit) {
    ModalBottomSheet(close) {
        Column(Modifier.verticalScroll(rememberScrollState()).padding(start = 20.dp, end = 20.dp, bottom = 24.dp)) {
            Text(stringResource(R.string.near), style = MaterialTheme.typography.headlineSmall)
            FilledTonalButton(onLocate, Modifier.padding(vertical = 12.dp)) {
                Icon(painterResource(R.drawable.ic_place), null, Modifier.padding(end = 8.dp).size(18.dp))
                Text(stringResource(R.string.near_locate))
            }
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                CANTONS.keys.sorted().forEach { c -> FilterChip(c == selected, { onCanton(c) }, { Text(c) }) }
            }
        }
    }
}

/** Ein Genre als farbige Karte mit eigenem Zeichen. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun GenreCard(genre: String, index: Int, modifier: Modifier, onClick: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    val (container, content) = when (index % 3) {
        0 -> colors.primaryContainer to colors.onPrimaryContainer
        // Der "Container" der dritten Farbe ist je nach Hintergrundbild grell.
        1 -> mix(colors.surface, colors.tertiary, 0.3f) to colors.onSurface
        else -> colors.secondaryContainer to colors.onSecondaryContainer
    }
    Column(
        modifier.height(116.dp).clip(RoundedCornerShape(28.dp)).background(container).clickable(onClick = onClick).padding(12.dp),
        verticalArrangement = Arrangement.SpaceBetween,
    ) {
        GenreSign(genre, content, container, Modifier.size(48.dp))
        Text(genre, color = content, style = MaterialTheme.typography.labelLargeEmphasized, maxLines = 2, overflow = TextOverflow.Ellipsis)
    }
}

/** Karussell, dessen Karten beim Wischen wachsen und schrumpfen. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Highlights(stations: List<Station>, player: PlayerViewModel, onLess: ((Station) -> Unit)?) {
    val state = rememberCarouselState { stations.size }
    ScrollTicks(state)
    HorizontalMultiBrowseCarousel(
        state, preferredItemWidth = 132.dp, itemSpacing = 8.dp,
        contentPadding = PaddingValues(horizontal = 16.dp),
        modifier = Modifier.fillMaxWidth().height(172.dp),
    ) { i ->
        val s = stations.getOrNull(i) ?: return@HorizontalMultiBrowseCarousel
        Removable(stringResource(R.string.less), onLess?.let { { it(s) } }, { player.open(s, stations) }, Modifier.fillMaxSize()) { Column {
            StationArt(s, Modifier.fillMaxWidth().height(140.dp).maskClip(RoundedCornerShape(32.dp)))
            Text(
                shortName(s), color = MaterialTheme.colorScheme.onSurface, maxLines = 1, overflow = TextOverflow.Ellipsis, textAlign = TextAlign.Center,
                style = MaterialTheme.typography.labelLarge,
                // Nur unter der ganz offenen Karte; unter schmalen wäre der Name angeschnitten.
                modifier = Modifier.fillMaxWidth().padding(top = 8.dp).graphicsLayer {
                    val open = carouselItemDrawInfo.maskRect.width / size.width.coerceAtLeast(1f)
                    alpha = ((open - 0.8f) / 0.18f).coerceIn(0f, 1f)
                },
            )
        } }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun StationStrip(stations: List<Station>, player: PlayerViewModel, ranked: Boolean = false, remove: Int = R.string.favorite_remove, onRemove: ((Station) -> Unit)? = null) {
    val state = rememberLazyListState()
    // Eine neue Reihenfolge beginnt vorn; sonst bliebe die Reihe am alten ersten Sender hängen.
    val ids = stations.map { it.id }
    LaunchedEffect(ids) { if (!state.isScrollInProgress) state.scrollToItem(0) }
    LazyRow(state = state, contentPadding = PaddingValues(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        itemsIndexed(stations, key = { _, s -> s.id }) { i, s ->
            Removable(
                stringResource(remove), onRemove?.let { { it(s) } }, { player.open(s, stations) }, Modifier.width(100.dp).clip(RoundedCornerShape(24.dp)),
            ) { Column(horizontalAlignment = Alignment.CenterHorizontally) {
                Box {
                    StationArt(s, Modifier.size(100.dp).clip(RoundedCornerShape(28.dp)))
                    if (ranked) {
                        Box(
                            Modifier.align(Alignment.BottomStart).size(34.dp).clip(MaterialShapes.Cookie9Sided.toShape())
                                .background(MaterialTheme.colorScheme.primary),
                            contentAlignment = Alignment.Center,
                        ) {
                            Text("${i + 1}", color = MaterialTheme.colorScheme.onPrimary, style = MaterialTheme.typography.labelLargeEmphasized)
                        }
                    }
                }
                Text(
                    shortName(s), color = MaterialTheme.colorScheme.onSurface, maxLines = 1, overflow = TextOverflow.Ellipsis,
                    textAlign = TextAlign.Center, style = MaterialTheme.typography.labelLarge,
                    modifier = Modifier.padding(vertical = 6.dp),
                )
            } }
        }
    }
}

/** Eine Folge auf der Startseite: angefangen oder neu. */
private class Cast(val entry: Started, val episode: Episode?)

/** Zuerst Angefangenes, dann neue Folgen der gemerkten Podcasts, die liebsten zuerst. */
@Composable
private fun homeEpisodes(player: PlayerViewModel, repository: Repository, settings: Settings, opened: Moment): List<Cast> {
    val context = LocalContext.current
    val started = remember(repository.started, player.clip) {
        repository.started.filter { repository.position(CLIP + it.url) > 0 && player.clip?.id != CLIP + it.url }.take(3).map { Cast(it, null) }
    }
    val news by produceState(emptyList<Pair<Show, Episode>>(), repository.podcasts, opened, settings.personal) {
        if (!settings.personal || settings.wifiOnly && context.metered) {
            value = emptyList()
            return@produceState
        }
        val order = context.learning.taste.shows(opened).map { it.id }
        value = Podcasts.news(repository.podcasts, emptySet())
            .sortedWith(compareBy<Pair<Show, Episode>> { (show, _) -> order.indexOf(show.id).let { if (it < 0) order.size else it } }.thenByDescending { it.second.time })
    }
    return started + remember(news, repository.seen, started) {
        news.filter { (_, e) -> e.key !in repository.seen && started.none { it.entry.url == e.url } }.distinctBy { it.second.key }.take(8).map { (show, e) ->
            Cast(Started(e.url, e.title, show.title, e.image.ifEmpty { show.image }, e.duration, show.id), e)
        }
    }
}

private fun LazyListScope.episodes(list: List<Cast>, player: PlayerViewModel, repository: Repository) {
    if (list.isEmpty()) return
    item { Heading(stringResource(R.string.your_podcasts)) }
    item {
        val context = LocalContext.current
        val scope = rememberCoroutineScope()
        LazyRow(contentPadding = PaddingValues(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            items(list, key = { it.episode?.key ?: it.entry.url }) { c ->
                val e = c.episode
                val s = c.entry
                EpisodeCard(
                    s, stringResource(R.string.remove), { if (e == null) repository.forgetStarted(s.url) else repository.markSeen(e.key) },
                    {
                        scope.launch {
                            val address = if (e == null) s.url else context.downloads.address(e)
                            if (address == null) Toast.makeText(context, R.string.load_failed, Toast.LENGTH_SHORT).show()
                            else player.playClip(address, s.title, s.show, s.image, s.duration, s.showId)
                        }
                    },
                    Modifier.animateItem(),
                ) {
                    if (e == null) Progress(repository.position(CLIP + s.url), s.duration)
                    else Text(
                        s.show + " · " + DateUtils.getRelativeTimeSpanString(e.time, System.currentTimeMillis(), DateUtils.DAY_IN_MILLIS),
                        Modifier.padding(top = 2.dp), color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodySmall,
                        maxLines = 1, overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
    }
}
