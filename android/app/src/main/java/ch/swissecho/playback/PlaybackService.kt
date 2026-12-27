package ch.swissecho.playback

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.media.AudioManager
import android.net.Uri
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.os.SystemClock
import android.util.Log
import android.widget.Toast
import androidx.compose.runtime.snapshotFlow
import androidx.core.app.NotificationCompat
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.DeviceInfo
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.MimeTypes
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DefaultDataSource
import androidx.media3.datasource.DefaultHttpDataSource
import androidx.media3.datasource.ResolvingDataSource
import androidx.media3.exoplayer.DefaultLoadControl
import androidx.media3.exoplayer.DefaultRenderersFactory
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.LoadControl
import androidx.media3.exoplayer.audio.AudioSink
import androidx.media3.exoplayer.audio.DefaultAudioSink
import androidx.media3.exoplayer.audio.TeeAudioProcessor
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.session.CommandButton
import androidx.media3.session.DefaultMediaNotificationProvider
import androidx.media3.session.LibraryResult
import androidx.media3.session.MediaLibraryService
import androidx.media3.session.MediaSession
import androidx.media3.session.SessionCommand
import androidx.media3.session.SessionResult
import ch.swissecho.Alarm
import ch.swissecho.Buffer
import ch.swissecho.BuildConfig
import ch.swissecho.Ear
import ch.swissecho.LogoProvider
import ch.swissecho.MainActivity
import ch.swissecho.Programme
import ch.swissecho.Quality
import ch.swissecho.R
import ch.swissecho.RadioWidget
import ch.swissecho.Started
import ch.swissecho.devices
import ch.swissecho.downloads
import ch.swissecho.learning
import ch.swissecho.moment
import ch.swissecho.repository
import ch.swissecho.settings
import ch.swissecho.songOf
import com.google.common.collect.ImmutableList
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture
import java.io.File
import kotlin.math.roundToInt
import kotlinx.coroutines.Job
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch
import uniffi.swissecho.CastMedia
import uniffi.swissecho.CastPhase
import uniffi.swissecho.DuetNow
import uniffi.swissecho.Kind
import uniffi.swissecho.Region
import uniffi.swissecho.Station
import uniffi.swissecho.SyncDuet

const val COMMAND_SLEEP = "ch.swissecho.SLEEP"
const val COMMAND_EQUALIZER = "ch.swissecho.EQUALIZER"
const val COMMAND_JUMP = "ch.swissecho.JUMP"
const val COMMAND_LIVE = "ch.swissecho.LIVE"
const val COMMAND_RECORD = "ch.swissecho.RECORD"
const val COMMAND_FAVORITE = "ch.swissecho.FAVORITE"

/** Schaltet den Schlaftimer von aussen weiter: 30, 60 Minuten, aus. */
const val COMMAND_NAP = "ch.swissecho.NAP"
const val COMMAND_SNOOZE = "ch.swissecho.SNOOZE"

/** Auf den mitgegebenen Chromecast wechseln; ohne Gerät zurück aufs Handy. */
const val COMMAND_CAST = "ch.swissecho.CAST"
const val EXTRA_MINUTES = "minutes"
const val EXTRA_SECONDS = "seconds"
const val EXTRA_SHIFT = "shift"
const val EXTRA_SINCE = "since"
const val EXTRA_CAN_SHIFT = "canShift"
const val EXTRA_RECORDING = "recording"
const val EXTRA_SONG = "song"
const val EXTRA_BLOCKED = "blocked"
const val EXTRA_ALARM = "alarm"

/** Name des Chromecasts, auf dem es gerade spielt; sonst leer. */
const val EXTRA_CAST = "cast"

/** Podcast-Folgen und Aufnahmen tragen diese Kennung vor ihrer Adresse. */
const val CLIP = "clip:"

/** Sender, den das Widget gerade zeigt; genau der soll beim Antippen kommen. */
const val EXTRA_STATION = "station"
const val ACTION_TOGGLE = "ch.swissecho.TOGGLE"
const val ACTION_NEXT = "ch.swissecho.NEXT"
const val ACTION_ALARM = "ch.swissecho.ALARM"
const val ACTION_SNOOZE = "ch.swissecho.SNOOZE"
const val ACTION_ALARM_OFF = "ch.swissecho.ALARM_OFF"

/** Läuft der Sender über den Zwischenspeicher? HLS hat eigene Stücke, Ogg braucht seinen Anfang. */
val Station.shiftable: Boolean get() = !hls && !codec.equals("OGG", ignoreCase = true) && !url.endsWith(".m3u")

@androidx.annotation.OptIn(UnstableApi::class)
fun Station.toMediaItem(address: String = url): MediaItem = MediaItem.Builder()
    .setMediaId(id)
    .setUri(address)
    .setCustomCacheKey(if (shiftable && !address.contains(".m3u")) LIVE_KEY else null)
    .setMimeType(
        when {
            address.substringBefore('?').endsWith(".m3u8") -> MimeTypes.APPLICATION_M3U8
            // Andere Adressen können ein anderes Format haben; der Player erkennt es selbst.
            address != url -> null
            hls -> MimeTypes.APPLICATION_M3U8
            codec.startsWith("AAC", ignoreCase = true) -> MimeTypes.AUDIO_AAC
            codec.equals("MP3", ignoreCase = true) -> MimeTypes.AUDIO_MPEG
            else -> null
        },
    )
    // Der Titel bleibt frei, damit die ICY-Daten des Streams ihn füllen.
    .setMediaMetadata(
        MediaMetadata.Builder()
            .setStation(name)
            .setArtist(name)
            .setArtworkUri(LogoProvider.uri(this))
            .setIsBrowsable(false)
            .setIsPlayable(true)
            .build(),
    )
    .build()

/** Eine Folge, wie sie der Player und das Auto kennen. */
fun Started.toMediaItem(): MediaItem = MediaItem.Builder().setMediaId(CLIP + url)
    .setMediaMetadata(
        MediaMetadata.Builder().setTitle(title).setArtist(show).setIsPlayable(true).setIsBrowsable(false)
            .apply { if (image.isNotEmpty()) setArtworkUri(Uri.parse(image)) }.build(),
    )
    .setRequestMetadata(MediaItem.RequestMetadata.Builder().setMediaUri(Uri.parse(url)).build())
    .build()

private fun MediaItem.playable() = buildUpon().setUri(requestMetadata.mediaUri).build()

private fun browseEntry(id: String, title: String): MediaItem = MediaItem.Builder()
    .setMediaId(id)
    .setMediaMetadata(
        MediaMetadata.Builder().setTitle(title).setIsBrowsable(true).setIsPlayable(false).build(),
    )
    .build()

