package ch.swissecho.playback

import android.content.Context
import android.os.Looper
import android.os.PowerManager
import android.os.SystemClock
import androidx.media3.common.C
import androidx.media3.common.DeviceInfo
import androidx.media3.common.MediaItem
import androidx.media3.common.MimeTypes
import androidx.media3.common.PlaybackException
import androidx.media3.common.PlaybackParameters
import androidx.media3.common.Player
import androidx.media3.common.SimpleBasePlayer
import androidx.media3.common.util.UnstableApi
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture
import kotlin.math.roundToInt
import uniffi.swissecho.CastMedia
import uniffi.swissecho.CastPhase
import uniffi.swissecho.CastStatus

private const val STEPS = 20
private val DEVICE = DeviceInfo.Builder(DeviceInfo.PLAYBACK_TYPE_REMOTE).setMinVolume(0).setMaxVolume(STEPS).build()

/** Was der Chromecast über [item] wissen muss; null, wenn er es nicht selbst holen kann (Aufnahmen auf dem Handy). */
fun castMedia(item: MediaItem, positionMs: Long, speed: Float): CastMedia? {
    val source = item.localConfiguration ?: return null
    val address = source.uri.toString().takeIf { it.startsWith("http") } ?: return null
    val data = item.mediaMetadata
    val clip = item.mediaId.startsWith(CLIP)
    return CastMedia(
        url = address,
        contentType = when (source.mimeType) {
            MimeTypes.APPLICATION_M3U8 -> "application/x-mpegurl"
            MimeTypes.AUDIO_AAC -> "audio/aac"
            else -> "audio/mpeg"
        },
        title = (if (clip) data.title else data.station)?.toString().orEmpty(),
        subtitle = if (clip) data.artist?.toString().orEmpty() else "",
        image = data.artworkUri?.toString()?.takeIf { it.startsWith("http") }.orEmpty(),
        live = !clip,
        position = if (clip) positionMs / 1000.0 else 0.0,
        speed = speed.toDouble(),
    )
}

