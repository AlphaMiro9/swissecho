package ch.swissecho.playback

import android.content.ContentUris
import android.content.ContentValues
import android.content.Context
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaFormat
import android.media.MediaMuxer
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.os.ParcelFileDescriptor
import android.provider.MediaStore
import android.os.SystemClock
import android.system.Os
import android.util.Log
import androidx.media3.common.C
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.audio.TeeAudioProcessor
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.TimeUnit
import uniffi.swissecho.SyncFile
import kotlin.concurrent.thread

private const val FOLDER = "SwissEcho"
private const val AAC = MediaFormat.MIMETYPE_AUDIO_AAC

/** Eine gespeicherte Aufnahme. */
data class Recording(val uri: Uri, val name: String, val time: Long, val duration: Long, val file: String = name)

/** Darunter hört eine Aufnahme auf: Die Datei braucht zum Abschliessen noch Platz, sonst wäre alles verloren. */
private const val RESERVE = 20L shl 20

/** Wartet auf den Kodierer, aber nicht ewig. */
internal class Patience(private val millis: Long) {
    private val since = SystemClock.elapsedRealtime()
    val over: Boolean get() = SystemClock.elapsedRealtime() - since > millis
}

internal fun roomToRecord(free: Long) = free > RESERVE

private fun free(file: ParcelFileDescriptor): Long =
    runCatching { Os.fstatvfs(file.fileDescriptor).let { it.f_bavail * it.f_frsize } }.getOrDefault(Long.MAX_VALUE)

/** Zeichen, die in Dateinamen Ärger machen, fallen weg. */
fun recordingName(station: String, time: Date): String {
    val clean = station.replace(Regex("[\\\\/:*?\"<>|\\p{Cntrl}]"), " ").replace(Regex("\\s+"), " ").trim().take(60).ifEmpty { "Radio" }
    return clean + " " + SimpleDateFormat("yyyy-MM-dd HH.mm.ss", Locale.ROOT).format(time)
}

/**
 * Nimmt auf, was gerade zu hören ist, und speichert es als AAC in der Musiksammlung.
 * Der Audio-Thread legt nur Kopien ab; kodiert wird in einem eigenen Thread.
 */
@UnstableApi
class Recorder(private val context: Context, private val onEnd: (saved: Boolean) -> Unit) : TeeAudioProcessor.AudioBufferSink {
    private class Session(val rate: Int, val channels: Int) {
        val queue = ArrayBlockingQueue<ByteArray>(256)

        @Volatile
        var stopping = false
    }

    private var rate = 0
    private var channels = 0
    private var encoding = C.ENCODING_INVALID

    @Volatile
    private var session: Session? = null
    val active: Boolean get() = session != null

    @Synchronized
    override fun flush(sampleRateHz: Int, channelCount: Int, encoding: Int) {
        rate = sampleRateHz
        channels = channelCount
        this.encoding = encoding
        // Eine Datei hat ein festes Format; wechselt es, endet die Aufnahme sauber.
        session?.let { if (it.rate != rate || it.channels != channels) stop() }
    }

    override fun handleBuffer(buffer: ByteBuffer) {
        val s = session ?: return
        if (s.stopping || !buffer.hasRemaining()) return
        val copy = ByteArray(buffer.remaining())
        buffer.asReadOnlyBuffer().order(ByteOrder.nativeOrder()).get(copy)
        // Kommt der Kodierer nicht nach, lieber eine Lücke als stockender Ton.
        s.queue.offer(copy)
    }

    @Synchronized
    fun start(station: String): Boolean {
        if (session != null || rate <= 0 || channels !in 1..2 || encoding != C.ENCODING_PCM_16BIT) return false
        val s = Session(rate, channels)
        val target = runCatching { Target(context, recordingName(station, Date())) }
            .onFailure { Log.w("SwissEcho", "Aufnahme", it) }.getOrNull() ?: return false
        session = s
        thread(name = "Recorder") {
            val saved = runCatching { target.file.use { encode(s, it) } }
                .onFailure { Log.w("SwissEcho", "Aufnahme", it) }.getOrDefault(false)
            target.finish(saved)
            if (session === s) session = null
            onEnd(saved)
        }
        return true
    }

    fun stop() {
        session?.stopping = true
    }

