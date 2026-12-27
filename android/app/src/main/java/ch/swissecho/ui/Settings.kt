package ch.swissecho.ui

import androidx.core.net.toUri
import android.widget.Toast
import android.Manifest
import androidx.lifecycle.compose.LifecycleResumeEffect
import ch.swissecho.GITHUB
import ch.swissecho.News
import ch.swissecho.reportLink
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.ui.draw.alpha
import ch.swissecho.streamAddress
import android.app.LocaleManager
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.LocaleList
import android.text.format.DateUtils
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialShapes
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TimePicker
import androidx.compose.material3.TimePickerDialog
import androidx.compose.material3.ToggleButton
import androidx.compose.material3.rememberTimePickerState
import androidx.compose.material3.toShape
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
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.collapse
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.expand
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import ch.swissecho.Alarm
import ch.swissecho.Buffer
import ch.swissecho.BuildConfig
import ch.swissecho.CONNECT_LINK
import ch.swissecho.PlayerViewModel
import ch.swissecho.Quality
import ch.swissecho.R
import ch.swissecho.Repository
import ch.swissecho.Settings
import ch.swissecho.UpdateResult
import ch.swissecho.Updater
import ch.swissecho.devices
import ch.swissecho.learning
import ch.swissecho.moment
import ch.swissecho.visuals.AlarmClock
import java.time.DayOfWeek
import java.time.format.TextStyle
import java.util.Locale
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.swissecho.Kind
import uniffi.swissecho.SyncChoice
import uniffi.swissecho.SyncDevice
import uniffi.swissecho.SyncTrouble
import uniffi.swissecho.support

/** Lage eines Eintrags in seiner Gruppe; aussen ist er stark gerundet, innen kaum. */
private enum class Edge(val top: Int, val bottom: Int) { ONLY(28, 28), TOP(28, 6), MIDDLE(6, 6), BOTTOM(6, 28) }

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun Group(title: String, content: @Composable () -> Unit) {
    Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(3.dp)) {
        Text(
            title, Modifier.padding(start = 12.dp, top = 24.dp, bottom = 8.dp).semantics { heading() },
            style = MaterialTheme.typography.titleMediumEmphasized, color = MaterialTheme.colorScheme.primary,
        )
        content()
    }
}

/** Ein Eintrag: Symbol in einer Material-Form, Titel, Zusatz und rechts ein Bedienelement. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun Item(
    @DrawableRes icon: Int,
    title: String,
    detail: String?,
    edge: Edge,
    action: Modifier,
    trailing: @Composable () -> Unit = {},
    below: @Composable () -> Unit = {},
) {
    val colors = MaterialTheme.colorScheme
    Column(
        Modifier.fillMaxWidth()
            .clip(RoundedCornerShape(edge.top.dp, edge.top.dp, edge.bottom.dp, edge.bottom.dp))
            .background(colors.surfaceContainerHigh),
    ) {
        Row(
            action.fillMaxWidth().heightIn(min = 72.dp).padding(horizontal = 16.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(
                Modifier.size(44.dp).clip(MaterialShapes.Cookie9Sided.toShape()).background(colors.secondaryContainer),
                contentAlignment = Alignment.Center,
            ) { Icon(painterResource(icon), null, Modifier.size(22.dp), tint = colors.onSecondaryContainer) }
            Column(Modifier.weight(1f).padding(horizontal = 16.dp)) {
                Text(title, style = MaterialTheme.typography.titleMedium, color = colors.onSurface)
                if (!detail.isNullOrEmpty()) Text(detail, style = MaterialTheme.typography.bodyMedium, color = colors.onSurfaceVariant)
            }
            trailing()
        }
        below()
    }
}

@Composable
private fun Entry(@DrawableRes icon: Int, title: String, detail: String?, edge: Edge, onClick: () -> Unit) =
    Item(icon, title, detail, edge, Modifier.clickable(onClick = onClick))

/** Zeile und Schalter sind ein Element, damit TalkBack beides zusammen vorliest. */
@Composable
private fun Toggle(@DrawableRes icon: Int, title: String, edge: Edge, checked: Boolean, onChange: (Boolean) -> Unit) =
    Item(
        icon, title, null, edge, Modifier.toggleable(checked, role = Role.Switch, onValueChange = onChange),
        trailing = { Tick(checked) },
    )

/** Schalter mit Häkchen im Knopf. */
@Composable
private fun Tick(checked: Boolean, onChange: ((Boolean) -> Unit)? = null) = Switch(
    checked, onChange,
    thumbContent = { if (checked) Icon(painterResource(R.drawable.ic_check), null, Modifier.size(SwitchDefaults.IconSize)) },
)

