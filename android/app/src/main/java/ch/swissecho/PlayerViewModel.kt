package ch.swissecho

import android.app.Application
import android.content.ComponentName
import android.net.Uri
import android.os.Bundle
import android.os.SystemClock
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import androidx.media3.common.MediaItem
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.session.MediaController
import androidx.media3.session.SessionCommand
import androidx.media3.session.SessionToken
import ch.swissecho.playback.CLIP
import ch.swissecho.playback.COMMAND_CAST
import ch.swissecho.playback.COMMAND_EQUALIZER
import ch.swissecho.playback.COMMAND_JUMP
import ch.swissecho.playback.COMMAND_LIVE
import ch.swissecho.playback.COMMAND_RECORD
import ch.swissecho.playback.COMMAND_SLEEP
import ch.swissecho.playback.COMMAND_SNOOZE
import ch.swissecho.playback.EXTRA_ALARM
import ch.swissecho.playback.EXTRA_BLOCKED
import ch.swissecho.playback.EXTRA_CAN_SHIFT
import ch.swissecho.playback.EXTRA_CAST
import ch.swissecho.playback.EXTRA_MINUTES
import ch.swissecho.playback.EXTRA_RECORDING
import ch.swissecho.playback.EXTRA_SECONDS
import ch.swissecho.playback.EXTRA_SHIFT
import ch.swissecho.playback.EXTRA_SINCE
import ch.swissecho.playback.EXTRA_SONG
import ch.swissecho.playback.PlaybackService
import ch.swissecho.playback.REWIND_SECONDS
import ch.swissecho.playback.Speaker
import ch.swissecho.playback.around
import ch.swissecho.playback.toMediaItem
import com.google.common.util.concurrent.MoreExecutors
import kotlinx.coroutines.launch
import uniffi.swissecho.Station

/** Eine Podcast-Folge oder Aufnahme im Player. */
data class Clip(val id: String, val title: String, val source: String, val image: String)

/** Spiegelt den Abspieldienst; überlebt Drehen und Neuaufbau der Oberfläche. */
@androidx.annotation.OptIn(UnstableApi::class)
class PlayerViewModel(application: Application) : AndroidViewModel(application) {
    private val repository = application.repository
    private val settings = application.settings
    private var controller: MediaController? = null
    private var context: List<Station> = emptyList()

    private var current by mutableStateOf(repository.lastStation)

    /** Sender, über den man auf der Drehskala gerade streicht; er spielt erst beim Loslassen. */
    var browsing by mutableStateOf<Station?>(null)

    /** Der angezeigte Sender. */
    val station: Station? get() = browsing ?: current
    var playing by mutableStateOf(false)
        private set
    var buffering by mutableStateOf(false)
        private set
    var title by mutableStateOf("")
        private set
    var failed by mutableStateOf(false)
        private set
    var blocked by mutableStateOf(false)
        private set
    var sleepMinutes by mutableIntStateOf(0)
        private set

    /** Sekunden hinter Live; 0 heisst live. */
    var shift by mutableIntStateOf(0)
        private set
    private var since by mutableLongStateOf(0)
    var canShift by mutableStateOf(false)
        private set

    /** Beginn der laufenden Aufnahme oder 0. */
    var recordingSince by mutableLongStateOf(0)
        private set
    private var song by mutableStateOf("")

    /** Der Wecker läutet gerade. */
    var alarming by mutableStateOf(false)
        private set

    /** Name des Chromecasts, auf dem es spielt; sonst leer. */
    var castName by mutableStateOf("")
        private set

    /** Läuft eine Folge oder Aufnahme statt eines Senders? */
    var clip by mutableStateOf<Clip?>(null)
        private set

    /** Titel, den man sich merken kann. */
    val songTitle: String? get() = if (clip != null || browsing != null) null else current?.let { songOf(it, title) } ?: song.ifEmpty { null }

    /** Was unter dem Sendernamen steht; Eigenwerbung der Sender bleibt weg. */
    val line: String get() = clip?.let { c -> c.source.takeIf { it != c.title }.orEmpty() } ?: songTitle.orEmpty()

    val position: Long get() = controller?.currentPosition?.coerceAtLeast(0) ?: 0
    val duration: Long get() = controller?.duration?.takeIf { it > 0 } ?: 0

    /** Ob der grosse Player offen ist. */
    var expanded by mutableStateOf(false)

    /** Eine Meldung wurde angetippt: Die Oberfläche soll den Posteingang zeigen. */
    var inboxWanted by mutableStateOf(false)

    private var pending: (() -> Unit)? = null