/** Nächste Stufe des Schlaftimers beim Antippen in der Benachrichtigung. */
fun nextNap(minutes: Int): Int = when (minutes) {
    0 -> 30
    in 1..30 -> 60
    else -> 0
}

/** Lautstärke des Weckers nach [seconds] Sekunden: in 40 Sekunden von leise bis voll. */
fun alarmVolume(seconds: Int): Float = (0.08f + 0.92f * seconds / 40f).coerceIn(0.08f, 1f)

/** Höchstens so viele Nachbarn auf jeder Seite; mehr würde den Start bremsen. */
private const val NEIGHBOURS = 15

/** [station] mit ihren Nachbarn aus [list]. */
fun around(station: Station, list: List<Station>): List<Station> {
    val index = list.indexOfFirst { it.id == station.id }
    if (index < 0) return listOf(station)
    return list.subList((index - NEIGHBOURS).coerceAtLeast(0), (index + NEIGHBOURS + 1).coerceAtMost(list.size))
}

/** Wie viel Ton vor dem Start und nach einem Aussetzer da sein muss; eine neue Einstellung gilt sofort. */
@UnstableApi
private class Supply(private val choice: () -> Buffer) : DefaultLoadControl() {
    override fun shouldStartPlayback(parameters: LoadControl.Parameters): Boolean {
        val (start, rebuffer) = when (choice()) {
            Buffer.FAST -> 400 to 1500
            Buffer.NORMAL -> 1500 to 4000
            Buffer.SAFE -> 4000 to 10_000
        }
        return parameters.bufferedDurationUs >= (if (parameters.rebuffering) rebuffer else start) * 1000L
    }
}

@UnstableApi
class PlaybackService : MediaLibraryService() {
    private var session: MediaLibrarySession? = null
    private lateinit var local: ExoPlayer
    private val handler = Handler(Looper.getMainLooper())
    private var tone: Tone? = null
    private var alarming = false
    private var ringing = false

    /** Zeitpunkt des letzten Senderwechsels, für die Messung der Startzeit. */
    private var requestedAt = 0L

    private lateinit var timeshift: Timeshift
    private lateinit var recorder: Recorder
    private val scope = MainScope()

    /** Sekunden hinter dem Live-Programm. */
    private var shift = 0.0
    private var recordingSince = 0L

    /** Laufender Titel aus der Programmschnittstelle, wenn der Stream keinen mitschickt. */
    private var song = ""
    private var songs: Job? = null
    private val recordLimit = Runnable { recorder.stop() }

    private var sleepLeft = 0
    private var sleepMinutes = 0
    private val sleepStep = object : Runnable {
        override fun run() {
            val player = session?.player ?: return
            sleepLeft -= 1
            if (sleepLeft <= 0) {
                player.pause()
                return
            }
            // In den letzten 30 Sekunden sanft ausblenden.
            if (sleepLeft < 30) player.volume = sleepLeft / 30f
            handler.postDelayed(this, 1000)
        }
    }

    private val ear by lazy {
        // Nur der Wechsel von Sender zu Sender sagt etwas über den Sender.
        Ear(::heard) { from, to -> if (!from.startsWith(CLIP) && !to.startsWith(CLIP)) learning.skipped(from) }
    }

    /** Läuft nur während der Wiedergabe: zählt mit und merkt sich die Stelle, falls Android die App beendet. */
    private val beat = object : Runnable {
        override fun run() {
            val player = session?.player ?: return
            listen(player)
            if (!player.isPlaying) return
            rememberPosition(player.currentMediaItem, player.currentPosition, player.duration)
            handler.postDelayed(this, 15_000)
        }
    }

    private fun listen(player: Player) {
        // Der eingebaute Weckton ist kein Sender und keine Folge.
        val id = player.currentMediaItem?.mediaId?.takeIf { it.startsWith(CLIP) || repository.station(it) != null }
        ear.update(id, player.isPlaying, SystemClock.elapsedRealtime())
    }

    private fun heard(id: String, minutes: Float) {
        if (!id.startsWith(CLIP)) return learning.heard(Kind.STATION, id, "", minutes)
        val entry = repository.started.firstOrNull { CLIP + it.url == id } ?: return
        learning.heard(Kind.SHOW, entry.showId, entry.show, minutes)
    }

    private val alarmFallback = Runnable {
        if (alarming && session?.player?.isPlaying != true) ring()
    }

    private lateinit var network: NetworkWatch

    /** Fehlversuche in Folge und seit wann; bestimmt Wartezeit und Adresse. */
    private var retries = 0
    private var failingSince = 0L
    private var lastId: String? = null

    /** Angehalten, weil nur WLAN erlaubt ist. */
    private var blocked = false
    private val retry = Runnable {
        val player = session?.player ?: return@Runnable
        if (!player.playWhenReady || player.playbackState != Player.STATE_IDLE) return@Runnable
        // Beim ersten Mal dieselbe Adresse, danach reihum die anderen.
        if (retries > 1) station(player)?.let { s ->
            val list = addresses(s, thrifty())
            use(player, list[(retries - 1) % list.size])
        }
        player.prepare()
    }

    /** Wann die Wiedergabe angehalten wurde, 0 während sie läuft. */
    private var pausedAt = 0L