/** Zeigt den gewählten Wert und klappt zum Ändern an Ort und Stelle auf. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun <T> Pick(
    @DrawableRes icon: Int,
    title: String,
    edge: Edge,
    options: List<Pair<T, String>>,
    selected: (T) -> Boolean,
    onSelect: (T) -> Unit,
    hint: String? = null,
) {
    var open by rememberSaveable { mutableStateOf(false) }
    val turn by animateFloatAsState(if (open) 180f else 0f, MaterialTheme.motionScheme.fastSpatialSpec(), label = "arrow")
    val value = options.filter { selected(it.first) }.joinToString { it.second }.ifEmpty { stringResource(R.string.all) }
    Item(
        icon, title, value, edge,
        Modifier.clickable { open = !open }.semantics {
            if (open) collapse { open = false; true } else expand { open = true; true }
        },
        trailing = {
            Icon(painterResource(R.drawable.ic_expand), null, Modifier.rotate(turn), tint = MaterialTheme.colorScheme.onSurfaceVariant)
        },
    ) {
        AnimatedVisibility(open) {
            Column(Modifier.padding(start = 16.dp, end = 16.dp, bottom = 16.dp)) {
                FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    options.forEach { (option, label) ->
                        ToggleButton(selected(option), { onSelect(option) }, Modifier.semantics { role = Role.Checkbox }) { Text(label) }
                    }
                }
                hint?.let {
                    Text(it, Modifier.padding(top = 8.dp), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
        }
    }
}

/** Sieben runde Knöpfe, Montag zuerst; ohne Auswahl läutet der Wecker einmal. */
@Composable
private fun Days(days: Int, content: Color, onChange: (Int) -> Unit) {
    val colors = MaterialTheme.colorScheme
    val locale = LocalConfiguration.current.locales[0]
    Row(Modifier.fillMaxWidth().padding(vertical = 6.dp), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        DayOfWeek.entries.forEachIndexed { i, day ->
            val on = days and (1 shl i) != 0
            val name = day.getDisplayName(TextStyle.FULL, locale)
            Box(
                Modifier.weight(1f).height(48.dp).clip(RoundedCornerShape(if (on) 24.dp else 14.dp))
                    .background(if (on) colors.primary else content.copy(alpha = 0.1f))
                    .toggleable(on, role = Role.Checkbox) { onChange(days xor (1 shl i)) }
                    .semantics { contentDescription = name },
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    day.getDisplayName(TextStyle.SHORT, locale).removeSuffix(".").take(2), Modifier.clearAndSetSemantics {},
                    color = if (on) colors.onPrimary else content, style = MaterialTheme.typography.labelLarge, maxLines = 1,
                )
            }
        }
    }
    if (days == 0) Text(stringResource(R.string.alarm_once), Modifier.padding(bottom = 6.dp), color = content, style = MaterialTheme.typography.bodyMedium)
}

