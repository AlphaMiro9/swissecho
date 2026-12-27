package ch.swissecho.ui

import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.ButtonDefaults
import ch.swissecho.metered
import kotlinx.coroutines.CoroutineScope
import android.content.Context
import android.text.format.DateUtils
import android.widget.Toast
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibilityScope
import androidx.compose.animation.SharedTransitionLayout
import androidx.compose.animation.SharedTransitionScope
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.itemsIndexed
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialShapes
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.material3.carousel.HorizontalCenteredHeroCarousel
import androidx.compose.material3.carousel.rememberCarouselState
import androidx.compose.material3.toShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.BlurredEdgeTreatment
import androidx.compose.ui.draw.blur
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import ch.swissecho.Download
import ch.swissecho.Episode
import ch.swissecho.News
import ch.swissecho.PlayerViewModel
import ch.swissecho.Podcasts
import ch.swissecho.Programme
import ch.swissecho.R
import ch.swissecho.Repository
import ch.swissecho.Show
import ch.swissecho.Started
import ch.swissecho.Topic
import ch.swissecho.downloads
import ch.swissecho.learning
import ch.swissecho.moment
import ch.swissecho.playback.CLIP
import ch.swissecho.settings
import ch.swissecho.visuals.Microphone
import ch.swissecho.visuals.NoSignal
import coil3.compose.AsyncImage
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import uniffi.swissecho.Kind

/** Was im Bereich offen ist: Übersicht, ein Thema, die Suche oder ein Podcast. */
private data class Place(val topic: Topic? = null, val searching: Boolean = false, val show: Show? = null, val from: String = "")

private val PATH = listSaver<List<Place>, String>(
    save = { path -> path.flatMap { p -> listOf(p.topic?.name.orEmpty(), if (p.searching) "1" else "", p.show?.id.orEmpty(), p.show?.title.orEmpty(), p.show?.lead.orEmpty(), p.show?.image.orEmpty(), p.from) } },
    restore = { list ->
        list.chunked(7).map { (topic, searching, id, title, rest) ->
            Place(Topic.entries.firstOrNull { it.name == topic }, searching.isNotEmpty(), if (id.isEmpty()) null else Show(id, title, rest, ""))
        }.mapIndexed { i, p -> p.copy(show = p.show?.copy(image = list[i * 7 + 5]), from = list[i * 7 + 6]) }
    },
)

private const val INBOX = "posteingang"

/** Lässt ein Titelbild von der Reihe auf die Seite des Podcasts fliegen. */
private class Covers(val shared: SharedTransitionScope, val visible: AnimatedVisibilityScope) {
    @Composable
    fun modifier(key: String): Modifier = with(shared) { Modifier.sharedElement(rememberSharedContentState(key), visible, boundsTransform = { _, _ -> tween(TURN) }) }
}

@Composable
fun PodcastsScreen(player: PlayerViewModel, repository: Repository, bottom: Dp, modifier: Modifier) {
    var path by rememberSaveable(stateSaver = PATH) { mutableStateOf(listOf(Place())) }
    val holder = rememberSaveableStateHolder()
    fun open(place: Place) {
        path = path + place
    }
    val back = { path = path.dropLast(1) }
    LaunchedEffect(player.inboxWanted) {
        if (!player.inboxWanted) return@LaunchedEffect
        path = listOf(Place(), Place(from = INBOX))
        player.inboxWanted = false
    }
    SharedTransitionLayout(modifier) {
        BackPages(path, path.dropLast(1).ifEmpty { path }, { it.size }, back) { shown ->
            val covers = remember(this) { Covers(this@SharedTransitionLayout, this) }
            val place = shown.last()
            // Auch eine noch leere Suche deckt beim Wegwischen die ganze Seite.
            Box(Modifier.fillMaxSize()) { holder.SaveableStateProvider("${shown.size} ${place.topic} ${place.show?.id} ${place.from}") {
                val pick = { show: Show, from: String -> open(Place(show = show, from = from)) }
                when {
                    place.show != null -> ShowPage(place.show, place.from, covers, player, repository, bottom, back)
                    place.topic != null -> TopicPage(place.topic, covers, bottom, back, pick)
                    place.from == INBOX -> InboxPage(player, repository, bottom, back)
                    place.searching -> SearchPage(covers, bottom, back, pick)
                    else -> Overview(covers, player, repository, bottom, { open(Place(topic = it)) }, { open(Place(searching = true)) }, { open(Place(from = INBOX)) }, pick)
                }
            } }
        }
    }
}