    private fun encode(s: Session, file: ParcelFileDescriptor): Boolean {
        val format = MediaFormat.createAudioFormat(AAC, s.rate, s.channels).apply {
            setInteger(MediaFormat.KEY_AAC_PROFILE, MediaCodecInfo.CodecProfileLevel.AACObjectLC)
            setInteger(MediaFormat.KEY_BIT_RATE, if (s.channels == 1) 96_000 else 160_000)
        }
        val codec = MediaCodec.createEncoderByType(AAC)
        val muxer = MediaMuxer(file.fileDescriptor, MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4)
        var track = -1
        var samples = 0L
        val info = MediaCodec.BufferInfo()
        fun time() = samples * 1_000_000 / s.rate

        /** Schreibt fertige Pakete; mit [end] bis zum letzten. */
        fun drain(end: Boolean) {
            val limit = Patience(5000)
            while (true) {
                // Meldet der Kodierer das Ende nie, zählt, was schon geschrieben ist.
                if (end && limit.over) return
                val index = codec.dequeueOutputBuffer(info, if (end) 10_000 else 0)
                when {
                    index == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED -> {
                        track = muxer.addTrack(codec.outputFormat)
                        muxer.start()
                    }
                    index >= 0 -> {
                        val config = info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG != 0
                        if (info.size > 0 && !config && track >= 0) muxer.writeSampleData(track, codec.getOutputBuffer(index)!!, info)
                        codec.releaseOutputBuffer(index, false)
                        if (info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0) return
                    }
                    index == MediaCodec.INFO_TRY_AGAIN_LATER && !end -> return
                }
            }
        }
        try {
            codec.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
            codec.start()
            var checked = -1L
            while (true) {
                // Alle paar Sekunden Ton genügt; der Speicher füllt sich langsam.
                val part = time() / 5_000_000
                if (part != checked) {
                    checked = part
                    if (!roomToRecord(free(file))) {
                        Log.w("SwissEcho", "Aufnahme endet: Speicher voll")
                        s.stopping = true
                        break
                    }
                }
                val data = s.queue.poll(200, TimeUnit.MILLISECONDS)
                if (data == null) {
                    if (s.stopping) break
                    continue
                }
                var at = 0
                while (at < data.size) {
                    val index = codec.dequeueInputBuffer(10_000)
                    if (index >= 0) {
                        val input = codec.getInputBuffer(index)!!
                        val n = minOf(input.remaining(), data.size - at)
                        input.put(data, at, n)
                        codec.queueInputBuffer(index, 0, n, time(), 0)
                        samples += n / (2 * s.channels)
                        at += n
                    }
                    drain(false)
                }
            }
            val limit = Patience(5000)
            while (!limit.over) {
                val index = codec.dequeueInputBuffer(10_000)
                if (index >= 0) {
                    codec.queueInputBuffer(index, 0, 0, time(), MediaCodec.BUFFER_FLAG_END_OF_STREAM)
                    break
                }
                drain(false)
            }
            drain(true)
            if (track >= 0) muxer.stop()
            return track >= 0 && samples > 0
        } finally {
            runCatching { codec.release() }
            runCatching { muxer.release() }
        }
    }

    /** Zieldatei: ab Android 10 in der Musiksammlung, davor im Ordner der App. */
    private class Target(private val context: Context, name: String, end: String = "m4a") {
        private val uri: Uri?
        private val path: File?
        val file: ParcelFileDescriptor

        init {
            if (Build.VERSION.SDK_INT >= 29) {
                val values = ContentValues().apply {
                    put(MediaStore.Audio.Media.DISPLAY_NAME, "$name.$end")
                    put(MediaStore.Audio.Media.TITLE, name)
                    put(MediaStore.Audio.Media.MIME_TYPE, TYPES.getValue(end))
                    put(MediaStore.Audio.Media.RELATIVE_PATH, "${Environment.DIRECTORY_MUSIC}/$FOLDER")
                    put(MediaStore.Audio.Media.IS_PENDING, 1)
                }
                val collection = MediaStore.Audio.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY)
                uri = checkNotNull(context.contentResolver.insert(collection, values))
                path = null
                file = checkNotNull(context.contentResolver.openFileDescriptor(uri, "rw"))
            } else {
                uri = null
                path = File(checkNotNull(folder(context)), "$name.$end")
                file = ParcelFileDescriptor.open(path, ParcelFileDescriptor.MODE_READ_WRITE or ParcelFileDescriptor.MODE_CREATE)
            }
        }