/** Der Wecker als grosse Karte: Zeit antippen zum Stellen. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class, ExperimentalMaterial3Api::class)
@Composable
internal fun AlarmCard(player: PlayerViewModel, repository: Repository, settings: Settings) {
    val context = LocalContext.current
    val colors = MaterialTheme.colorScheme
    var picking by rememberSaveable { mutableStateOf(false) }
    val on = settings.alarmEnabled
    val container by animateColorAsState(if (on) colors.primaryContainer else colors.surfaceContainerHigh, label = "alarm")
    val content = if (on) colors.onPrimaryContainer else colors.onSurface
    val station = repository.station(settings.alarmStation) ?: player.station ?: repository.wakeStation
    Column(
        Modifier.padding(horizontal = 16.dp).fillMaxWidth().clip(RoundedCornerShape(36.dp)).drawBehind { drawRect(container) }
            .padding(start = 20.dp, end = 20.dp, top = 12.dp, bottom = 20.dp),
    ) {
        Row(
            Modifier.fillMaxWidth().heightIn(min = 56.dp).toggleable(on, role = Role.Switch) {
                settings.alarmEnabled = it
                if (!it) Alarm.cancelSnooze(context)
                if (it && settings.alarmStation.isEmpty()) settings.alarmStation = station?.id.orEmpty()
                Alarm.schedule(context)
                if (it) Alarm.askIfNeeded(context)
            },
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(painterResource(R.drawable.ic_alarm), null, tint = content)
            Text(stringResource(R.string.alarm), Modifier.weight(1f).padding(horizontal = 12.dp), style = MaterialTheme.typography.titleLargeEmphasized, color = content)
            Tick(on)
        }
        val change = stringResource(R.string.alarm_time)
        Row(verticalAlignment = Alignment.CenterVertically) {
        Text(
            "%02d:%02d".format(Locale.ROOT, settings.alarmMinutes / 60, settings.alarmMinutes % 60),
            Modifier.clip(RoundedCornerShape(24.dp)).clickable(onClickLabel = change) { picking = true },
            style = MaterialTheme.typography.displayLargeEmphasized.copy(fontSize = 68.sp, lineHeight = 76.sp), color = content,
        )
            AlarmClock(on, Modifier.weight(1f).height(104.dp))
        }
        Days(settings.alarmDays, content) {
            settings.alarmDays = it
            Alarm.schedule(context)
        }
        if (settings.alarmSnooze > System.currentTimeMillis()) {
            FilledTonalButton({ Alarm.cancelSnooze(context) }, Modifier.padding(bottom = 10.dp)) {
                Icon(painterResource(R.drawable.ic_clear), null, Modifier.padding(end = 8.dp).size(18.dp))
                Text(Alarm.snoozeText(context, settings.alarmSnooze))
            }
        }
        Text(stringResource(R.string.alarm_station, station?.name ?: "–"), style = MaterialTheme.typography.titleMedium, color = content)
        Text(stringResource(R.string.alarm_hint), Modifier.padding(top = 2.dp, bottom = 12.dp), style = MaterialTheme.typography.bodyMedium, color = content)
        val current = player.station
        if (current != null && current.id != station?.id) {
            Button(onClick = { settings.alarmStation = current.id }, shapes = ButtonDefaults.shapes()) { Text(stringResource(R.string.alarm_use_current)) }
        }
    }
    if (picking) {
        val state = rememberTimePickerState(settings.alarmMinutes / 60, settings.alarmMinutes % 60, true)
        TimePickerDialog(
            onDismissRequest = { picking = false },
            title = { Text(stringResource(R.string.alarm_time)) },
            confirmButton = {
                TextButton(onClick = {
                    settings.alarmMinutes = state.hour * 60 + state.minute
                    Alarm.schedule(context)
                    picking = false
                }) { Text(stringResource(R.string.save)) }
            },
            dismissButton = { TextButton(onClick = { picking = false }) { Text(stringResource(R.string.cancel)) } },
        ) { TimePicker(state) }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun SettingsScreen(player: PlayerViewModel, repository: Repository, settings: Settings, back: () -> Unit, bottom: Dp, modifier: Modifier) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var reporting by rememberSaveable { mutableStateOf(false) }
    var clearing by remember { mutableStateOf(false) }
    var update by remember { mutableStateOf<UpdateResult?>(null) }
    // Ohne die Erlaubnis von Android meldet die App nichts; der Schalter zeigt, was wirklich gilt.
    var allowed by remember { mutableStateOf(News.allowed(context)) }
    LifecycleResumeEffect(Unit) {
        allowed = News.allowed(context)
        onPauseOrDispose {}
    }
    // Nach zweimal Nein fragt Android nicht mehr; dann hilft nur noch seine eigene Seite.
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted -> if (granted) allowed = true else allow(context) }
    Column(modifier.verticalScroll(rememberScrollState())) {
        IconButton(back, Modifier.padding(start = 8.dp, top = 8.dp)) { Icon(painterResource(R.drawable.ic_arrow_back), stringResource(R.string.back)) }
        Text(
            stringResource(R.string.settings), Modifier.padding(start = 24.dp, top = 4.dp, bottom = 20.dp).semantics { heading() },
            style = MaterialTheme.typography.displaySmallEmphasized, color = MaterialTheme.colorScheme.onSurface,
        )
        repository.newer?.let { AppUpdateCard(it, Modifier.padding(start = 16.dp, end = 16.dp, bottom = 16.dp)) }
        AlarmCard(player, repository, settings)
        Group(stringResource(R.string.section_playback)) {
            Toggle(R.drawable.ic_play, stringResource(R.string.autoplay), Edge.TOP, settings.autoplay) { settings.autoplay = it }
            Toggle(R.drawable.ic_wifi, stringResource(R.string.wifi_only), Edge.MIDDLE, settings.wifiOnly) {
                settings.wifiOnly = it
                News.schedule(context, repository.podcasts)
            }
            Toggle(R.drawable.ic_inbox, stringResource(R.string.news_on), Edge.MIDDLE, settings.news && allowed) { on ->
                settings.news = on
                News.schedule(context, repository.podcasts)
                if (!on || allowed) return@Toggle
                if (Build.VERSION.SDK_INT >= 33) ask.launch(Manifest.permission.POST_NOTIFICATIONS) else allow(context)
            }
            val thrifty = remember(repository.all) { repository.thriftyCount }
            Pick(
                R.drawable.ic_equalizer, stringResource(R.string.quality), Edge.MIDDLE,
                listOf(
                    Quality.AUTO to stringResource(R.string.quality_auto),
                    Quality.HIGH to stringResource(R.string.quality_high),
                    Quality.SAVER to stringResource(R.string.quality_saver),
                ),
                { it == settings.quality }, { settings.quality = it }, stringResource(R.string.quality_hint, thrifty),
            )
            Pick(
                R.drawable.ic_speed, stringResource(R.string.buffer), Edge.BOTTOM,
                listOf(
                    Buffer.FAST to stringResource(R.string.buffer_fast),
                    Buffer.NORMAL to stringResource(R.string.buffer_normal),
                    Buffer.SAFE to stringResource(R.string.buffer_safe),
                ),
                { it == settings.buffer }, { settings.buffer = it }, stringResource(R.string.buffer_hint),
            )
        }
        Group(stringResource(R.string.section_look)) {
            val languages = Build.VERSION.SDK_INT >= 33
            if (languages) Languages(context)
            Pick(
                R.drawable.ic_map, stringResource(R.string.region), if (languages) Edge.MIDDLE else Edge.TOP,
                REGIONS.map { it.first.name to it.second },
                { it == settings.region }, { settings.region = if (settings.region == it) "" else it },
            )
            val genres = remember(repository.all) { repository.all.flatMap { it.genres }.distinct().sorted() }
            Pick(
                R.drawable.ic_music, stringResource(R.string.genres), Edge.BOTTOM, genres.map { it to it },
                { it in settings.genres },
                { settings.genres = if (it in settings.genres) settings.genres - it else settings.genres + it },
            )
        }
        Personal(repository, settings)
        Group(stringResource(R.string.section_catalog)) {
            val state = stringResource(R.string.catalog_state, repository.all.size, repository.built)
            // Ohne eingerichtete Quelle gibt es nichts zu prüfen; neue Sender kommen dann mit der App.
            if (Updater.configured) {
                Toggle(R.drawable.ic_refresh, stringResource(R.string.auto_update), Edge.TOP, settings.autoUpdate) { settings.autoUpdate = it }
                val message = when (update) {
                    UpdateResult.UPDATED -> R.string.update_ok
                    UpdateResult.FAILED -> R.string.update_failed
                    null -> null
                }
                Entry(
                    R.drawable.ic_search, stringResource(R.string.check_now),
                    listOfNotNull(state, message?.let { stringResource(it) }).joinToString("\n"), Edge.MIDDLE,
                ) { scope.launch { update = Updater.run(context) } }
            } else {
                Item(R.drawable.ic_list, state, null, Edge.TOP, Modifier)
            }
            val own = repository.ownCount
            Entry(R.drawable.ic_add, stringResource(R.string.report), null, if (own > 0) Edge.MIDDLE else Edge.BOTTOM) { reporting = true }
            if (own > 0) Entry(R.drawable.ic_delete, stringResource(R.string.remove_custom, own), null, Edge.BOTTOM) { clearing = true }
        }
        Peers()
        Backup(repository)
        Donations(context)
        Group(stringResource(R.string.about)) {
            Entry(R.drawable.ic_shuffle, stringResource(R.string.run_setup), null, Edge.TOP) { settings.onboarded = false }
            Entry(R.drawable.ic_code, stringResource(R.string.github), stringResource(R.string.github_text), Edge.MIDDLE) { browse(context, GITHUB) }
            Item(
                R.drawable.ic_info, "SwissEcho",
                stringResource(R.string.about_text, BuildConfig.VERSION_NAME) + "\n" + stringResource(R.string.map_credit),
                Edge.BOTTOM, Modifier.semantics(mergeDescendants = true) {},
            )
        }
        Spacer(Modifier.height(bottom + 16.dp))
    }
    if (clearing) Confirm(stringResource(R.string.remove_custom, repository.ownCount), stringResource(R.string.cannot_undo), { clearing = false }, onConfirm = repository::clearOwn)
    if (reporting) MissingSheet(player, repository) { reporting = false }
}

/** Öffnet die Seite von Android, auf der man Meldungen der App erlaubt. */
private fun allow(context: Context) {
    context.startActivity(Intent(android.provider.Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(android.provider.Settings.EXTRA_APP_PACKAGE, context.packageName))
}

/** Öffnet die Seite von Android mit allen Erlaubnissen der App. */
private fun openDetails(context: Context) {
    context.startActivity(Intent(android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS, "package:${context.packageName}".toUri()))
}

/** Öffnet den Browser; ohne einen sagt die App es, statt abzustürzen. */
private fun browse(context: Context, link: String) {
    runCatching { context.startActivity(Intent(Intent.ACTION_VIEW, link.toUri())) }
        .onFailure { Toast.makeText(context, R.string.load_failed, Toast.LENGTH_SHORT).show() }
}

/** Beide Wege öffnen, womit man zahlen kann; ohne Lightning-Wallet wird die Adresse kopiert. */
@Composable
private fun Donations(context: Context) = Group(stringResource(R.string.donate)) {
    val support = remember { support() }
    fun copy() {
        context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("Lightning", support.lightning))
        // Ab Android 13 zeigt das System selbst, was kopiert ist.
        if (Build.VERSION.SDK_INT < 33) Toast.makeText(context, R.string.copied, Toast.LENGTH_SHORT).show()
    }
    Text(
        stringResource(R.string.donate_text), Modifier.padding(start = 12.dp, end = 12.dp, bottom = 12.dp),
        style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
    Entry(R.drawable.ic_coffee, "Buy Me a Coffee", support.coffee, Edge.TOP) { browse(context, "https://${support.coffee}") }
    Item(
        R.drawable.ic_bolt, "Lightning", support.lightning, Edge.BOTTOM,
        Modifier.clickable { if (!context.open(Intent(Intent.ACTION_VIEW, "lightning:${support.lightning}".toUri()))) copy() },
        trailing = { IconButton(::copy) { Icon(painterResource(R.drawable.ic_copy), stringResource(R.string.donate_copy)) } },
    )
}

@androidx.annotation.RequiresApi(33)
@Composable
private fun Languages(context: Context) {
    val manager = context.getSystemService(LocaleManager::class.java)
    // Ohne eigene Wahl gilt die Sprache des Geräts.
    val current = LocalConfiguration.current.locales[0].language
    Pick(
        R.drawable.ic_language, stringResource(R.string.language), Edge.TOP,
        listOf("de" to "Deutsch", "fr" to "Français", "it" to "Italiano", "rm" to "Rumantsch", "en" to "English"),
        { it == current }, { manager.applicationLocales = LocaleList.forLanguageTags(it) },
    )
}

/** Rückfrage vor etwas, das sich nicht zurücknehmen lässt. */
@Composable
private fun Confirm(title: String, text: String, close: () -> Unit, @StringRes action: Int = R.string.delete, onConfirm: () -> Unit) = AlertDialog(
    onDismissRequest = close,
    title = { Text(title) },
    text = { Text(text) },
    confirmButton = { TextButton(onClick = { close(); onConfirm() }) { Text(stringResource(action)) } },
    dismissButton = { TextButton(onClick = close) { Text(stringResource(R.string.cancel)) } },
)

/** Persönliche Vorschläge: ausschalten, ansehen, löschen. */
@Composable
private fun Personal(repository: Repository, settings: Settings) {
    val learning = LocalContext.current.learning
    val colors = MaterialTheme.colorScheme
    var open by rememberSaveable { mutableStateOf(false) }
    var clearing by remember { mutableStateOf(false) }
    Group(stringResource(R.string.personal)) {
        Item(
            R.drawable.ic_heart, stringResource(R.string.personal_on), stringResource(R.string.personal_text), Edge.TOP,
            Modifier.toggleable(settings.personal, role = Role.Switch, onValueChange = learning::switch), trailing = { Tick(settings.personal) },
        )
        Item(
            R.drawable.ic_info, stringResource(R.string.personal_view), null, Edge.MIDDLE,
            Modifier.clickable { open = !open }.semantics { if (open) collapse { open = false; true } else expand { open = true; true } },
            trailing = { Icon(painterResource(R.drawable.ic_expand), null, Modifier.rotate(if (open) 180f else 0f), tint = colors.onSurfaceVariant) },
        ) {
            AnimatedVisibility(open) {
                val parts = listOf(R.string.part_morning, R.string.part_day, R.string.part_evening, R.string.part_night)
                val lines = remember(learning.revision, repository.all) {
                    repository.habits().mapNotNull { h -> repository.station(h.station)?.let { h.part.toInt() to listOfNotNull(it.name, h.genre).joinToString(" · ") } }
                }
                val shows = remember(learning.revision) { learning.known.shows(moment()).take(5).joinToString { it.name } }
                val hidden = remember(learning.revision) { listOf(Kind.STATION, Kind.SHOW).flatMap { kind -> learning.hidden(kind).map { kind to it } } }
                Column(Modifier.padding(start = 20.dp, end = 20.dp, bottom = 16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (lines.isEmpty() && shows.isEmpty() && hidden.isEmpty()) Text(stringResource(R.string.personal_empty), color = colors.onSurfaceVariant)
                    lines.forEach { (part, text) -> Learned(stringResource(parts[part]), text) }
                    if (shows.isNotEmpty()) Learned(stringResource(R.string.podcasts_tab), shows)
                    if (hidden.isNotEmpty()) {
                        Text(stringResource(R.string.less_list), color = colors.primary, style = MaterialTheme.typography.labelLarge)
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            hidden.forEach { (kind, known) ->
                                val name = repository.station(known.id)?.name ?: known.name
                                ToggleButton(true, { learning.less(kind, known.id, "", false) }) { Text(name, maxLines = 1, overflow = TextOverflow.Ellipsis) }
                            }
                        }
                    }
                }
            }
        }
        Entry(R.drawable.ic_delete, stringResource(R.string.personal_clear), null, Edge.BOTTOM) { clearing = true }
    }
    if (clearing) Confirm(stringResource(R.string.personal_clear), stringResource(R.string.cannot_undo), { clearing = false }, onConfirm = learning::clear)
}

@Composable
private fun Learned(label: String, text: String) = Column {
    Text(label, color = MaterialTheme.colorScheme.primary, style = MaterialTheme.typography.labelLarge)
    Text(text, color = MaterialTheme.colorScheme.onSurface, style = MaterialTheme.typography.bodyLarge)
}

/** Favoriten und Vorlieben als Datei sichern und zurückholen. */
@Composable
private fun Backup(repository: Repository) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var ok by remember { mutableStateOf<Boolean?>(null) }
    val export = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/json")) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        scope.launch {
            ok = withContext(Dispatchers.IO) {
                runCatching {
                    checkNotNull(context.contentResolver.openOutputStream(uri, "wt"))
                        .use { it.write(repository.exportBackup().encodeToByteArray()) }
                }.isSuccess
            }
        }
    }
    val import = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        scope.launch {
            val text = withContext(Dispatchers.IO) {
                runCatching {
                    checkNotNull(context.contentResolver.openInputStream(uri)).bufferedReader().use { reader ->
                        val buffer = CharArray(1_000_000)
                        var length = 0
                        while (length < buffer.size) {
                            val n = reader.read(buffer, length, buffer.size - length)
                            if (n < 0) break
                            length += n
                        }
                        String(buffer, 0, length)
                    }
                }.getOrNull()
            }
            ok = text != null && repository.importBackup(text)
        }
    }
    Group(stringResource(R.string.backup)) {
        val result = ok?.let { stringResource(if (it) R.string.backup_done else R.string.backup_failed) }
        Entry(R.drawable.ic_save, stringResource(R.string.export_), result ?: stringResource(R.string.backup_text), Edge.TOP) {
            export.launch("swissecho.json")
        }
        // Manche Dateianbieter kennen den JSON-Typ nicht, darum alle Dateien; geprüft wird der Inhalt.
        Entry(R.drawable.ic_restore, stringResource(R.string.import_), null, Edge.BOTTOM) { import.launch(arrayOf("*/*")) }
    }
}