/**
 * Die Rangliste; true, wenn sie nicht zu holen ist. Was schon im Speicher liegt, steht vom ersten Bild an da, sonst zeigte
 * jede Rückkehr zuerst leere Reihen.
 */
@Composable
private fun rememberChart(topic: Topic, attempt: Int): Pair<Boolean, List<Show>> {
    val context = LocalContext.current
    val chart by produceState(false to Podcasts.known(topic).orEmpty(), topic, attempt) {
        value = false to (Podcasts.known(topic) ?: value.second)
        val found = Podcasts.chart(context, topic)
        value = (found == null) to found.orEmpty()
    }
    return chart
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun Overview(
    covers: Covers,
    player: PlayerViewModel,
    repository: Repository,
    bottom: Dp,
    onTopic: (Topic) -> Unit,
    onSearch: () -> Unit,
    onInbox: () -> Unit,
    onShow: (Show, String) -> Unit,
) {
    var attempt by rememberSaveable { mutableStateOf(0) }
    val (failed, top) = rememberChart(Topic.TOP, attempt)
    // Nur Angefangenes; fertig Gehörtes hat keine gemerkte Stelle mehr.
    val started = remember(repository.started, player.clip) { repository.started.filter { repository.position(CLIP + it.url) > 0 && player.clip?.id != CLIP + it.url } }
    val context = LocalContext.current
    val downloads = context.downloads
    fun play(s: Started) = player.playClip(s.url, s.title, s.show, s.image, s.duration, s.showId)
    // Nur aus Ranglisten, die ohnehin schon geladen sind.
    val similar by produceState(Podcasts.similar, repository.podcasts, context.learning.revision, top) {
        val charts = if (context.settings.personal) Podcasts.loaded(context) else emptyList()
        val byId = charts.flatten().associateBy { it.id }
        value = context.learning.taste.similar(charts.map { c -> c.map { it.id } }, repository.podcasts.map { it.id }, 12u, moment().day).mapNotNull(byId::get).also { Podcasts.similar = it }
    }
    fun LazyListScope.saved() {
        if (downloads.all.isEmpty()) return
        item(key = "geladen") {
            Heading(stringResource(R.string.downloads))
            LazyRow(contentPadding = PaddingValues(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                items(downloads.all, key = { it.job }) { d ->
                    DownloadCard(d, player, repository, Modifier.animateItem())
                }
            }
        }
    }
    LazyColumn(Modifier.fillMaxSize().testTag("podcasts"), contentPadding = PaddingValues(bottom = bottom)) {
        item(key = "titel") {
            Row(Modifier.padding(start = 20.dp, end = 16.dp, top = 12.dp, bottom = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(
                    stringResource(R.string.podcasts_tab), Modifier.weight(1f).semantics { heading() },
                    color = MaterialTheme.colorScheme.onSurface, style = MaterialTheme.typography.headlineLargeEmphasized,
                )
                ShapeButton(R.drawable.ic_search, stringResource(R.string.podcasts_search), Modifier.size(48.dp), iconSize = 24, onClick = onSearch)
            }
        }
        // Ohne Netz zuerst das, was trotzdem geht.
        if (failed && top.isEmpty()) {
            saved()
            item(key = "fehler") { Offline { attempt++ } }
            return@LazyColumn
        }
        if (repository.podcasts.isNotEmpty()) item(key = INBOX) { InboxCard(repository, attempt, onInbox) }
        item(key = "buehne") { Stage(top.take(10), covers, onShow) }
        if (started.isNotEmpty()) {
            item(key = "weiter") {
                Heading(stringResource(R.string.podcasts_continue))
                LazyRow(contentPadding = PaddingValues(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    items(started, key = { it.url }) { s ->
                        EpisodeCard(s, stringResource(R.string.remove), { repository.forgetStarted(s.url) }, { play(s) }, Modifier.animateItem()) {
                            Progress(repository.position(CLIP + s.url), s.duration)
                        }
                    }
                }
            }
        }
        saved()
        if (repository.podcasts.isNotEmpty()) {
            item(key = "meine") {
                Heading(stringResource(R.string.podcasts_mine))
                Shelf(repository.podcasts, "meine", covers, false, onShow, R.string.unsubscribe, onRemove = repository::toggleFollow)
            }
        }
        if (similar.size >= 4) {
            item(key = "passt") {
                Heading(stringResource(R.string.suits_you))
                Shelf(similar, "passt", covers, false, onShow, R.string.less) { context.learning.less(Kind.SHOW, it.id, it.title) }
            }
        }
        for (topic in Topic.entries.drop(1)) {
            // Jedes Thema lädt erst, wenn es auf den Schirm kommt.
            item(key = topic.name) {
                val (gone, shows) = rememberChart(topic, attempt)
                if (gone && shows.isEmpty()) return@item
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    Heading(stringResource(topic.label), Modifier.weight(1f))
                    TextButton({ onTopic(topic) }, Modifier.padding(end = 12.dp, top = 10.dp)) { Text(stringResource(R.string.show_all)) }
                }
                Shelf(shows.take(15), topic.name, covers, topic.ranked, onShow)
            }
        }
    }
}

/** Eine geladene Folge oder eine auf dem Weg aufs Gerät, für die Podcasts und die Favoriten. */
@Composable
fun DownloadCard(d: Download, player: PlayerViewModel, repository: Repository, modifier: Modifier) {
    val downloads = LocalContext.current.downloads
    val label = stringResource(if (d.done) R.string.download_delete else R.string.download_cancel)
    val play = with(d.entry) { { player.playClip(url, title, show, image, duration, showId) } }
    EpisodeCard(d.entry, label, { downloads.remove(d) }, play, modifier) {
        if (d.done) Progress(remember(player.clip) { repository.position(CLIP + d.entry.url) }, d.entry.duration)
        else LinearProgressIndicator({ downloads.progress[d.job] ?: 0f }, Modifier.padding(top = 10.dp).fillMaxWidth())
    }
}

/** Eine Folge zum Antippen; langes Drücken entfernt sie. */
@Composable
fun EpisodeCard(s: Started, remove: String, onRemove: () -> Unit, onPlay: () -> Unit, modifier: Modifier, below: @Composable () -> Unit) {
    val colors = MaterialTheme.colorScheme
    Removable(
        remove, onRemove, onPlay,
        modifier.width(296.dp).clip(RoundedCornerShape(28.dp)).background(colors.surfaceContainerHigh),
    ) {
        Row(Modifier.padding(12.dp), verticalAlignment = Alignment.CenterVertically) {
            ClipArt(s.image, Modifier.size(64.dp).clip(RoundedCornerShape(18.dp)))
            Column(Modifier.weight(1f).padding(start = 12.dp)) {
                Text(s.title, color = colors.onSurface, style = MaterialTheme.typography.titleSmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
                below()
            }
        }
    }
}

/** Die Bühne: der meistgehörte Podcast gross in der Mitte, die nächsten schauen von der Seite herein. */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun Stage(shows: List<Show>, covers: Covers, onShow: (Show, String) -> Unit) {
    val colors = MaterialTheme.colorScheme
    val state = rememberCarouselState { shows.size }
    Column {
        if (shows.isEmpty()) {
            Box(Modifier.fillMaxWidth().height(300.dp).padding(start = 16.dp, end = 72.dp).clip(RoundedCornerShape(44.dp)).background(colors.surfaceContainerHigh))
        } else {
            HorizontalCenteredHeroCarousel(
                state, Modifier.fillMaxWidth().height(300.dp).testTag("buehne"), itemSpacing = 8.dp, contentPadding = PaddingValues(horizontal = 16.dp),
            ) { i ->
                val show = shows.getOrNull(i) ?: return@HorizontalCenteredHeroCarousel
                Box(Modifier.fillMaxSize().maskClip(RoundedCornerShape(44.dp)).clickable(onClickLabel = show.title) { onShow(show, "buehne") }) {
                    Box(covers.modifier("buehne ${show.id}").fillMaxSize()) { ClipArt(show.image, Modifier.fillMaxSize()) }
                }
            }
        }
        // Der Text steht unter dem Bild: Titelbilder tragen ihren Namen schon selbst.
        AnimatedContent(
            shows.getOrNull(state.currentItem),
            transitionSpec = { (slideInVertically { it / 3 } + fadeIn()) togetherWith fadeOut() }, label = "buehne",
        ) { show ->
            Row(Modifier.fillMaxWidth().padding(start = 20.dp, end = 20.dp, top = 14.dp).height(56.dp), verticalAlignment = Alignment.CenterVertically) {
                if (show != null) {
                    Rank(shows.indexOf(show) + 1)
                    Column(Modifier.padding(start = 14.dp)) {
                        Text(show.title, color = colors.onSurface, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleLargeEmphasized)
                        Text(show.lead, color = colors.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodyMedium)
                    }
                }
            }
        }
    }
}

/** Platz in der Rangliste, in der Blütenform der Senderlisten. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun Rank(place: Int, modifier: Modifier = Modifier) {
    val colors = MaterialTheme.colorScheme
    Box(modifier.size(42.dp).clip(MaterialShapes.Cookie9Sided.toShape()).background(colors.primary), contentAlignment = Alignment.Center) {
        Text("$place", color = colors.onPrimary, style = MaterialTheme.typography.titleMediumEmphasized)
    }
}

@Composable
private fun Shelf(shows: List<Show>, from: String, covers: Covers, ranked: Boolean, onShow: (Show, String) -> Unit, remove: Int = R.string.favorite_remove, onRemove: ((Show) -> Unit)? = null) {
    LazyRow(contentPadding = PaddingValues(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        // Platzhalter in derselben Grösse, damit beim Laden nichts springt.
        if (shows.isEmpty()) items(4) { Box(Modifier.width(132.dp).height(186.dp)) { Box(Modifier.size(132.dp).clip(COVER).background(MaterialTheme.colorScheme.surfaceContainerHigh)) } }
        itemsIndexed(shows, key = { _, s -> s.id }) { i, s -> Cover(s, from, covers, if (ranked) i + 1 else 0, 2, Modifier.width(132.dp), onShow, remove, onRemove) }
    }
}

private val COVER = RoundedCornerShape(28.dp)

@Composable
private fun Cover(show: Show, from: String, covers: Covers, place: Int, lines: Int, modifier: Modifier, onShow: (Show, String) -> Unit, remove: Int = R.string.favorite_remove, onRemove: ((Show) -> Unit)? = null) {
    Removable(stringResource(remove), onRemove?.let { { it(show) } }, { onShow(show, from) }, modifier.clip(COVER)) { Column {
        ClipArt(show.image, covers.modifier("$from ${show.id}").fillMaxWidth().aspectRatio(1f).clip(COVER))
        // Die Zahl steht neben dem Namen, damit sie nichts vom Titelbild verdeckt.
        Row(Modifier.padding(start = 4.dp, end = 4.dp, top = 8.dp, bottom = 8.dp)) {
            if (place > 0) Text("$place", Modifier.padding(end = 7.dp), color = MaterialTheme.colorScheme.primary, style = MaterialTheme.typography.titleMediumEmphasized)
            Text(
                show.title, Modifier.padding(top = 2.dp), color = MaterialTheme.colorScheme.onSurface,
                style = MaterialTheme.typography.labelLarge, minLines = lines, maxLines = 2, overflow = TextOverflow.Ellipsis,
            )
        }
    } }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun Bar(title: String, back: () -> Unit) {
    Row(Modifier.padding(horizontal = 8.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        IconButton(back) { Icon(painterResource(R.drawable.ic_arrow_back), stringResource(R.string.back)) }
        Text(title, Modifier.padding(start = 4.dp).semantics { heading() }, style = MaterialTheme.typography.headlineSmallEmphasized, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** Die ganze Rangliste eines Themas; oben wechselt man direkt zum nächsten. */
@Composable
private fun TopicPage(first: Topic, covers: Covers, bottom: Dp, back: () -> Unit, onShow: (Show, String) -> Unit) {
    var topic by rememberSaveable { mutableStateOf(first) }
    var attempt by rememberSaveable { mutableStateOf(0) }
    val (failed, shows) = rememberChart(topic, attempt)
    Column {
        Bar(stringResource(topic.label), back)
        Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Topic.entries.forEach { t -> FilterChip(t == topic, { topic = t }, { Text(stringResource(t.label)) }) }
        }
        if (failed && shows.isEmpty()) Offline { attempt++ } else Covers(shows, "thema", covers, topic.ranked, bottom, onShow)
    }
}

@Composable
private fun Covers(shows: List<Show>, from: String, covers: Covers, ranked: Boolean, bottom: Dp, onShow: (Show, String) -> Unit) {
    LazyVerticalGrid(
        GridCells.Adaptive(150.dp), Modifier.fillMaxSize(), contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 10.dp, bottom = bottom),
        horizontalArrangement = Arrangement.spacedBy(12.dp), verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        itemsIndexed(shows, key = { _, s -> s.id }) { i, s -> Cover(s, from, covers, if (ranked) i + 1 else 0, 1, Modifier.animateItem(), onShow) }
    }
}

@Composable
private fun SearchPage(covers: Covers, bottom: Dp, back: () -> Unit, onShow: (Show, String) -> Unit) {
    var query by rememberSaveable { mutableStateOf("") }
    val focus = remember { FocusRequester() }
    val manager = LocalFocusManager.current
    var arrived by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        if (!arrived) focus.requestFocus()
        arrived = true
    }
    // false: Netz weg. Gesucht wird erst, wenn das Tippen kurz ruht.
    val found by produceState<Pair<Boolean, List<Show>?>>(true to Podcasts.searched(query), query) {
        // Wer zurückkommt, findet seine Treffer noch vor.
        if (value.second != null && Podcasts.searched(query) == value.second) return@produceState
        if (query.trim().length < 2) {
            value = true to null
            return@produceState
        }
        delay(450)
        val list = Podcasts.search(query)
        value = (list != null) to list
    }
    Column {
        Row(Modifier.padding(horizontal = 8.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton(back) { Icon(painterResource(R.drawable.ic_arrow_back), stringResource(R.string.back)) }
            TextField(
                query, { query = it }, Modifier.weight(1f).padding(end = 8.dp).focusRequester(focus),
                placeholder = { Text(stringResource(R.string.podcasts_search)) }, singleLine = true, shape = CircleShape,
                trailingIcon = { if (query.isNotEmpty()) IconButton({ query = "" }) { Icon(painterResource(R.drawable.ic_clear), stringResource(R.string.clear)) } },
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search), keyboardActions = KeyboardActions(onSearch = { manager.clearFocus() }),
                colors = TextFieldDefaults.colors(focusedIndicatorColor = Color.Transparent, unfocusedIndicatorColor = Color.Transparent),
            )
        }
        val list = found.second
        when {
            !found.first -> Offline(null)
            list != null && list.isEmpty() -> Empty(R.string.podcasts_none)
            list != null -> Covers(list, "suche", covers, false, bottom, onShow)
        }
    }
}

/** Ein Podcast mit all seinen Folgen; das Titelbild färbt die Seite. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun ShowPage(show: Show, from: String, covers: Covers, player: PlayerViewModel, repository: Repository, bottom: Dp, back: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    var attempt by rememberSaveable { mutableStateOf(0) }
    val opener = rememberOpener(player, repository)
    val episodes by produceState<Pair<Boolean, List<Episode>?>>(false to null, show.id, attempt) {
        value = false to null
        value = true to Programme.episodes(show)
    }
    val list = episodes.second.orEmpty()
    Box(Modifier.fillMaxSize()) {
        // Weichgezeichnetes Titelbild als Licht im Hintergrund, nach unten ausgeblendet; ältere Geräte zeigen es nur blass.
        AsyncImage(
            show.image, null,
            Modifier.fillMaxWidth().height(520.dp)
                .graphicsLayer { alpha = 0.6f; compositingStrategy = CompositingStrategy.Offscreen }
                .drawWithContent {
                    drawContent()
                    drawRect(Brush.verticalGradient(0f to Color.Black, 0.3f to Color.Black.copy(alpha = 0.75f), 0.95f to Color.Transparent), blendMode = BlendMode.DstIn)
                }
                .blur(60.dp, BlurredEdgeTreatment.Rectangle),
            contentScale = ContentScale.Crop,
        )
        LazyColumn(Modifier.fillMaxSize().testTag("folgen"), contentPadding = PaddingValues(bottom = bottom)) {
            item {
                Row(Modifier.fillMaxWidth().padding(8.dp), horizontalArrangement = Arrangement.SpaceBetween) {
                    IconButton(back) { Icon(painterResource(R.drawable.ic_arrow_back), stringResource(R.string.back), tint = colors.onSurface) }
                }
                Column(Modifier.fillMaxWidth().padding(horizontal = 24.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                    ClipArt(show.image, covers.modifier("$from ${show.id}").size(220.dp).clip(RoundedCornerShape(44.dp)))
                    Text(
                        show.title, Modifier.padding(top = 20.dp).semantics { heading() }, color = colors.onSurface, textAlign = TextAlign.Center,
                        style = MaterialTheme.typography.headlineMediumEmphasized, maxLines = 3, overflow = TextOverflow.Ellipsis,
                    )
                    if (show.lead.isNotEmpty()) {
                        Text(
                            show.lead, Modifier.padding(top = 4.dp), color = colors.onSurfaceVariant, textAlign = TextAlign.Center,
                            style = MaterialTheme.typography.bodyLarge, maxLines = 3, overflow = TextOverflow.Ellipsis,
                        )
                    }
                    // Auf schmalen Bildschirmen und bei grosser Schrift untereinander.
                    FlowRow(Modifier.padding(vertical = 20.dp), horizontalArrangement = Arrangement.spacedBy(10.dp, Alignment.CenterHorizontally), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Button({ list.firstOrNull()?.let { opener.play(show, it) } }, Modifier.height(60.dp), enabled = list.isNotEmpty()) {
                            Icon(painterResource(R.drawable.ic_play), null, Modifier.padding(end = 8.dp))
                            Text(stringResource(R.string.podcasts_latest), style = MaterialTheme.typography.titleMedium)
                        }
                        val follows = repository.follows(show)
                        FilledTonalButton(
                            { repository.toggleFollow(show) }, Modifier.height(60.dp).semantics { selected = follows },
                            colors = if (follows) ButtonDefaults.filledTonalButtonColors(containerColor = colors.surfaceContainerHighest, contentColor = colors.onSurface) else ButtonDefaults.filledTonalButtonColors(),
                        ) {
                            Icon(painterResource(if (follows) R.drawable.ic_check else R.drawable.ic_add), null, Modifier.padding(end = 8.dp))
                            Text(stringResource(if (follows) R.string.subscribed else R.string.subscribe), style = MaterialTheme.typography.titleMedium)
                        }
                    }
                }
            }
            when {
                !episodes.first -> item { Box(Modifier.fillMaxWidth().padding(24.dp), contentAlignment = Alignment.Center) { Microphone(Modifier.height(130.dp)) } }
                episodes.second == null -> item { Offline { attempt++ } }
                list.isEmpty() -> item { Empty(R.string.episodes_empty) }
            }
            items(list, key = { it.id }) { e -> EpisodeRow(show, e, repository, player, opener) }
        }
    }
}

/** Spielt und lädt Folgen; manche nennen ihre Adresse erst auf Nachfrage, solange dreht sich [opening]. */
private class Opener(private val context: Context, private val scope: CoroutineScope, private val player: PlayerViewModel, private val repository: Repository) {
    var opening by mutableStateOf<String?>(null)
        private set

    private fun with(e: Episode, find: suspend () -> String?, use: (String) -> Unit) {
        if (opening != null) return
        opening = e.id
        scope.launch {
            val address = find()
            opening = null
            if (address == null) Toast.makeText(context, R.string.load_failed, Toast.LENGTH_SHORT).show() else use(address)
        }
    }

    fun play(show: Show, e: Episode) = with(e, { context.downloads.address(e) }) {
        repository.markSeen(e.key)
        player.playClip(it, e.title, e.show.ifEmpty { show.title }, e.image.ifEmpty { show.image }, e.duration, show.id)
    }

    fun save(show: Show, e: Episode) = with(e, { Programme.address(e) }) {
        context.downloads.start(e.id, Started(it, e.title, e.show.ifEmpty { show.title }, e.image.ifEmpty { show.image }, e.duration, show.id))
    }
}

@Composable
private fun rememberOpener(player: PlayerViewModel, repository: Repository): Opener {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    return remember(player) { Opener(context, scope, player, repository) }
}

/** Eine Folge mit Shownotes, Laden und Abspielen; im Posteingang mit Titelbild, Punkt für Neues und Wegräumen. */
@Composable
private fun EpisodeRow(
    show: Show, e: Episode, repository: Repository, player: PlayerViewModel, opener: Opener,
    modifier: Modifier = Modifier, inbox: Boolean = false, onClear: (() -> Unit)? = null,
) {
    val colors = MaterialTheme.colorScheme
    val id = CLIP + e.url
    val active = e.url.isNotEmpty() && player.clip?.id == id
    var reading by rememberSaveable { mutableStateOf(false) }
    val quiet = if (active) colors.onPrimaryContainer else colors.onSurfaceVariant
    Removable(
        stringResource(R.string.clear_away), onClear, { opener.play(show, e) },
        modifier.padding(horizontal = 16.dp, vertical = 4.dp).fillMaxWidth().clip(RoundedCornerShape(26.dp))
            .background(if (active) colors.primaryContainer else colors.surfaceContainer.copy(alpha = 0.85f)),
    ) {
        Column(Modifier.padding(start = if (inbox) 14.dp else 18.dp, end = 12.dp, top = 14.dp, bottom = 14.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                if (inbox) ClipArt(e.image.ifEmpty { show.image }, Modifier.padding(end = 14.dp).size(60.dp).clip(RoundedCornerShape(18.dp)))
                Column(Modifier.weight(1f).padding(end = 4.dp)) {
                    val date = if (e.time > 0) DateUtils.getRelativeTimeSpanString(e.time, System.currentTimeMillis(), DateUtils.DAY_IN_MILLIS).toString() else null
                    val length = if (e.duration > 0) stringResource(R.string.minutes, ((e.duration + 30_000) / 60_000).toInt().coerceAtLeast(1)) else null
                    if (inbox) {
                        val fresh = e.key !in repository.seen
                        val label = stringResource(R.string.new_episode)
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            if (fresh) Box(Modifier.padding(end = 6.dp).size(8.dp).clip(CircleShape).background(colors.primary).semantics { contentDescription = label })
                            Text(show.title, color = if (fresh) colors.primary else quiet, style = MaterialTheme.typography.labelLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                    }
                    Text(listOfNotNull(date, length).joinToString(" · "), color = quiet, style = MaterialTheme.typography.labelMedium)
                    Text(
                        e.title, Modifier.padding(top = 2.dp), color = if (active) colors.onPrimaryContainer else colors.onSurface,
                        style = MaterialTheme.typography.titleMedium, maxLines = if (inbox) 2 else 3, overflow = TextOverflow.Ellipsis,
                    )
                    Progress(remember(id, player.clip) { repository.position(id) }, e.duration)
                }
                DownloadButton(e.id, e.url, quiet, Modifier.padding(end = 4.dp)) { opener.save(show, e) }
                Box(Modifier.size(44.dp).clip(CircleShape).background(colors.primary), contentAlignment = Alignment.Center) {
                    if (opener.opening == e.id) CircularProgressIndicator(Modifier.size(24.dp), color = colors.onPrimary, strokeWidth = 3.dp)
                    else Icon(painterResource(R.drawable.ic_play), stringResource(R.string.play), tint = colors.onPrimary)
                }
            }
            val preview = rememberPreview(e.notes)
            if (preview.isNotEmpty()) {
                Row(
                    Modifier.padding(top = 6.dp).fillMaxWidth().clip(RoundedCornerShape(14.dp))
                        .clickable(onClickLabel = stringResource(R.string.shownotes)) { reading = true }.padding(vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(painterResource(R.drawable.ic_info), null, Modifier.size(20.dp), tint = if (active) quiet else colors.primary)
                    Text(preview, Modifier.padding(start = 10.dp), color = quiet, style = MaterialTheme.typography.bodySmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
                }
            }
        }
    }
    if (reading) NotesSheet(e.title, e.time, e.notes) { reading = false }
}

/** Neue Folgen aller Abos: erst false, dann der Stand; ohne Liste war nichts erreichbar. */
@Composable
private fun rememberInbox(repository: Repository, attempt: Int): Pair<Boolean, List<Pair<Show, Episode>>?> {
    val context = LocalContext.current
    val found by produceState<Pair<Boolean, List<Pair<Show, Episode>>?>>(Podcasts.collected(repository.podcasts).let { (it != null) to it }, repository.podcasts, attempt) {
        // "Nur über WLAN" gilt auch hier.
        value = true to if (context.settings.wifiOnly && context.metered) null else Podcasts.inbox(repository.podcasts).also {
            // Was hier steht, muss später keine Meldung mehr ankündigen.
            if (it != null) News.check(context, repository.podcasts, tell = false)
        }
    }
    return found.first to found.second?.filter { it.second.key !in repository.cleared }
}

/** Führt oben auf der Seite in den Posteingang und sagt, ob es Neues gibt. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun InboxCard(repository: Repository, attempt: Int, onOpen: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    val fresh = rememberInbox(repository, attempt).second.orEmpty().count { it.second.key !in repository.seen }
    Row(
        Modifier.padding(start = 16.dp, end = 16.dp, bottom = 14.dp).fillMaxWidth().clip(RoundedCornerShape(28.dp))
            .background(if (fresh > 0) colors.primaryContainer else colors.surfaceContainerHigh).clickable(onClick = onOpen).padding(horizontal = 20.dp, vertical = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val content = if (fresh > 0) colors.onPrimaryContainer else colors.onSurface
        Icon(painterResource(R.drawable.ic_inbox), null, tint = content)
        Text(stringResource(R.string.inbox), Modifier.weight(1f).padding(start = 16.dp), color = content, style = MaterialTheme.typography.titleMediumEmphasized)
        if (fresh > 0) Text(stringResource(R.string.inbox_new, fresh), Modifier.clip(CircleShape).background(colors.primary).padding(horizontal = 12.dp, vertical = 5.dp), color = colors.onPrimary, style = MaterialTheme.typography.labelLarge)
    }
}

/** Der Posteingang: oben Ungehörtes aus allen Abos, darunter das schon Gehörte der letzten 30 Tage. */
@Composable
private fun InboxPage(player: PlayerViewModel, repository: Repository, bottom: Dp, back: () -> Unit) {
    var attempt by rememberSaveable { mutableStateOf(0) }
    val (ready, list) = rememberInbox(repository, attempt)
    val opener = rememberOpener(player, repository)
    // Was man hier antippt, bleibt bis zum Verlassen an seinem Platz, statt unter dem Finger wegzuspringen.
    val before = remember { repository.seen }
    var all by remember { mutableStateOf(false) }
    val (heard, fresh) = list.orEmpty().partition { it.second.key in if (all) repository.seen else before }
    val context = LocalContext.current
    LaunchedEffect(Unit) { News.dismiss(context) }
    Column {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.weight(1f)) { Bar(stringResource(R.string.inbox), back) }
            if (fresh.any { it.second.key !in repository.seen }) {
                TextButton({ fresh.forEach { repository.markSeen(it.second.key) }; all = true }, Modifier.padding(end = 12.dp)) { Text(stringResource(R.string.inbox_all_heard)) }
            }
        }
        LazyColumn(Modifier.fillMaxSize().testTag(INBOX), contentPadding = PaddingValues(bottom = bottom)) {
            when {
                !ready -> item { Box(Modifier.fillMaxWidth().padding(24.dp), contentAlignment = Alignment.Center) { Microphone(Modifier.height(130.dp)) } }
                list == null -> item { Offline { attempt++ } }
                fresh.isEmpty() -> item { Empty(R.string.inbox_empty) }
            }
            items(fresh, key = { it.second.key }) { (show, e) ->
                EpisodeRow(show, e, repository, player, opener, Modifier.animateItem(), true) { repository.clearAway(e.key) }
            }
            if (heard.isNotEmpty()) item(key = "gehoert") { Heading(stringResource(R.string.inbox_heard)) }
            items(heard, key = { it.second.key }) { (show, e) ->
                EpisodeRow(show, e, repository, player, opener, Modifier.animateItem(), true) { repository.clearAway(e.key) }
            }
        }
    }
}

/** Wie weit eine Folge gehört ist; unsichtbar, solange sie nicht angefangen ist. */
@Composable
fun Progress(position: Long, duration: Long) {
    if (position <= 0 || duration <= 0) return
    LinearProgressIndicator({ (position.toFloat() / duration).coerceIn(0f, 1f) }, Modifier.padding(top = 10.dp).fillMaxWidth())
}

@Composable
private fun Offline(retry: (() -> Unit)?) {
    Column(Modifier.fillMaxWidth().padding(24.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        NoSignal(Modifier.height(150.dp))
        Text(stringResource(R.string.load_failed), Modifier.padding(vertical = 12.dp), textAlign = TextAlign.Center)
        if (retry != null) Button(retry) { Text(stringResource(R.string.retry)) }
    }
}

@Composable
private fun Empty(text: Int) {
    Column(Modifier.fillMaxWidth().padding(24.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Microphone(Modifier.height(150.dp))
        Text(stringResource(text), Modifier.padding(top = 12.dp), textAlign = TextAlign.Center)
    }
}