        fun finish(saved: Boolean) {
            runCatching {
                when {
                    !saved -> if (uri != null) context.contentResolver.delete(uri, null, null) else path?.delete()
                    uri != null && Build.VERSION.SDK_INT >= 29 ->
                        context.contentResolver.update(uri, ContentValues().apply { put(MediaStore.Audio.Media.IS_PENDING, 0) }, null, null)
                }
            }.onFailure { Log.w("SwissEcho", "Aufnahme abschliessen", it) }
        }
    }

    companion object {
        private fun folder(context: Context) = context.getExternalFilesDir(Environment.DIRECTORY_MUSIC)?.apply { mkdirs() }

        /** Der Computer speichert, was der Sender schickt; darum gibt es neben m4a auch andere Endungen. */
        private val TYPES = mapOf(
            "m4a" to "audio/mp4", "aac" to "audio/aac", "mp3" to "audio/mpeg", "ogg" to "audio/ogg", "opus" to "audio/ogg", "flac" to "audio/flac", "ts" to "video/mp2t",
        )
        private val ending = Regex("\\.(${TYPES.keys.joinToString("|")})$")

        /** Eine laufende Aufnahme ist im Verzeichnis noch als unfertig vermerkt und fehlt darum in [list]. */
        fun files(context: Context): List<SyncFile> = list(context).mapNotNull { r ->
            val size = runCatching { context.contentResolver.openFileDescriptor(r.uri, "r")?.use { it.statSize } }.getOrNull() ?: 0
            if (size > 0) SyncFile(r.file, size.toULong(), "", null) else null
        }

        fun open(context: Context, name: String): ParcelFileDescriptor? = runCatching {
            list(context).firstOrNull { it.file == name }?.let { context.contentResolver.openFileDescriptor(it.uri, "r") }
        }.getOrNull()

        /** Eine Aufnahme vom Computer. */
        fun receive(context: Context, name: String, part: File): Boolean {
            val end = name.substringAfterLast('.')
            if (end !in TYPES) return false
            if (list(context).any { it.file == name }) return true
            val target = runCatching { Target(context, name.removeSuffix(".$end"), end) }.onFailure { Log.w("SwissEcho", "Aufnahme vom Computer", it) }.getOrNull() ?: return false
            val done = runCatching {
                ParcelFileDescriptor.AutoCloseOutputStream(target.file).use { out -> part.inputStream().use { it.copyTo(out) } }
            }.onFailure { Log.w("SwissEcho", "Aufnahme vom Computer", it) }.isSuccess
            target.finish(done)
            return done
        }

        /** Alle Aufnahmen, neuste zuerst. Nicht im Hauptthread aufrufen. */
        fun list(context: Context): List<Recording> {
            if (Build.VERSION.SDK_INT < 29) {
                return folder(context)?.listFiles { f -> f.extension in TYPES }.orEmpty()
                    .sortedByDescending { it.lastModified() }
                    .map { Recording(Uri.fromFile(it), it.nameWithoutExtension, it.lastModified(), 0, it.name) }
            }
            val collection = MediaStore.Audio.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY)
            val columns = arrayOf(
                MediaStore.Audio.Media._ID, MediaStore.Audio.Media.DISPLAY_NAME,
                MediaStore.Audio.Media.DATE_ADDED, MediaStore.Audio.Media.DURATION,
            )
            val found = mutableListOf<Recording>()
            context.contentResolver.query(
                collection, columns,
                "${MediaStore.Audio.Media.RELATIVE_PATH} LIKE ? AND ${MediaStore.Audio.Media.OWNER_PACKAGE_NAME} = ?",
                arrayOf("${Environment.DIRECTORY_MUSIC}/$FOLDER/%", context.packageName),
                "${MediaStore.Audio.Media.DATE_ADDED} DESC",
            )?.use { c ->
                while (c.moveToNext()) {
                    found += Recording(
                        ContentUris.withAppendedId(collection, c.getLong(0)),
                        c.getString(1).replace(ending, ""), c.getLong(2) * 1000, c.getLong(3), c.getString(1),
                    )
                }
            }
            return found
        }

        fun delete(context: Context, recording: Recording): Boolean = runCatching {
            if (recording.uri.scheme == "file") File(recording.uri.path!!).delete()
            else context.contentResolver.delete(recording.uri, null, null) > 0
        }.getOrDefault(false)
    }
}