@StringRes
private fun words(trouble: SyncTrouble): Int = when (trouble) {
    SyncTrouble.OFFLINE -> R.string.sync_offline
    SyncTrouble.AWAY -> R.string.sync_away
    SyncTrouble.CLOCK -> R.string.sync_clock
    SyncTrouble.CODE -> R.string.sync_code
    SyncTrouble.PARTED -> R.string.sync_parted
    SyncTrouble.FOREIGN -> R.string.sync_foreign
}

/** Verbundene Computer: antippen gleicht ab, lange drücken trennt. */
@Composable
private fun Peers() {
    val context = LocalContext.current
    val devices = context.devices
    val view = devices.view
    val trouble = view.trouble?.let { stringResource(words(it)) }
    var connecting by rememberSaveable { mutableStateOf(false) }
    var parting by remember { mutableStateOf<SyncDevice?>(null) }
    var choosing by rememberSaveable { mutableStateOf(false) }
    Group(stringResource(R.string.devices)) {
        view.devices.forEachIndexed { i, device ->
            val detail = when {
                view.busy -> stringResource(R.string.syncing)
                view.trading -> stringResource(R.string.sync_trading)
                trouble != null -> trouble
                device.synced == 0L -> stringResource(R.string.synced_never)
                else -> stringResource(R.string.synced, DateUtils.formatDateTime(context, device.synced, DateUtils.FORMAT_SHOW_DATE or DateUtils.FORMAT_SHOW_TIME))
            }
            val part = stringResource(R.string.part)
            Item(
                R.drawable.ic_devices, device.name, detail, if (i == 0) Edge.TOP else Edge.MIDDLE,
                Modifier.combinedClickable(onLongClickLabel = part, onLongClick = { parting = device }, onClick = devices::sync),
            )
        }
        if (view.devices.isEmpty()) {
            Entry(R.drawable.ic_devices, stringResource(R.string.connect_computer), trouble ?: stringResource(R.string.devices_text), Edge.ONLY) { connecting = true }
        } else {
            Entry(R.drawable.ic_check, stringResource(R.string.sync_what), stringResource(R.string.sync_what_text), Edge.MIDDLE) { choosing = true }
            Entry(R.drawable.ic_add, stringResource(R.string.connect_computer), stringResource(R.string.devices_text), Edge.MIDDLE) { connecting = true }
            Item(
                R.drawable.ic_wifi, stringResource(R.string.sync_anywhere), stringResource(R.string.sync_anywhere_text), Edge.BOTTOM,
                Modifier.toggleable(view.anywhere, role = Role.Switch, onValueChange = devices::reach), trailing = { Tick(view.anywhere) },
            )
        }
    }
    if (connecting) ConnectSheet("") { connecting = false }
    if (choosing) SharedSheet { choosing = false }
    parting?.let { device ->
        Confirm(stringResource(R.string.part_title, device.name), stringResource(R.string.part_text), { parting = null }, R.string.part) { devices.part(device.id) }
    }
}