/** Ein anderes Gerät als Player: Benachrichtigung, Lautstärketasten und Oberfläche merken keinen Unterschied. */
@UnstableApi
class CastOutput(
    context: Context,
    /** Verbindet sich mit dem Gerät. Es meldet seinen Zustand und, wenn das Gespräch zu Ende ist. */
    connect: (onStatus: (CastStatus) -> Unit, onEnd: () -> Unit) -> OutputLink,
    /** Der Ton kommt auch aus dem Handy; dann gelten dessen Lautstärketasten. */
    private val here: Boolean = false,
    /** Das Gespräch ist zu Ende: getrennt, übernommen oder das Gerät ist weg. */
    private val onEnd: () -> Unit,
    /** Diese Aufnahme liegt nur auf dem Handy. */
    private val onUnsupported: () -> Unit,
) : SimpleBasePlayer(Looper.getMainLooper()) {
    private val link = connect(::received, onEnd)

    /** Hält den Kontakt zum Gerät und den Schlaftimer am Leben, solange dort etwas läuft. */
    private val awake = context.getSystemService(PowerManager::class.java)
        .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "SwissEcho:cast").apply { setReferenceCounted(false) }

    private var items = emptyList<MediaItemData>()
    private var index = 0
    private var wanted = false
    private var prepared = false

    /** Hat das Gerät den aktuellen Eintrag schon bekommen? */
    private var loaded = false
    private var ended = false
    private var error: PlaybackException? = null
    private var repeat = Player.REPEAT_MODE_OFF
    private var speed = 1f
    private var volume = 1f
    private var level = STEPS
    private var muted = false
    private var fixedVolume = false
    private var phase = CastPhase.CONNECTING
    private var duration = 0L
    private var position = 0L
    private var positionAt = 0L
    private var reports = 0uL

    private val clip get() = items.getOrNull(index)?.mediaItem?.mediaId?.startsWith(CLIP) == true

    private fun now(): Long =
        if (phase == CastPhase.PLAYING) position + ((SystemClock.elapsedRealtime() - positionAt) * speed).toLong() else position

    private fun place(ms: Long) {
        position = ms
        positionAt = SystemClock.elapsedRealtime()
    }

    private fun received(status: CastStatus) {
        val before = phase
        phase = status.phase
        level = (status.volume * STEPS).roundToInt()
        muted = status.muted
        fixedVolume = status.fixedVolume
        if (loaded) {
            // Ein Herzschlag bringt keine neue Stelle; die alte liesse die Anzeige zurückspringen.
            if (status.reports != reports && status.reports > 0uL) place((status.position * 1000).toLong())
            reports = status.reports
            duration = (status.duration * 1000).toLong()
            // Nur ein Wechsel zählt: Kurz nach "Weiter" meldet das Gerät noch die alte Pause.
            if (phase != before) when (phase) {
                CastPhase.PLAYING -> wanted = true
                CastPhase.PAUSED -> wanted = false
                CastPhase.ENDED -> if (clip) finished() else broken()
                CastPhase.FAILED -> broken()
                // Am Fernseher oder in einer anderen App gestoppt.
                CastPhase.IDLE -> if (before == CastPhase.PLAYING || before == CastPhase.PAUSED) {
                    wanted = false
                    prepared = false
                    loaded = false
                }
                else -> Unit
            }
        }
        update()
        if (phase == CastPhase.CLOSED) onEnd()
    }

    /** Am anderen Gerät läuft [item], auch wenn es hier niemand gewählt hat. Steht es dort still, wartet es auch hier. */
    fun adopt(item: MediaItem, there: CastPhase) {
        val runs = there != CastPhase.IDLE
        if (items.getOrNull(index)?.mediaItem?.mediaId == item.mediaId && (loaded || !runs)) return
        items = listOf(entry(item))
        index = 0
        error = null
        ended = false
        prepared = runs
        loaded = runs
        wanted = there == CastPhase.PLAYING || there == CastPhase.LOADING
        update()
    }

    private fun finished() {
        loaded = false
        if (index < items.lastIndex) {
            index++
            place(0)
            load()
        } else {
            ended = true
        }
    }

    private fun broken() {
        error = PlaybackException("Chromecast", null, PlaybackException.ERROR_CODE_IO_UNSPECIFIED)
        prepared = false
        loaded = false
    }

    /** Schickt den aktuellen Eintrag ans Gerät, sobald er wirklich spielen soll. */
    private fun load() {
        loaded = false
        ended = false
        duration = 0
        val item = items.getOrNull(index)?.mediaItem
        if (!prepared || !wanted || item == null) return
        val media = castMedia(item, position, speed) ?: return onUnsupported()
        loaded = true
        phase = CastPhase.LOADING
        link.load(media)
    }

    private fun update() {
        if (wanted && prepared && !ended) awake.acquire(6 * 3_600_000L) else if (awake.isHeld) awake.release()
        invalidateState()
    }

    override fun getState(): State {
        val seekable = clip
        val length = if (seekable && duration > 0) duration * 1000 else C.TIME_UNSET
        val list = items.mapIndexed { i, item -> if (i == index) item.buildUpon().setDurationUs(length).setIsSeekable(seekable).setIsDynamic(!seekable).build() else item }
        val state = when {
            error != null || !prepared || items.isEmpty() -> Player.STATE_IDLE
            ended -> Player.STATE_ENDED
            wanted && (phase == CastPhase.LOADING || phase == CastPhase.CONNECTING || phase == CastPhase.IDLE) -> Player.STATE_BUFFERING
            else -> Player.STATE_READY
        }
        val moving = state == Player.STATE_READY && wanted && phase == CastPhase.PLAYING
        return State.Builder()
            .setAvailableCommands(if (fixedVolume || here) COMMANDS.buildUpon().removeAll(Player.COMMAND_SET_DEVICE_VOLUME_WITH_FLAGS, Player.COMMAND_ADJUST_DEVICE_VOLUME_WITH_FLAGS).build() else COMMANDS)
            .setPlayWhenReady(wanted, Player.PLAY_WHEN_READY_CHANGE_REASON_USER_REQUEST)
            .setPlaybackState(state)
            .setPlayerError(error)
            .setRepeatMode(repeat)
            .setPlaybackParameters(PlaybackParameters(speed))
            .setSeekBackIncrementMs(15_000)
            .setSeekForwardIncrementMs(30_000)
            .setVolume(volume)
            .setDeviceInfo(if (here) DeviceInfo.UNKNOWN else DEVICE)
            .setDeviceVolume(level.coerceIn(0, STEPS))
            .setIsDeviceMuted(muted)
            .setPlaylist(list)
            .setCurrentMediaItemIndex(if (items.isEmpty()) C.INDEX_UNSET else index)
            .setContentPositionMs(if (moving) PositionSupplier.getExtrapolating(now(), speed) else PositionSupplier.getConstant(now()))
            .build()
    }

    private fun done(): ListenableFuture<*> {
        update()
        return Futures.immediateVoidFuture()
    }

    override fun handleSetPlayWhenReady(playWhenReady: Boolean): ListenableFuture<*> {
        if (wanted == playWhenReady) return done()
        place(now())
        wanted = playWhenReady
        when {
            !playWhenReady -> if (loaded) link.pause()
            loaded -> link.play()
            else -> load()
        }
        return done()
    }

    override fun handlePrepare(): ListenableFuture<*> {
        error = null
        prepared = true
        if (!loaded) load()
        return done()
    }

    override fun handleStop(): ListenableFuture<*> {
        place(now())
        link.stop()
        error = null
        prepared = false
        loaded = false
        return done()
    }

    override fun handleRelease(): ListenableFuture<*> {
        link.close()
        if (awake.isHeld) awake.release()
        return Futures.immediateVoidFuture()
    }

    override fun handleSeek(mediaItemIndex: Int, positionMs: Long, seekCommand: Int): ListenableFuture<*> {
        val target = if (positionMs == C.TIME_UNSET) 0 else positionMs
        val same = mediaItemIndex == index || mediaItemIndex == C.INDEX_UNSET
        if (!same) index = mediaItemIndex
        place(target)
        if (same && loaded) {
            // Ein Live-Programm hat keine Stellen.
            if (clip) link.seek(target / 1000.0)
        } else {
            load()
        }
        return done()
    }

    override fun handleSetMediaItems(mediaItems: List<MediaItem>, startIndex: Int, startPositionMs: Long): ListenableFuture<*> {
        items = mediaItems.map(::entry)
        index = if (startIndex == C.INDEX_UNSET) 0 else startIndex.coerceIn(0, items.lastIndex.coerceAtLeast(0))
        place(if (startPositionMs == C.TIME_UNSET) 0 else startPositionMs)
        load()
        return done()
    }

    override fun handleAddMediaItems(index: Int, mediaItems: List<MediaItem>): ListenableFuture<*> =
        change(items.take(index) + mediaItems.map(::entry) + items.drop(index))

    override fun handleRemoveMediaItems(fromIndex: Int, toIndex: Int): ListenableFuture<*> =
        change(items.take(fromIndex) + items.drop(toIndex))

    override fun handleMoveMediaItems(fromIndex: Int, toIndex: Int, newIndex: Int): ListenableFuture<*> {
        val rest = items.take(fromIndex) + items.drop(toIndex)
        return change(rest.take(newIndex) + items.subList(fromIndex, toIndex) + rest.drop(newIndex))
    }

    override fun handleReplaceMediaItems(fromIndex: Int, toIndex: Int, mediaItems: List<MediaItem>): ListenableFuture<*> =
        change(items.take(fromIndex) + mediaItems.map(::entry) + items.drop(toIndex))

    /** Neue Liste; was läuft, läuft weiter, solange es noch darin steht. */
    private fun change(list: List<MediaItemData>): ListenableFuture<*> {
        val current = items.getOrNull(index)
        items = list
        val at = list.indexOfFirst { it.uid == current?.uid }
        if (at >= 0) {
            index = at
        } else {
            index = index.coerceIn(0, list.lastIndex.coerceAtLeast(0))
            place(0)
            if (list.isEmpty()) link.stop()
            load()
        }
        return done()
    }

    override fun handleSetRepeatMode(repeatMode: Int): ListenableFuture<*> {
        repeat = repeatMode
        return done()
    }

    override fun handleSetPlaybackParameters(playbackParameters: PlaybackParameters): ListenableFuture<*> {
        if (speed != playbackParameters.speed) {
            place(now())
            speed = playbackParameters.speed
            if (loaded && clip) link.speed(speed.toDouble())
        }
        return done()
    }

    /** Für den Schlaftimer gedacht; auf dem Gerät bleibt die Lautstärke, wie sie eingestellt ist. */
    override fun handleSetVolume(volume: Float, volumeOperationType: Int): ListenableFuture<*> {
        this.volume = volume
        return done()
    }

    override fun handleSetDeviceVolume(deviceVolume: Int, flags: Int): ListenableFuture<*> {
        level = deviceVolume.coerceIn(0, STEPS)
        link.volume(level / STEPS.toDouble())
        return done()
    }

    override fun handleIncreaseDeviceVolume(flags: Int) = handleSetDeviceVolume(level + 1, flags)

    override fun handleDecreaseDeviceVolume(flags: Int) = handleSetDeviceVolume(level - 1, flags)

    override fun handleSetDeviceMuted(muted: Boolean, flags: Int): ListenableFuture<*> {
        this.muted = muted
        link.mute(muted)
        return done()
    }

    private var made = 0

    /** Jeder Eintrag bekommt eine eigene Kennung, auch derselbe Sender in einer neuen Liste. */
    private fun entry(item: MediaItem) = MediaItemData.Builder(made++).setMediaItem(item).setMediaMetadata(item.mediaMetadata).build()

    private companion object {
        val COMMANDS: Player.Commands = Player.Commands.Builder().addAll(
            Player.COMMAND_PLAY_PAUSE, Player.COMMAND_PREPARE, Player.COMMAND_STOP, Player.COMMAND_RELEASE,
            Player.COMMAND_SEEK_TO_DEFAULT_POSITION, Player.COMMAND_SEEK_IN_CURRENT_MEDIA_ITEM, Player.COMMAND_SEEK_TO_MEDIA_ITEM,
            Player.COMMAND_SEEK_TO_NEXT, Player.COMMAND_SEEK_TO_NEXT_MEDIA_ITEM,
            Player.COMMAND_SEEK_TO_PREVIOUS, Player.COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM,
            Player.COMMAND_SEEK_BACK, Player.COMMAND_SEEK_FORWARD,
            Player.COMMAND_SET_MEDIA_ITEM, Player.COMMAND_CHANGE_MEDIA_ITEMS, Player.COMMAND_SET_REPEAT_MODE,
            Player.COMMAND_SET_SPEED_AND_PITCH, Player.COMMAND_GET_CURRENT_MEDIA_ITEM, Player.COMMAND_GET_TIMELINE,
            Player.COMMAND_GET_METADATA, Player.COMMAND_GET_VOLUME, Player.COMMAND_SET_VOLUME,
            Player.COMMAND_GET_DEVICE_VOLUME, Player.COMMAND_SET_DEVICE_VOLUME_WITH_FLAGS, Player.COMMAND_ADJUST_DEVICE_VOLUME_WITH_FLAGS,
        ).build()
    }
}