    private val listener = object : Player.Listener {
        override fun onEvents(player: Player, events: Player.Events) = sync(player)
    }

    private val future = MediaController.Builder(
        application, SessionToken(application, ComponentName(application, PlaybackService::class.java)),
    ).setListener(object : MediaController.Listener {
        override fun onExtrasChanged(controller: MediaController, extras: Bundle) {
            read(extras)
        }
    }).buildAsync()

    init {
        future.addListener({
            if (future.isCancelled) return@addListener
            val c = runCatching { future.get() }.getOrNull() ?: return@addListener
            controller = c
            c.addListener(listener)
            read(c.sessionExtras)
            sync(c)
            val action = pending
            pending = null
            if (action != null) action() else if (settings.autoplay && !c.playWhenReady && clip == null) station?.let { play(it) }
        }, MoreExecutors.directExecutor())
        viewModelScope.launch { Updater.runIfDue(application) }
    }

    override fun onCleared() {
        controller?.removeListener(listener)
        MediaController.releaseFuture(future)
    }

    private fun read(extras: Bundle) {
        sleepMinutes = extras.getInt(EXTRA_MINUTES)
        shift = extras.getInt(EXTRA_SHIFT)
        since = extras.getLong(EXTRA_SINCE)
        canShift = extras.getBoolean(EXTRA_CAN_SHIFT)
        recordingSince = extras.getLong(EXTRA_RECORDING)
        song = extras.getString(EXTRA_SONG).orEmpty()
        blocked = extras.getBoolean(EXTRA_BLOCKED)
        alarming = extras.getBoolean(EXTRA_ALARM)
        castName = extras.getString(EXTRA_CAST).orEmpty()
    }

    private fun sync(player: Player) {
        val item = player.currentMediaItem
        clip = item?.takeIf { it.mediaId.startsWith(CLIP) }?.let {
            val data = it.mediaMetadata
            Clip(it.mediaId, data.title?.toString().orEmpty(), data.artist?.toString().orEmpty(), data.artworkUri?.toString().orEmpty())
        }
        player.currentMediaItem?.let { item -> repository.station(item.mediaId)?.let { current = it } }
        playing = player.isPlaying
        buffering = player.playWhenReady && player.playbackState == Player.STATE_BUFFERING
        title = player.mediaMetadata.title?.toString().orEmpty()
        failed = player.playerError != null
    }

    /** Spielt [target]; [list] ist die Liste für "vorheriger" und "nächster". */
    fun play(target: Station, list: List<Station> = repository.suggested()) {
        context = list
        clip = null
        current = target
        browsing = null
        val c = controller
        if (c == null) {
            pending = { play(target, list) }
            return
        }
        val window = around(target, list)
        val items = window.map { MediaItem.Builder().setMediaId(it.id).build() }
        c.setMediaItems(items, window.indexOfFirst { it.id == target.id }.coerceAtLeast(0), 0)
        c.prepare()
        c.play()
    }

    /** Spielt eine noch nicht gespeicherte Adresse probehalber. */
    fun tryStation(target: Station) {
        val c = controller ?: return
        val request = MediaItem.RequestMetadata.Builder().setMediaUri(Uri.parse(target.url)).build()
        c.setMediaItem(MediaItem.Builder().setMediaId(target.name).setRequestMetadata(request).build())
        c.prepare()
        c.play()
    }

    /** Spielt eine Folge oder Aufnahme und öffnet den Player. */
    fun playClip(uri: String, title: String, source: String, image: String, duration: Long = 0, showId: String = "") {
        val c = controller
        if (c == null) {
            pending = { playClip(uri, title, source, image, duration, showId) }
            return
        }
        val entry = Started(uri, title, source, image, duration, showId)
        if (uri.startsWith("http")) repository.rememberStarted(entry)
        expanded = true
        browsing = null
        val item = entry.toMediaItem()
        val id = item.mediaId
        c.setMediaItem(item, repository.position(id))
        c.prepare()
        c.play()
    }

    /** Spielt oder will gleich spielen. */
    private val active: Boolean get() = playing || buffering

    /** Die Adresse des Videos, das gerade den Bildschirm füllt; sonst leer. Bleibt beim Drehen des Handys stehen. */
    var film by mutableStateOf("")
        private set
    private var resume = false

    /** Der Ton wartet, solange das Video läuft, und macht dann dort weiter. */
    fun watch(url: String) {
        resume = active
        controller?.pause()
        film = url
    }

    fun endFilm() {
        film = ""
        if (resume) controller?.play()
    }