/** Was abgeglichen wird. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun SharedSheet(close: () -> Unit) = ModalBottomSheet(onDismissRequest = close, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
    Column(Modifier.verticalScroll(rememberScrollState()).padding(start = 24.dp, end = 24.dp, bottom = 24.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
        Text(stringResource(R.string.sync_what), Modifier.semantics { heading() }, style = MaterialTheme.typography.headlineSmall)
        Shared(stringResource(R.string.sync_what_text), close)
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun Shared(intro: String, close: () -> Unit) {
    val devices = LocalContext.current.devices
    val now = devices.view.choice
    Text(intro, style = MaterialTheme.typography.bodyLarge)
    Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
        Toggle(R.drawable.ic_heart, stringResource(R.string.sync_stations), Edge.TOP, now.stations) { devices.choose(now.copy(stations = it)) }
        Toggle(R.drawable.ic_bookmark, stringResource(R.string.sync_titles), Edge.MIDDLE, now.titles) { devices.choose(now.copy(titles = it)) }
        Toggle(R.drawable.ic_mic, stringResource(R.string.sync_podcasts), Edge.MIDDLE, now.podcasts) { devices.choose(now.copy(podcasts = it)) }
        Item(
            R.drawable.ic_save, stringResource(R.string.sync_files), stringResource(R.string.sync_files_text), Edge.BOTTOM,
            Modifier.toggleable(now.files, role = Role.Switch) { devices.choose(now.copy(files = it)) }, trailing = { Tick(now.files) },
        )
    }
    Button(close, ButtonDefaults.shapes(), Modifier.fillMaxWidth().height(56.dp)) { Text(stringResource(R.string.finished)) }
}

/** Mit dem Computer verbinden. [link] kommt von ausserhalb der App; ohne ihn liest die Kamera hier den Code. */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
internal fun ConnectSheet(link: String, close: () -> Unit) {
    val context = LocalContext.current
    val colors = MaterialTheme.colorScheme
    val devices = context.devices
    val view = devices.view
    var pasted by rememberSaveable { mutableStateOf("") }
    var started by rememberSaveable { mutableStateOf(false) }
    // Der Link, der gerade gilt; übersteht auch die Fragen von Android.
    var target by rememberSaveable { mutableStateOf(link) }
    val typed = link.ifEmpty { pasted.trim() }
    val camera = remember { link.isEmpty() && context.packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA_ANY) }
    var scanning by rememberSaveable { mutableStateOf(camera && mayUseCamera(context)) }
    var blocked by rememberSaveable { mutableStateOf(false) }
    val before = remember { devices.view.devices.map { it.id } }
    val new = view.devices.firstOrNull { it.id !in before || started && it.synced > 0 && !view.busy && view.trouble == null }
    // Bleibt stehen, auch wenn der nächste Abgleich schon wieder läuft.
    var connected by rememberSaveable { mutableStateOf<String?>(null) }
    LaunchedEffect(new?.name) { if (started && connected == null) connected = new?.name }
    fun join() {
        started = true
        devices.join(target)
    }
    // Wer ablehnt, verbindet sich trotzdem: über das Internet.
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { join() }
    fun connect(to: String) {
        target = to
        if (devices.needsPermission) ask.launch(Manifest.permission.ACCESS_LOCAL_NETWORK) else join()
    }
    val askCamera = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        scanning = granted
        blocked = !granted
    }
    // Zurück aus den Einstellungen von Android gilt vielleicht etwas anderes.
    LifecycleResumeEffect(Unit) {
        val may = mayUseCamera(context)
        if (blocked && may) scanning = true
        if (may) blocked = false else scanning = false
        onPauseOrDispose {}
    }
    ModalBottomSheet(onDismissRequest = close, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Column(
            Modifier.verticalScroll(rememberScrollState()).padding(start = 24.dp, end = 24.dp, bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            connected?.let {
                Text(stringResource(R.string.connected, it), Modifier.semantics { heading() }, style = MaterialTheme.typography.headlineSmall)
                Shared(stringResource(R.string.connected_text), close)
                return@Column
            }
            Text(stringResource(R.string.connect_computer), Modifier.semantics { heading() }, style = MaterialTheme.typography.headlineSmall)
            Text(stringResource(if (link.isEmpty()) R.string.connect_steps else R.string.connect_confirm), style = MaterialTheme.typography.bodyLarge)
            if (scanning) Scanner {
                // Jeder Code gilt nur einmal: Klappt es nicht, braucht es einen neuen und darum einen neuen Anlauf.
                scanning = false
                connect(it)
            }
            if (blocked) Text(stringResource(R.string.connect_blocked), style = MaterialTheme.typography.bodyLarge)
            if (camera && !scanning && !view.busy && typed.isEmpty()) Button(
                // Wer eben Nein gesagt hat, soll nicht dieselbe Frage noch einmal bekommen.
                { if (blocked) openDetails(context) else askCamera.launch(Manifest.permission.CAMERA) },
                ButtonDefaults.shapes(), Modifier.fillMaxWidth().height(56.dp),
            ) { Text(stringResource(R.string.connect_scan)) }
            if (link.isEmpty() && !view.busy) OutlinedTextField(
                pasted, { pasted = it.take(1000) }, Modifier.fillMaxWidth(), label = { Text(stringResource(R.string.connect_paste)) },
                singleLine = true, shape = RoundedCornerShape(20.dp),
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, imeAction = ImeAction.Done),
            )
            if (devices.needsPermission) {
                Text(stringResource(R.string.connect_lan), color = colors.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
            }
            view.trouble?.takeIf { started }?.let { Text(stringResource(words(it)), color = colors.error, style = MaterialTheme.typography.bodyLarge) }
            if (typed.isNotEmpty() || view.busy || !camera) Button(
                { connect(typed) }, ButtonDefaults.shapes(),
                Modifier.fillMaxWidth().height(56.dp), enabled = typed.startsWith(CONNECT_LINK) && !view.busy,
            ) { Text(stringResource(if (view.busy) R.string.syncing else R.string.connect_go)) }
        }
    }
}