    /** Hält das Gerät wach, solange der Vorrat in der Pause weiterwächst. */
    private val awake by lazy {
        getSystemService(PowerManager::class.java).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "SwissEcho:pause")
            .apply { setReferenceCounted(false) }
    }

    private val pauseLimit = Runnable {
        timeshift.pause()
        publish()
    }

    private val watcher = object : Player.Listener {
        override fun onMediaItemTransition(mediaItem: MediaItem?, reason: Int) {
            // Eine Wiederholung ist nur das Wiederverbinden desselben Senders.
            if (reason == Player.MEDIA_ITEM_TRANSITION_REASON_REPEAT) return
            // Dieselbe Kennung heisst: nur die Adresse des Senders wurde ausgetauscht.
            val same = mediaItem?.mediaId == lastId && reason == Player.MEDIA_ITEM_TRANSITION_REASON_PLAYLIST_CHANGED && swapping
            lastId = mediaItem?.mediaId
            if (!same) session?.player?.let(::changed)
        }

        override fun onEvents(player: Player, events: Player.Events) {
            if (events.contains(Player.EVENT_MEDIA_ITEM_TRANSITION) && !swapping) {
                requestedAt = SystemClock.elapsedRealtime()
                resetRetry()
            }
            swapping = false
            if (player.isPlaying) resetRetry()
            // Der Vorrat zum Zurückspulen beginnt mit dem Abspielen.
            if (events.contains(Player.EVENT_IS_PLAYING_CHANGED)) {
                publish()
                handler.removeCallbacks(beat)
                beat.run()
                if (!player.isPlaying) learning.save()
            }
            if (player.isPlaying && requestedAt > 0) {
                Log.i("SwissEcho", "Startzeit: ${SystemClock.elapsedRealtime() - requestedAt} ms")
                requestedAt = 0
            }
            if (!events.containsAny(
                    Player.EVENT_MEDIA_ITEM_TRANSITION, Player.EVENT_PLAY_WHEN_READY_CHANGED,
                    Player.EVENT_IS_PLAYING_CHANGED,
                )
            ) {
                return
            }
            listen(player)
            val item = player.currentMediaItem
            devices.playing(player.isPlaying, item?.mediaId?.startsWith(CLIP) == true)
            if (item != null && item.mediaId.startsWith(CLIP)) {
                repository.lastClip = item.mediaId.removePrefix(CLIP)
                RadioWidget.refresh(this@PlaybackService, null, player.playWhenReady, item.mediaMetadata.title?.toString())
                return
            }
            val station = item?.let { repository.station(it.mediaId) } ?: return
            // Während des Wecktons wurde ein Sender gewählt: normal weiterspielen.
            if (ringing) endAlarm(keepItem = true)
            if (repository.lastStation?.id != station.id || repository.recent.isEmpty() || repository.lastClip != null) repository.lastStation = station
            RadioWidget.refresh(this@PlaybackService, station, player.playWhenReady)
        }

        override fun onPositionDiscontinuity(old: Player.PositionInfo, new: Player.PositionInfo, reason: Int) {
            if (old.mediaItem?.mediaId != new.mediaItem?.mediaId) rememberPosition(old.mediaItem, old.positionMs, C.TIME_UNSET)
        }

        override fun onPlaybackStateChanged(playbackState: Int) {
            // Zu Ende gehörte Folgen beginnen beim nächsten Mal von vorn.
            if (playbackState == Player.STATE_ENDED) rememberPosition(session?.player?.currentMediaItem, 0, C.TIME_UNSET)
        }

        override fun onMediaMetadataChanged(mediaMetadata: MediaMetadata) {
            val player = session?.player ?: return
            val station = player.currentMediaItem?.let { repository.station(it.mediaId) } ?: return
            mediaMetadata.title?.let { title -> songOf(station, title.toString())?.let { repository.addTitle(station, it) } }
        }

        override fun onPlayerError(error: PlaybackException) {
            Log.w("SwissEcho", "Wiedergabe: ${error.errorCodeName}")
            requestedAt = 0
            val metered = isMetered(error)
            if (metered != blocked) {
                blocked = metered
                publish()
            }
            if (alarming) {
                ring()
                return
            }
            if (failingSince == 0L) failingSince = SystemClock.elapsedRealtime()
            handler.removeCallbacks(retry)
            // Ohne Netz meldet sich die Netzbeobachtung, sobald es wieder da ist.
            if (!network.online) return
            if (metered || !patient()) {
                // Der Player hat aufgegeben: Der Vorrat darf nicht unbemerkt weiterladen.
                timeshift.close()
                return
            }
            val swappable = station(session?.player)?.let { addresses(it, thrifty()).size > 1 } == true
            if (error.errorCode in RETRYABLE || swappable && retries < 2 * MAX_ADDRESSES) {
                // Eine abgelehnte Adresse nochmals zu fragen, bringt nichts: gleich die nächste.
                val refused = swappable && retries == 0 && refused(error)
                if (refused) retries = 1
                handler.postDelayed(retry, if (refused) 0 else retryDelay(retries))
                retries++
            } else {
                timeshift.close()
            }
        }

        override fun onPlayWhenReadyChanged(playWhenReady: Boolean, reason: Int) {
            handler.removeCallbacks(pauseLimit)
            if (awake.isHeld) awake.release()
            val player = session?.player ?: return
            if (playWhenReady) {
                resume(player)
                return
            }
            pausedAt = SystemClock.elapsedRealtime()
            resetRetry()
            recorder.stop()
            songs?.cancel()
            rememberPosition(player.currentMediaItem, player.currentPosition, player.duration)
            val asleep = sleepMinutes > 0 && sleepLeft <= 0
            if (asleep || alarming || timeshift.started == 0L) {
                timeshift.pause()
            } else {
                // Der Sender läuft im Vorrat weiter, damit es nach der Pause genau hier weitergeht.
                awake.acquire(PAUSE_LIMIT)
                handler.postDelayed(pauseLimit, if (network.metered) PAUSE_LIMIT / 3 else PAUSE_LIMIT)
            }
            if (alarming) endAlarm()
            // Wer pausiert, braucht keinen Schlaftimer mehr.
            setSleep(0)
        }
    }

    /** Nach einer Pause: dort weiter, wo angehalten wurde, sonst beim aktuellen Stand. */
    private fun resume(player: Player) {
        val paused = if (pausedAt == 0L) 0 else SystemClock.elapsedRealtime() - pausedAt
        pausedAt = 0
        val station = station(player)
        when {
            station == null || paused == 0L || remote(player) || player.playbackState == Player.STATE_IDLE -> followSongs()
            timeshift.started > 0 -> {
                shift = (shift + paused / 1000.0).let { if (it < 2) 0.0 else it }
                followSongs()
                publish()
            }
            // Ohne Vorrat ist die Verbindung nach längerer Pause abgelaufen.
            timeshift.paused || paused > 10_000 -> goLive()
            else -> followSongs()
        }
    }

    /** Ob sich weiteres Warten lohnt; später käme der Ton unerwartet zurück. */
    private fun patient() = failingSince == 0L || SystemClock.elapsedRealtime() - failingSince < PATIENCE

    /** Wahr, während nur die Adresse des laufenden Senders getauscht wird. */
    private var swapping = false

    /** Lässt den laufenden Sender von [address] kommen. */
    private fun use(player: Player, address: String) {
        val station = station(player) ?: return
        if (player.currentMediaItem?.localConfiguration?.uri.toString() == address) return
        Log.i("SwissEcho", "Andere Adresse")
        swapping = true
        timeshift.close()
        shift = 0.0
        // replaceMediaItem springt beim letzten Eintrag auf den ersten; die ganze Liste neu zu setzen, bleibt beim Sender.
        val index = player.currentMediaItemIndex
        val items = List(player.mediaItemCount) { if (it == index) station.toMediaItem(address) else player.getMediaItemAt(it) }
        player.setMediaItems(items, index, C.TIME_UNSET)
    }

    private fun networkChanged() {
        val player = session?.player ?: return
        if (remote(player) || !network.online) return
        val waiting = player.playWhenReady && player.playbackState == Player.STATE_IDLE && player.playerError != null
        if (waiting) {
            if (blocked && network.metered && settings.wifiOnly || !patient()) return
            retries = 0
            handler.removeCallbacks(retry)
            handler.post(retry)
            return
        }
        val station = station(player) ?: return
        if (network.metered && settings.wifiOnly) {
            // Neu ansetzen; die Datenquelle lehnt die Verbindung jetzt ab.
            timeshift.close()
            if (player.playWhenReady) restart(player) else player.stop()
            return
        }
        // Die passende Qualität; nicht mitten in einer Aufnahme oder beim Nachhören.
        val best = addresses(station, thrifty()).first()
        val main = player.currentMediaItem?.localConfiguration?.uri.toString().let { it == station.url || it == station.low }
        if (main && player.isPlaying && shift < 10 && !recorder.active) {
            use(player, best)
            if (swapping) player.prepare()
        }
    }

    private val musicAttributes = AudioAttributes.Builder()
        .setUsage(C.USAGE_MEDIA)
        .setContentType(C.AUDIO_CONTENT_TYPE_MUSIC)
        .build()

    override fun onCreate() {
        super.onCreate()
        recorder = Recorder(this) { saved -> handler.post { recorded(saved) } }
        val renderers = object : DefaultRenderersFactory(this) {
            override fun buildAudioSink(
                context: Context,
                enableFloatOutput: Boolean,
                enableAudioOutputPlaybackParams: Boolean,
            ): AudioSink = DefaultAudioSink.Builder(context)
                .setAudioProcessors(arrayOf(TeeAudioProcessor(PcmTap), TeeAudioProcessor(recorder)))
                .build()
        }
        // Viele Sender leiten von HTTPS auf HTTP weiter; ohne diese Erlaubnis bleiben sie stumm.
        val http = DefaultHttpDataSource.Factory()
            .setAllowCrossProtocolRedirects(true)
            .setUserAgent("SwissEcho/${BuildConfig.VERSION_NAME}")
            .setConnectTimeoutMs(8000)
            .setReadTimeoutMs(10_000)
        network = NetworkWatch(this, handler, ::networkChanged)
        // Die angehaltene Folge lief inzwischen am Computer weiter.
        devices.onMoved = { id, position ->
            session?.player?.takeIf { !it.isPlaying && it.currentMediaItem?.mediaId == id }?.seekTo(position)
        }
        devices.onTogether = ::together
        devices.onPlayingThere = ::playingThere
        devices.onApart = ::apart
        // Hier kommt jede Verbindung vorbei: App, Wecker, Widget, Kopfhörertaste und Auto.
        val guarded = ResolvingDataSource.Factory(http) { spec ->
            if (settings.wifiOnly && network.metered) throw MeteredException()
            spec
        }
        timeshift = Timeshift(File(cacheDir, "live.bin"), guarded)
        val saved = SavedFirst(downloads::file)
        val sources = LiveOrDirect(timeshift, ResolvingDataSource.Factory(DefaultDataSource.Factory(this, guarded), saved))
        local = ExoPlayer.Builder(this, renderers)
            .setMediaSourceFactory(DefaultMediaSourceFactory(this).setDataSourceFactory(sources).setLoadErrorHandlingPolicy(Decisive))
            .setLoadControl(Supply { settings.buffer })
            .setAudioAttributes(musicAttributes, true)
            .setHandleAudioBecomingNoisy(true)
            .setSeekBackIncrementMs(15_000)
            .setSeekForwardIncrementMs(30_000)
            .setWakeMode(C.WAKE_MODE_NETWORK)
            .build()
        local.audioSessionId = getSystemService(AudioManager::class.java).generateAudioSessionId()
        tone = Tone(local.audioSessionId).also { it.apply(parseGains(settings.equalizer)) }
        local.addListener(watcher)
        val open = PendingIntent.getActivity(
            this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE,
        )
        session = MediaLibrarySession.Builder(this, local, Callback()).setSessionActivity(open).build()
        addSession(session!!)
        scope.launch { snapshotFlow { repository.favorites }.collect { showButtons() } }
        scope.launch { snapshotFlow { settings.speed }.drop(1).collect { session?.player?.let { p -> if (clip(p)) p.setPlaybackSpeed(it / 100f) } } }
        // Beide Einstellungen gelten sofort, auch für den laufenden Sender.
        scope.launch { snapshotFlow { settings.wifiOnly to settings.quality }.drop(1).collect { networkChanged() } }
    }

    /** Herz und Schlaftimer in Benachrichtigung, Sperrbildschirm und Auto; beim Wecken das Schlummern. */
    private fun showButtons() {
        val session = session ?: return
        val station = station(session.player)
        fun button(icon: Int, name: Int, command: String, image: Int) = CommandButton.Builder(icon)
            .setCustomIconResId(image).setDisplayName(getString(name)).setSlots(CommandButton.SLOT_OVERFLOW)
            .setSessionCommand(SessionCommand(command, Bundle.EMPTY)).build()
        val buttons = buildList {
            if (alarming) add(button(CommandButton.ICON_UNDEFINED, R.string.snooze, COMMAND_SNOOZE, R.drawable.ic_moon))
            if (station != null) {
                val liked = station.id in repository.favorites
                add(
                    if (liked) button(CommandButton.ICON_HEART_FILLED, R.string.favorite_remove, COMMAND_FAVORITE, R.drawable.ic_heart)
                    else button(CommandButton.ICON_HEART_UNFILLED, R.string.favorite, COMMAND_FAVORITE, R.drawable.ic_heart_outline),
                )
                if (!alarming) add(
                    button(
                        CommandButton.ICON_UNDEFINED, if (sleepMinutes > 0) R.string.sleep_on else R.string.sleep, COMMAND_NAP,
                        if (sleepMinutes > 0) R.drawable.ic_moon else R.drawable.ic_moon_outline,
                    ),
                )
            }
        }
        session.setMediaButtonPreferences(buttons)
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action?.startsWith("ch.swissecho.") == true && !ownCommand(intent)) {
            refuse(startId)
            return START_NOT_STICKY
        }
        val player = session?.player
        if (player != null) {
            when (intent?.action) {
                ACTION_TOGGLE -> when {
                    player.playWhenReady -> player.pause()
                    station(player) != null && player.playbackState != Player.STATE_IDLE -> player.play()
                    clip(player) -> {
                        if (player.playbackState == Player.STATE_ENDED) player.seekTo(0)
                        player.prepare()
                        player.play()
                    }
                    else -> start(intent.getStringExtra(EXTRA_STATION)?.let(repository::station) ?: repository.lastStation)
                }
                ACTION_NEXT -> {
                    val list = repository.favoriteStations().takeIf { it.size > 1 } ?: repository.suggested()
                    val index = list.indexOfFirst { it.id == repository.lastStation?.id }
                    start(list[(index + 1).mod(list.size)], list)
                }
                ACTION_ALARM -> {
                    if (alarming) endAlarm()
                    // Wecken muss das Handy am Bett, nicht der Lautsprecher im Wohnzimmer.
                    castTo(null)
                    alarming = true
                    // Ein Schlaftimer vom Vorabend soll den Wecker nicht abstellen.
                    setSleep(0)
                    // Weckerlautstärke statt Medienlautstärke, die oft auf null steht.
                    local.setAudioAttributes(
                        AudioAttributes.Builder().setUsage(C.USAGE_ALARM).setContentType(C.AUDIO_CONTENT_TYPE_MUSIC).build(),
                        false,
                    )
                    handler.removeCallbacks(rise)
                    risen = 0
                    rise.run()
                    start(repository.station(settings.alarmStation) ?: repository.lastStation ?: repository.wakeStation)
                    handler.postDelayed(alarmFallback, 20_000)
                    showButtons()
                }
                ACTION_SNOOZE -> snooze()
                ACTION_ALARM_OFF -> if (alarming) player.pause()
            }
        }
        return super.onStartCommand(intent, flags, startId)
    }

    /** Android beendet die App, wenn ein gestarteter Dienst sich nicht meldet; auch ein abgewiesener muss es darum kurz tun. */
    private fun refuse(startId: Int) {
        val id = DefaultMediaNotificationProvider.DEFAULT_NOTIFICATION_ID
        val manager = getSystemService(NotificationManager::class.java)
        val current = manager.activeNotifications.firstOrNull { it.id == id }?.notification
        if (current != null) {
            runCatching { startForeground(id, current) }
            if (session?.player?.isPlaying != true) stopForeground(STOP_FOREGROUND_DETACH)
            return
        }
        val channel = DefaultMediaNotificationProvider.DEFAULT_CHANNEL_ID
        manager.createNotificationChannel(
            NotificationChannel(channel, getString(DefaultMediaNotificationProvider.DEFAULT_CHANNEL_NAME_RESOURCE_ID), NotificationManager.IMPORTANCE_LOW),
        )
        runCatching { startForeground(id, NotificationCompat.Builder(this, channel).setSmallIcon(R.drawable.ic_play).build()) }
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf(startId)
    }

    /** Auf welchem Chromecast oder mit welchem Computer es spielt. */
    private var there = ""

    private fun castTo(target: Speaker?) {
        if (target == null) return move(local, false)
        there = target.name
        move(
            CastOutput(
                this, { onStatus, onEnd -> CastLink(target, onStatus, onEnd) },
                onEnd = {
                    if (session?.player !== local) {
                        Toast.makeText(this, getString(R.string.cast_ended, target.name), Toast.LENGTH_SHORT).show()
                        // Leise weiterwarten, statt unerwartet auf dem Handy loszulegen.
                        move(local, false)
                    }
                },
                onUnsupported = {
                    handler.post {
                        if (session?.player === local) return@post
                        Toast.makeText(this, R.string.cast_unsupported, Toast.LENGTH_SHORT).show()
                        move(local, false)
                    }
                },
            ),
            session?.player?.playWhenReady == true,
        )
    }

    private var duet: DuetLink? = null

    /** Was gerade an den Computer ging. Bis er es spielt, meldet er noch das Alte. */
    private var sent = ""
    private var sentAt = 0L

    /** Spielt mit dem Computer zugleich. */
    private fun together(with: SyncDuet) {
        val old = session?.player ?: return with.end()
        // Wer am Handy anfängt, will hören, was hier läuft; sonst gibt der Computer vor.
        val play = !with.invited() && old.playWhenReady
        lateinit var link: DuetLink
        val output = CastOutput(
            this,
            { onStatus, _ -> DuetLink(this, with, onStatus).also { link = it } },
            here = true,
            onEnd = {},
            onUnsupported = {
                handler.post {
                    Toast.makeText(this, R.string.cast_unsupported, Toast.LENGTH_SHORT).show()
                    move(local, false)
                }
            },
        )
        sent = old.currentMediaItem?.mediaId.orEmpty().takeIf { play }.orEmpty()
        sentAt = SystemClock.elapsedRealtime()
        move(output, play)
        there = with.name()
        duet = link
        publish()
    }

    /** Am Computer hat sich etwas geändert. */
    private fun playingThere(now: DuetNow) {
        val link = duet ?: return
        val output = session?.player as? CastOutput ?: return
        val item = now.media?.let(::itemOf)
        val current = output.currentMediaItem?.mediaId.orEmpty()
        if (current != sent) {
            sent = current
            sentAt = SystemClock.elapsedRealtime()
        }
        val waiting = item?.mediaId != current && output.playWhenReady && SystemClock.elapsedRealtime() - sentAt < 3000
        if (waiting) return
        if (item != null && item.mediaId != current) {
            sent = item.mediaId
            output.adopt(item, now.phase == CastPhase.PLAYING || now.phase == CastPhase.LOADING)
        }
        link.heard(now)
    }

    private fun itemOf(media: CastMedia): MediaItem =
        if (media.live) {
            val known = repository.all.firstOrNull { it.url == media.url || media.url in it.alternates }
            (known ?: repository.customStation(media.title, media.url)).toMediaItem()
        } else {
            Started(media.url, media.title, media.subtitle, media.image, 0).toMediaItem().playable()
        }

    /** Der Computer spielt nicht mehr mit. */
    private fun apart(name: String, failed: Boolean) {
        if (failed) {
            Toast.makeText(this, getString(R.string.duet_failed, name), Toast.LENGTH_LONG).show()
        } else if (duet != null) {
            Toast.makeText(this, getString(R.string.duet_ended, name), Toast.LENGTH_SHORT).show()
            move(local, false)
        }
    }

    /** Übergibt, was gerade läuft, an [next]. */
    private fun move(next: Player, play: Boolean) {
        val session = session ?: return
        val last = session.player
        if (last === next) return
        val items = List(last.mediaItemCount, last::getMediaItemAt)
        val index = last.currentMediaItemIndex
        val position = if (clip(last)) last.currentPosition else C.TIME_UNSET
        rememberPosition(last.currentMediaItem, last.currentPosition, last.duration)
        // Der Vorrat zum Zurückspulen und die Aufnahme gehören zum Stream auf dem Handy.
        recorder.stop()
        handler.removeCallbacks(pauseLimit)
        if (awake.isHeld) awake.release()
        timeshift.close()
        shift = 0.0
        pausedAt = 0
        resetRetry()
        last.removeListener(watcher)
        next.addListener(watcher)
        session.player = next
        if (next === local) {
            there = ""
            duet = null
        }
        if (last === local) {
            last.pause()
            last.stop()
            last.clearMediaItems()
        } else {
            last.release()
        }
        if (items.isNotEmpty()) {
            next.setMediaItems(items, index, position)
            next.playWhenReady = play
            if (play) next.prepare()
        }
        publish()
        showButtons()
    }

    /** Lauter in kleinen Schritten, damit niemand aus dem Schlaf schreckt. */
    private var risen = 0
    private val rise = object : Runnable {
        override fun run() {
            val player = session?.player ?: return
            if (!alarming) return
            player.volume = alarmVolume(risen++)
            if (player.volume < 1f) handler.postDelayed(this, 1000)
        }
    }

    private fun snooze() {
        if (!alarming) return
        Alarm.snooze(this)
        session?.player?.pause()
    }

    private fun start(station: Station?, list: List<Station> = emptyList()) {
        val player = session?.player ?: return
        timeshift.close()
        pausedAt = 0
        val target = station ?: repository.suggested().first()
        val queue = around(target, list.ifEmpty { listFor(target) })
        player.setMediaItems(queue.map(::itemFor), queue.indexOfFirst { it.id == target.id }, C.TIME_UNSET)
        player.prepare()
        player.play()
    }

    /** Liste, in der [station] steht, für "vorheriger" und "nächster": Favoriten, sonst Vorschläge. */
    private fun listFor(station: Station): List<Station> =
        repository.favoriteStations().takeIf { l -> l.size > 1 && l.any { it.id == station.id } } ?: repository.suggested()

    /** Der Sender kommt nicht: mit dem eingebauten Ton trotzdem wecken. */
    private fun ring() {
        val player = session?.player ?: return
        if (ringing) return
        ringing = true
        player.setMediaItem(MediaItem.fromUri("android.resource://$packageName/${R.raw.alarm}"))
        player.prepare()
        player.play()
        // Spätestens nach zehn Minuten ist Schluss.
        handler.postDelayed(alarmLimit, 600_000)
    }

    private val alarmLimit = Runnable { session?.player?.pause() }

    private fun endAlarm(keepItem: Boolean = false) {
        alarming = false
        handler.removeCallbacks(alarmFallback)
        handler.removeCallbacks(alarmLimit)
        handler.removeCallbacks(rise)
        if (ringing) {
            ringing = false
            if (!keepItem) session?.player?.clearMediaItems()
        }
        session?.player?.volume = 1f
        local.setAudioAttributes(musicAttributes, true)
        Alarm.dismissNotice(this)
        showButtons()
        publish()
    }

    private fun itemFor(station: Station) = station.toMediaItem(addresses(station, thrifty()).first())

    private fun thrifty() = when (settings.quality) {
        Quality.HIGH -> false
        Quality.SAVER -> true
        Quality.AUTO -> network.metered
    }

    private fun remote(player: Player) = player.deviceInfo.playbackType == DeviceInfo.PLAYBACK_TYPE_REMOTE

    private fun station(player: Player?) = player?.currentMediaItem?.let { repository.station(it.mediaId) }

    private fun clip(player: Player) = player.currentMediaItem?.mediaId?.startsWith(CLIP) == true

    /** Ein anderer Sender oder eine Folge läuft an. */
    private fun changed(player: Player) {
        val clip = clip(player)
        if (clip && ringing) endAlarm(keepItem = true)
        // Bricht ein Sender ab, verbindet der Player neu, statt zum Nachbarsender zu springen.
        player.repeatMode = if (clip) Player.REPEAT_MODE_OFF else Player.REPEAT_MODE_ONE
        // Ein Live-Programm lässt sich nicht schneller hören.
        player.setPlaybackSpeed(if (clip) settings.speed / 100f else 1f)
        recorder.stop()
        if (player.currentMediaItem?.localConfiguration?.customCacheKey != LIVE_KEY) timeshift.close()
        shift = 0.0
        song = ""
        pausedAt = 0
        blocked = false
        followSongs()
        publish()
        showButtons()
    }

    /** Springt um [seconds] zurück, negativ wieder vor. */
    private fun jump(seconds: Double) {
        val player = session?.player ?: return
        // Eine Aufnahme bleibt am Stück: Zurückspulen mischte alten Ton hinein.
        if (recorder.active) return
        val station = station(player)?.takeIf { it.shiftable && !remote(player) } ?: return
        val moved = timeshift.jump(seconds, player.currentPosition, station.bitrate.toInt()) ?: return
        shift = (shift + moved).let { if (it < 2) 0.0 else it }
        // Neu ansetzen; der Zwischenspeicher liefert ab der neuen Stelle.
        restart(player)
        followSongs()
        publish()
    }

    private fun goLive() {
        val player = session?.player ?: return
        if (!timeshift.live(station(player)?.bitrate?.toInt() ?: 0)) timeshift.close()
        shift = 0.0
        restart(player)
        followSongs()
        publish()
    }

    private fun restart(player: Player) {
        player.stop()
        player.seekToDefaultPosition()
        player.prepare()
    }

    private fun toggleRecording() {
        if (recorder.active) {
            recorder.stop()
            return
        }
        val player = session?.player ?: return
        val station = station(player) ?: return
        if (remote(player) || !player.isPlaying || !recorder.start(station.name)) {
            Toast.makeText(this, R.string.record_failed, Toast.LENGTH_SHORT).show()
            return
        }
        recordingSince = System.currentTimeMillis()
        // Vergessene Aufnahmen sollen den Speicher nicht füllen.
        handler.postDelayed(recordLimit, 3 * 3_600_000L)
        publish()
    }

    private fun recorded(saved: Boolean) {
        handler.removeCallbacks(recordLimit)
        recordingSince = 0
        Toast.makeText(this, if (saved) R.string.record_saved else R.string.record_failed, Toast.LENGTH_SHORT).show()
        publish()
    }

    /** Manche SRF-Streams nennen keine Titel; die Programmschnittstelle schon. */
    private fun followSongs() {
        songs?.cancel()
        val player = session?.player ?: return
        val station = station(player)?.takeIf { it.channel.startsWith("srf:") && player.playWhenReady } ?: return
        songs = scope.launch {
            while (true) {
                // Schickt der Stream selbst einen Titel, ist der genauer.
                val sent = player.mediaMetadata.title?.let { songOf(station, it.toString()) }
                val title = if (shift > 0 || sent != null) "" else Programme.song(station).orEmpty()
                if (title != song) {
                    song = title
                    if (title.isNotEmpty()) repository.addTitle(station, title)
                    publish()
                }
                delay(30_000)
            }
        }
    }

    /** Folgen und Aufnahmen gehen später dort weiter, wo man aufgehört hat. */
    private fun rememberPosition(item: MediaItem?, position: Long, duration: Long) {
        val id = item?.mediaId?.takeIf { it.startsWith(CLIP) } ?: return
        repository.rememberPosition(id, position, duration)
    }

    /** Alles, was die Oberfläche über den Player hinaus wissen muss; auch nach ihrem Neustart. */
    private fun publish() {
        val player = session?.player
        session?.setSessionExtras(
            Bundle().apply {
                putInt(EXTRA_MINUTES, sleepMinutes)
                putInt(EXTRA_SHIFT, shift.roundToInt())
                putLong(EXTRA_SINCE, timeshift.started)
                putBoolean(EXTRA_CAN_SHIFT, station(player)?.shiftable == true && player != null && !remote(player) && !recorder.active)
                putLong(EXTRA_RECORDING, recordingSince)
                putString(EXTRA_SONG, song)
                putBoolean(EXTRA_BLOCKED, blocked)
                putBoolean(EXTRA_ALARM, alarming)
                putString(EXTRA_CAST, there)
            },
        )
    }

    private fun resetRetry() {
        handler.removeCallbacks(retry)
        retries = 0
        failingSince = 0
        if (blocked) {
            blocked = false
            publish()
        }
    }

    private fun setSleep(minutes: Int) {
        handler.removeCallbacks(sleepStep)
        if (!alarming) session?.player?.volume = 1f
        val changed = sleepMinutes != minutes
        sleepLeft = minutes * 60
        sleepMinutes = minutes
        publish()
        if (changed) showButtons()
        if (sleepLeft > 0) handler.postDelayed(sleepStep, 1000)
    }

    override fun onGetSession(controllerInfo: MediaSession.ControllerInfo) = session

    override fun onDestroy() {
        handler.removeCallbacksAndMessages(null)
        scope.cancel()
        session?.player?.let { rememberPosition(it.currentMediaItem, it.currentPosition, it.duration) }
        recorder.stop()
        if (awake.isHeld) awake.release()
        network.release()
        devices.onMoved = null
        devices.onTogether = null
        devices.onPlayingThere = null
        devices.onApart = null
        devices.playing(false, false)
        tone?.release()
        ear.update(null, false, SystemClock.elapsedRealtime())
        learning.save()
        session?.run {
            RadioWidget.rest(this@PlaybackService)
            if (player !== local) player.release()
            local.release()
            release()
        }
        timeshift.close()
        session = null
        super.onDestroy()
    }

    private inner class Callback : MediaLibrarySession.Callback {
        override fun onConnect(session: MediaSession, controller: MediaSession.ControllerInfo): MediaSession.ConnectionResult {
            if (!familiar(this@PlaybackService, controller)) return MediaSession.ConnectionResult.reject()
            val commands = MediaSession.ConnectionResult.DEFAULT_SESSION_AND_LIBRARY_COMMANDS.buildUpon()
                .add(SessionCommand(COMMAND_SLEEP, Bundle.EMPTY))
                .add(SessionCommand(COMMAND_EQUALIZER, Bundle.EMPTY))
                .add(SessionCommand(COMMAND_JUMP, Bundle.EMPTY))
                .add(SessionCommand(COMMAND_LIVE, Bundle.EMPTY))
                .add(SessionCommand(COMMAND_FAVORITE, Bundle.EMPTY))
                .add(SessionCommand(COMMAND_NAP, Bundle.EMPTY))
                .add(SessionCommand(COMMAND_SNOOZE, Bundle.EMPTY))
                .apply {
                    if (controller.packageName == packageName) {
                        add(SessionCommand(COMMAND_RECORD, Bundle.EMPTY))
                        add(SessionCommand(COMMAND_CAST, Bundle.EMPTY))
                    }
                }
                .build()
            return MediaSession.ConnectionResult.AcceptedResultBuilder(session, controller)
                .setAvailableSessionCommands(commands)
                .build()
        }

        override fun onCustomCommand(
            session: MediaSession,
            controller: MediaSession.ControllerInfo,
            customCommand: SessionCommand,
            args: Bundle,
        ): ListenableFuture<SessionResult> {
            when (customCommand.customAction) {
                COMMAND_SLEEP -> setSleep(args.getInt(EXTRA_MINUTES).coerceIn(0, 24 * 60))
                COMMAND_JUMP -> jump(args.getInt(EXTRA_SECONDS).toDouble())
                COMMAND_LIVE -> jump(-shift)
                COMMAND_FAVORITE -> station(session.player)?.let {
                    repository.toggleFavorite(it.id)
                    showButtons()
                }
                COMMAND_NAP -> if (session.player.playWhenReady) setSleep(nextNap(sleepMinutes))
                COMMAND_SNOOZE -> snooze()
                COMMAND_RECORD -> toggleRecording()
                COMMAND_CAST -> castTo(if (args.isEmpty) null else Speaker(args))
                COMMAND_EQUALIZER -> tone?.apply(parseGains(settings.equalizer))
            }
            return Futures.immediateFuture(SessionResult(SessionResult.RESULT_SUCCESS))
        }

        /** Kopfhörertaste, Auto oder System-Mediensteuerung ohne laufende Wiedergabe: letzter Sender. */
        override fun onPlaybackResumption(
            mediaSession: MediaSession,
            controller: MediaSession.ControllerInfo,
            isForPlayback: Boolean,
        ): ListenableFuture<MediaSession.MediaItemsWithStartPosition> {
            // Zuletzt lief eine Folge: dort weiter, statt überraschend mit Radio zu beginnen.
            repository.lastClip?.let { url -> repository.started.firstOrNull { it.url == url } }?.let { entry ->
                return Futures.immediateFuture(clips(listOf(entry.toMediaItem().playable()), 0))
            }
            val station = repository.lastStation ?: repository.suggested().first()
            return Futures.immediateFuture(queue(station, listFor(station)))
        }

        private fun queue(station: Station, list: List<Station>): MediaSession.MediaItemsWithStartPosition {
            val near = around(station, list)
            return MediaSession.MediaItemsWithStartPosition(near.map(::itemFor), near.indexOfFirst { it.id == station.id }, C.TIME_UNSET)
        }


        /** Folgen gehen dort weiter, wo man aufgehört hat. */
        private fun clips(items: List<MediaItem>, index: Int) =
            MediaSession.MediaItemsWithStartPosition(items, index, repository.position(items[index].mediaId))

        /** Zuletzt geöffneter Ordner je Gerät: In ihm blättern "vorheriger" und "nächster". */
        private val folders = mutableMapOf<String, String>()

        /** Das Auto schickt nur den angetippten Sender; seine Nachbarn kommen hier dazu. */
        override fun onSetMediaItems(
            mediaSession: MediaSession,
            controller: MediaSession.ControllerInfo,
            mediaItems: List<MediaItem>,
            startIndex: Int,
            startPositionMs: Long,
        ): ListenableFuture<MediaSession.MediaItemsWithStartPosition> {
            timeshift.close()
            resetRetry()
            val items = mediaItems.mapNotNull { resolve(it, controller) }
            val station = items.singleOrNull()?.let { repository.station(it.mediaId) }
            // Die eigene App öffnet keine Ordner und gibt ihre Nachbarn selbst mit.
            val opened = folders[controller.packageName]
            if (station != null && (opened != null || controller.packageName != packageName)) {
                val folder = stations(opened.orEmpty()).takeIf { l -> l.any { it.id == station.id } }
                return Futures.immediateFuture(queue(station, folder ?: listFor(station)))
            }
            if (controller.packageName != packageName && items.size == 1 && items[0].mediaId.startsWith(CLIP)) return Futures.immediateFuture(clips(items, 0))
            return Futures.immediateFuture(MediaSession.MediaItemsWithStartPosition(items, startIndex, startPositionMs))
        }

        // Steuergeräte schicken nur die ID; die Adresse kommt aus dem Katalog.
        override fun onAddMediaItems(
            mediaSession: MediaSession,
            controller: MediaSession.ControllerInfo,
            mediaItems: List<MediaItem>,
        ): ListenableFuture<List<MediaItem>> {
            // Wer einen Sender wählt, will Live hören, auch wenn es derselbe ist.
            timeshift.close()
            return Futures.immediateFuture(mediaItems.mapNotNull { resolve(it, controller) })
        }

        private fun resolve(item: MediaItem, controller: MediaSession.ControllerInfo): MediaItem? {
            // Adressen gibt nur die eigene App vor; andere wählen aus dem, was ihnen gezeigt wurde.
            if (item.mediaId.startsWith(CLIP)) {
                if (controller.packageName != packageName) return episodes().firstOrNull { it.mediaId == item.mediaId }?.playable()
                return item.takeIf { it.requestMetadata.mediaUri != null }?.playable()
            }
            // Sprachbefehl ("spiele Radio Pilatus"): bester Suchtreffer.
            val query = item.requestMetadata.searchQuery
            val station = if (query == null) {
                // "Testen" eines noch nicht gespeicherten Senders bringt die Adresse mit.
                repository.station(item.mediaId) ?: item.requestMetadata.mediaUri
                    ?.takeIf { controller.packageName == packageName }
                    ?.let { repository.customStation(item.mediaId, it.toString()) }
            } else {
                repository.search(query, null, null, null).firstOrNull()
            }
            return station?.let(::itemFor)
        }

        override fun onGetLibraryRoot(
            session: MediaLibrarySession,
            browser: MediaSession.ControllerInfo,
            params: LibraryParams?,
        ): ListenableFuture<LibraryResult<MediaItem>> =
            Futures.immediateFuture(LibraryResult.ofItem(browseEntry("root", "SwissEcho"), params))

        override fun onGetChildren(
            session: MediaLibrarySession,
            browser: MediaSession.ControllerInfo,
            parentId: String,
            page: Int,
            pageSize: Int,
            params: LibraryParams?,
        ): ListenableFuture<LibraryResult<ImmutableList<MediaItem>>> {
            if (parentId != "root") folders[browser.packageName] = parentId
            val items = when (parentId) {
                "root" -> listOf(
                    browseEntry("fav", getString(R.string.favorites)),
                    browseEntry("recent", getString(R.string.recent)),
                    browseEntry("top", getString(R.string.for_you)),
                    browseEntry("episodes", getString(R.string.podcasts_tab)),
                    browseEntry("de", "Deutschschweiz"),
                    browseEntry("fr", "Romandie"),
                    browseEntry("it", "Svizzera italiana"),
                    browseEntry("rm", "Rumantsch"),
                )
                "episodes" -> episodes()
                else -> stations(parentId).map { it.toMediaItem() }
            }
            val slice = items.drop(page.coerceAtMost(10_000) * pageSize.coerceAtMost(1000)).take(pageSize)
            return Futures.immediateFuture(LibraryResult.ofItemList(ImmutableList.copyOf(slice), params))
        }

        /** Angefangene und geladene Folgen. */
        private fun episodes(): List<MediaItem> =
            (repository.started.filter { repository.position(CLIP + it.url) > 0 } + downloads.all.filter { it.done }.map { it.entry })
                .distinctBy { it.url }.map { it.toMediaItem() }

        private fun stations(folder: String): List<Station> {
            fun region(r: Region) = repository.all.filter { it.region == r }
            return when (folder) {
                "recent" -> repository.recent
                "fav" -> repository.favoriteStations()
                "top" -> repository.forYou(moment(), 100)
                "de" -> region(Region.DE)
                "fr" -> region(Region.FR)
                "it" -> region(Region.IT)
                "rm" -> region(Region.RM)
                else -> emptyList()
            }
        }

        // Suche in Android Auto.
        override fun onSearch(
            session: MediaLibrarySession,
            browser: MediaSession.ControllerInfo,
            query: String,
            params: LibraryParams?,
        ): ListenableFuture<LibraryResult<Void>> {
            session.notifySearchResultChanged(browser, query, hits(query).size, params)
            return Futures.immediateFuture(LibraryResult.ofVoid())
        }

        override fun onGetSearchResult(
            session: MediaLibrarySession,
            browser: MediaSession.ControllerInfo,
            query: String,
            page: Int,
            pageSize: Int,
            params: LibraryParams?,
        ): ListenableFuture<LibraryResult<ImmutableList<MediaItem>>> {
            val slice = hits(query).drop(page.coerceAtMost(100) * pageSize.coerceAtMost(100)).take(pageSize)
            return Futures.immediateFuture(LibraryResult.ofItemList(ImmutableList.copyOf(slice.map { it.toMediaItem() }), params))
        }

        private fun hits(query: String) = repository.search(query, null, null, null).take(50)
    }

    companion object {
        private const val MAX_ADDRESSES = 5

        /** So lange wird auf das Netz gewartet; danach darf Android den Dienst ohnehin beenden. */
        private const val PATIENCE = 10 * 60_000L

        /** So lange läuft der Sender in der Pause weiter; im Mobilnetz ein Drittel davon. */
        private const val PAUSE_LIMIT = 10 * 60_000L
        private val RETRYABLE = setOf(
            PlaybackException.ERROR_CODE_IO_UNSPECIFIED,
            PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_FAILED,
            PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_TIMEOUT,
            PlaybackException.ERROR_CODE_IO_BAD_HTTP_STATUS,
        )
    }
}