    fun seekTo(position: Long) {
        controller?.seekTo(position)
    }

    /** Springt um [seconds] zurück, negativ vor: im Live-Programm wie in einer Folge. */
    fun jump(seconds: Int) {
        val c = controller ?: return
        if (clip != null) {
            c.seekTo((c.currentPosition - seconds * 1000L).coerceIn(0, duration.coerceAtLeast(0)))
        } else {
            c.sendCustomCommand(SessionCommand(COMMAND_JUMP, Bundle.EMPTY), Bundle().apply { putInt(EXTRA_SECONDS, seconds) })
        }
    }

    /** So viele Sekunden lassen sich gerade zurückspulen. */
    fun available(): Int =
        if (!canShift || since == 0L) 0 else ((SystemClock.elapsedRealtime() - since) / 1000).toInt().coerceIn(0, REWIND_SECONDS)

    /** Spielt ab der Stelle [seconds] hinter Live. */
    fun shiftTo(seconds: Int) {
        if (seconds < 3) goLive() else jump(seconds - shift)
    }

    fun goLive() {
        controller?.sendCustomCommand(SessionCommand(COMMAND_LIVE, Bundle.EMPTY), Bundle.EMPTY)
    }

    /** Spielt auf [speaker] weiter; null holt den Ton zurück aufs Handy, dort angehalten. */
    fun castTo(speaker: Speaker?) {
        controller?.sendCustomCommand(SessionCommand(COMMAND_CAST, Bundle.EMPTY), speaker?.bundle() ?: Bundle.EMPTY)
    }

    fun toggleRecording() {
        controller?.sendCustomCommand(SessionCommand(COMMAND_RECORD, Bundle.EMPTY), Bundle.EMPTY)
    }

    fun playSearch(query: String) {
        // "Spiel Musik" ohne Angabe: der letzte Sender.
        val hit = (if (query.isBlank()) station else null)
            ?: repository.search(query, null, null, null).firstOrNull() ?: station ?: return
        play(hit)
    }

    fun toggle() {
        val c = controller
        if (c != null && clip != null) {
            if (playing || buffering) {
                c.pause()
                return
            }
            if (c.playbackState == Player.STATE_ENDED) c.seekTo(0)
            if (c.playbackState == Player.STATE_IDLE) c.prepare()
            c.play()
        } else if (c != null && c.playWhenReady && !failed && c.mediaItemCount > 0) {
            c.pause()
        } else if (c != null && !failed && c.playbackState != Player.STATE_IDLE && c.currentMediaItem?.mediaId == current?.id && browsing == null) {
            // Nach einer Pause geht es dort weiter, wo angehalten wurde.
            c.play()
        } else {
            val target = station ?: repository.suggested().first()
            play(target, context.ifEmpty { repository.suggested() })
        }
    }

    /** Kleiner Schritt wie bei den Folgen: 15 Sekunden zurück oder 30 vor; ein Sender kommt dabei höchstens bis Live. */
    fun skip(direction: Int) {
        val seconds = if (direction < 0) 15 else -30
        if (clip != null) jump(seconds) else shiftTo((shift + seconds).coerceAtMost(available()))
    }

    /** Spielt [target] und öffnet den grossen Player. */
    fun open(target: Station, list: List<Station>) {
        if (clip != null || target.id != station?.id || !(playing || buffering)) play(target, list)
        expanded = true
    }

    /** Ende des Drehens: neuer Sender spielt, beim alten bleibt alles, wie es war. */
    fun settle(target: Station, list: List<Station>) {
        if (clip == null && target.id == current?.id && (playing || buffering)) browsing = null else play(target, list)
    }

    fun surprise() {
        val list = repository.all
        open(list.random(), list)
    }

    fun snooze() {
        controller?.sendCustomCommand(SessionCommand(COMMAND_SNOOZE, Bundle.EMPTY), Bundle.EMPTY)
    }

    /** Stellt den läutenden Wecker ab. */
    fun stopAlarm() {
        controller?.pause()
    }

    fun applyEqualizer() {
        controller?.sendCustomCommand(SessionCommand(COMMAND_EQUALIZER, Bundle.EMPTY), Bundle.EMPTY)
    }

    fun setSleep(minutes: Int) {
        val c = controller?.takeIf { it.playWhenReady } ?: return
        sleepMinutes = minutes
        c.sendCustomCommand(
            SessionCommand(COMMAND_SLEEP, Bundle.EMPTY),
            Bundle().apply { putInt(EXTRA_MINUTES, sleepMinutes) },
        )
    }
}