/** Ein Sender fehlt: für sich selbst hinzufügen oder auf GitHub für alle vorschlagen. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun MissingSheet(player: PlayerViewModel, repository: Repository, close: () -> Unit) {
    val context = LocalContext.current
    var name by rememberSaveable { mutableStateOf("") }
    var url by rememberSaveable { mutableStateOf("") }
    val named = name.isNotBlank()
    val address = streamAddress(url)
    val added = stringResource(R.string.missing_added, name.trim())
    fun station() = repository.customStation(name.trim(), address)
    ModalBottomSheet(onDismissRequest = close, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Column(
            Modifier.verticalScroll(rememberScrollState()).padding(start = 16.dp, end = 16.dp, bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(stringResource(R.string.report), Modifier.padding(horizontal = 8.dp).semantics { heading() }, style = MaterialTheme.typography.headlineSmall)
            OutlinedTextField(
                name, { name = it.take(80) }, Modifier.fillMaxWidth(),
                label = { Text(stringResource(R.string.station_name)) }, singleLine = true,
                keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Words, imeAction = ImeAction.Next),
            )
            OutlinedTextField(
                url, { url = it.take(500) }, Modifier.fillMaxWidth(),
                label = { Text(stringResource(R.string.station_url)) }, singleLine = true,
                supportingText = { Text(stringResource(R.string.station_url_hint)) },
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, imeAction = ImeAction.Done),
                trailingIcon = if (address.isEmpty()) null else {
                    {
                        IconButton({ player.tryStation(repository.customStation(name.trim().ifEmpty { address }, address)) }) {
                            Icon(painterResource(R.drawable.ic_play), stringResource(R.string.try_station))
                        }
                    }
                },
            )
            Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
                Choice(R.drawable.ic_heart_outline, stringResource(R.string.missing_mine), stringResource(R.string.missing_mine_text), Edge.TOP, named && address.isNotEmpty()) {
                    repository.saveOwn(station())
                    Toast.makeText(context, added, Toast.LENGTH_SHORT).show()
                    close()
                }
                // Den Namen kennt jeder, die Adresse kaum jemand: Zum Vorschlagen genügt er.
                Choice(R.drawable.ic_share, stringResource(R.string.missing_all), stringResource(R.string.missing_all_text), Edge.BOTTOM, named) {
                    val link = reportLink(station().id, name.trim(), address)
                    browse(context, link)
                }
            }
        }
    }
}

/** Ein Weg zur Auswahl; blass, solange noch etwas dafür fehlt. */
@Composable
private fun Choice(@DrawableRes icon: Int, title: String, detail: String, edge: Edge, enabled: Boolean, onClick: () -> Unit) =
    Box(Modifier.alpha(if (enabled) 1f else 0.7f)) {
        Item(icon, title, detail, edge, Modifier.clickable(enabled, role = Role.Button, onClick = onClick))
    }
