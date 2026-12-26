package ch.swissecho.playback

import android.net.Uri
import android.os.SystemClock
import androidx.media3.common.C
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.BaseDataSource
import androidx.media3.datasource.DataSource
import androidx.media3.datasource.DataSpec
import androidx.media3.datasource.ResolvingDataSource
import androidx.media3.datasource.TransferListener
import java.io.File
import java.io.IOException
import java.io.InterruptedIOException
import java.io.RandomAccessFile
import kotlin.concurrent.thread

/** Kennzeichnet Live-Streams, die über den Zwischenspeicher laufen. */
const val LIVE_KEY = "live"

/** So weit lässt sich zurückspulen. */
const val REWIND_SECONDS = 30 * 60

private const val CAPACITY = 96L shl 20

/** Ausschnitt, aus dem sich das Tempo eines Streams bestimmen lässt: einige Sekunden. */
private const val SAMPLE = 96 shl 10

/** So weit wird höchstens nach dem nächsten Tonpaket gesucht. */
private const val SEARCH = 16 shl 10

/** Ungelesener Vorrat, den ein Server ungebremst liefern darf. */
private const val AHEAD = 1L shl 20

/** Abstand der Titelangaben, wie ihn Radioserver üblicherweise verwenden. */
private const val INTERVAL = 8192

/**
 * Hält die letzten Minuten eines Radiosenders auf dem Gerät. Ein eigener Thread liest den
 * Stream laufend in eine Ringdatei; der Player liest aus ihr und kann darin zurückspringen,
 * ohne dass beim Zuhören eine Lücke entsteht.
 */
@UnstableApi
class Timeshift(private val file: File, private val http: DataSource.Factory, private val limit: Long = CAPACITY) {
    private val lock = Object()
    private var feed: Feed? = null

    private inner class Feed(val url: Uri) {
        val ring = RandomAccessFile(file, "rw").apply { setLength(0) }

        /** Auf vollen Geräten weniger, damit das Radio trotzdem läuft. */
        val capacity = (file.absoluteFile.parentFile!!.usableSpace / 4).coerceIn(minOf(limit, 4L shl 20), limit)
        var headers: Map<String, List<String>> = emptyMap()

        /** Anzahl bisher geschriebener und nächster zu lesender Bytes. */
        var tail = 0L
        var cursor = 0L

        /** Wo das Abspielen zuletzt ansetzte. */
        var opened = 0L
        var pending: Long? = null
        val titles = ArrayDeque<Pair<Long, ByteArray>>()
        val started = SystemClock.elapsedRealtime()

        /** Messpunkt nach dem ersten Schwall, den Server zum schnellen Start schicken. */
        var mark = 0L to 0L
        var source: DataSource? = null
        var running = false
        var ended = false
        var failure: IOException? = null
        var closed = false

        /** Pausiert: nichts mehr laden, der Player darf aber warten. */
        var paused = false

        val head: Long get() = (tail - capacity).coerceAtLeast(0)

        val aac: Boolean get() = headers.entries.any { (key, value) ->
            key.equals("content-type", ignoreCase = true) && value.any { it.contains("aac", ignoreCase = true) }
        }

        /** Kopie von höchstens [count] Bytes ab [from]. */
        fun copy(from: Long, count: Int): ByteArray {
            val out = ByteArray(minOf(count.toLong(), tail - from, capacity).coerceAtLeast(0).toInt())
            var n = 0
            while (n < out.size) {
                val at = (from + n) % capacity
                val part = minOf((out.size - n).toLong(), capacity - at).toInt()
                ring.seek(at)
                ring.readFully(out, n, part)
                n += part
            }
            return out
        }
    }

    fun source(): DataSource = Reader()

    /** Byte pro Sekunde: bei AAC aus dem Ton selbst, sonst gemessen, sobald genug vorliegt, zuletzt nach Angabe des Senders. */
    private fun rate(feed: Feed, fallback: Int): Double {
        if (feed.aac) Adts.rate(feed.copy(maxOf(feed.head, feed.tail - SAMPLE), SAMPLE))?.let { return it }
        val elapsed = SystemClock.elapsedRealtime() - feed.mark.first
        if (feed.mark.first > 0 && elapsed > 15_000) return ((feed.tail - feed.mark.second) * 1000.0 / elapsed).coerceAtLeast(2000.0)
        return (fallback.takeIf { it in 16..512 } ?: 128) * 125.0
    }

    /**
     * Setzt den Leseort um [seconds] zurück (negativ: vor). [played] ist die Zeit seit dem letzten
     * Ansetzen, [bitrate] die Angabe des Senders in kbit/s. Liefert die tatsächlich gesprungenen
     * Sekunden oder null, wenn es nichts zu springen gibt; danach muss der Player neu ansetzen.
     */
    fun jump(seconds: Double, played: Long, bitrate: Int): Double? = synchronized(lock) {
        val f = feed?.takeUnless { it.closed } ?: return null
        val rate = rate(f, bitrate)
        val now = (f.opened + played / 1000.0 * rate).toLong().coerceIn(f.head, f.tail)
        // Am Rand der Ringdatei etwas Abstand lassen, dort wird gerade überschrieben.
        val oldest = if (f.head > 0) f.head + (10 * rate).toLong() else 0
        val first = maxOf(oldest, f.tail - (REWIND_SECONDS * rate).toLong())
        val target = (now - (seconds * rate).toLong()).coerceIn(minOf(first, f.tail), f.tail)
        val moved = (now - target) / rate
        if (kotlin.math.abs(moved) < 1) return null
        f.pending = target
        moved
    }

    /** Springt ans Ende des Vorrats, ohne ihn zu verwerfen; false, wenn neu verbunden werden muss. */
    fun live(bitrate: Int): Boolean = synchronized(lock) {
        val f = feed?.takeIf { it.running && !it.closed && !it.paused } ?: return false
        // Ein paar Sekunden Vorrat, damit der Ton ohne Pause einsetzt.
        f.pending = (f.tail - (4 * rate(f, bitrate)).toLong()).coerceAtLeast(f.head)
        true
    }

    /** Hört auf zu laden, ohne dem Player einen Fehler zu melden. */
    fun pause() = synchronized(lock) { feed?.paused = true }

    /** Beginn des Vorrats auf der Uhr elapsedRealtime, 0 ohne Vorrat. */
    val started: Long get() = synchronized(lock) { feed?.takeUnless { it.closed || it.paused }?.started ?: 0 }

    val paused: Boolean get() = synchronized(lock) { feed?.paused == true }

    fun close() = synchronized(lock) {
        feed?.let(::shut)
        feed = null
    }

    private fun shut(f: Feed) {
        f.closed = true
        f.failure = IOException("Zwischenspeicher geschlossen")
        // Der Netz-Thread endet beim nächsten Paket.
        runCatching { f.ring.setLength(0) }
        runCatching { f.ring.close() }
        lock.notifyAll()
    }

    /** Verbindet [f] und liefert die Quelle; endet die Datei absehbar, ist sie kein Live-Stream. */
    private fun connect(f: Feed): Pair<DataSource, Long> {
        val source = http.createDataSource()
        try {
            val headers = mapOf("Icy-MetaData" to "1")
            val length = source.open(DataSpec.Builder().setUri(f.url).setHttpRequestHeaders(headers).build())
            return source to length
        } catch (e: IOException) {
            runCatching { source.close() }
            throw e
        }
    }

    private fun start(f: Feed, source: DataSource) {
        f.running = true
        f.ended = false
        f.failure = null
        // Neu verbunden wird nur, um zu spielen; sonst endete der Netz-Thread sofort und der Player wartete ewig.
        f.paused = false
        f.source = source
        f.headers = source.responseHeaders
        thread(name = "Timeshift", isDaemon = true) { pump(f, source) }
    }

    /** Netz-Thread: liest bis zum Abbruch und verbindet neu, solange noch Vorrat abgespielt wird. */
    private fun pump(f: Feed, first: DataSource) {
        var source = first
        while (true) {
            val failure = runCatching { copy(f, source) }.exceptionOrNull()
            runCatching { source.close() }
            while (true) {
                synchronized(lock) {
                    // Ohne nennenswerten Vorrat meldet der Player den Abbruch und verbindet selbst neu.
                    if (f.paused) {
                        f.running = false
                        return
                    }
                    if (f.closed || f.tail - f.cursor < (64 shl 10)) {
                        f.running = false
                        f.ended = failure == null
                        f.failure = failure?.let { it as? IOException ?: IOException(it) }
                        lock.notifyAll()
                        return
                    }
                }
                Thread.sleep(2000)
                source = runCatching { connect(f).first }.getOrNull() ?: continue
                break
            }
        }
    }

    private fun copy(f: Feed, source: DataSource) {
        val interval = source.responseHeaders.entries.firstOrNull { it.key.equals("icy-metaint", ignoreCase = true) }
            ?.value?.firstOrNull()?.trim()?.toIntOrNull()?.takeIf { it > 0 }
        // Manche Server schicken weit schneller, als man hört. Ihre Angabe in kbit/s begrenzt das Tempo.
        val named = source.responseHeaders.entries.firstOrNull { it.key.equals("icy-br", ignoreCase = true) }
            ?.value?.firstOrNull()?.substringBefore(',')?.trim()?.toIntOrNull()?.takeIf { it in 16..5000 }
        // Ohne Angabe gilt, was MP3 und AAC höchstens brauchen; verlustfreie Sender brauchen mehr.
        val lossy = source.responseHeaders.entries.any { (key, value) ->
            key.equals("content-type", ignoreCase = true) && value.any { v -> listOf("mpeg", "aac", "mp3").any { v.contains(it, ignoreCase = true) } }
        }
        val pace = (named ?: if (lossy) 512 else 2000) * 125 * 1.25
        val (since, base) = synchronized(lock) { SystemClock.elapsedRealtime() to f.tail }
        val buffer = ByteArray(8192)
        var left = interval ?: Int.MAX_VALUE
        fun exactly(count: Int): ByteArray? {
            val out = ByteArray(count)
            var n = 0
            while (n < count) {
                val read = source.read(out, n, count - n)
                if (read < 0) return null
                n += read
            }
            return out
        }
        while (true) {
            if (left == 0) {
                val size = (exactly(1) ?: return)[0].toInt() and 0xFF
                if (size > 0) {
                    val block = exactly(size * 16) ?: return
                    synchronized(lock) {
                        f.titles.addLast(f.tail to block)
                        while (f.titles.size > 1 && f.titles[1].first <= f.head) f.titles.removeFirst()
                    }
                }
                left = interval!!
            }
            val n = source.read(buffer, 0, minOf(buffer.size, left))
            if (n < 0) return
            if (interval != null) left -= n
            synchronized(lock) {
                if (f.closed || f.paused) throw IOException("geschlossen")
                val at = f.tail % f.capacity
                val fits = minOf(n.toLong(), f.capacity - at).toInt()
                f.ring.seek(at)
                f.ring.write(buffer, 0, fits)
                if (fits < n) {
                    f.ring.seek(0)
                    f.ring.write(buffer, fits, n - fits)
                }
                f.tail += n
                val now = SystemClock.elapsedRealtime()
                if (f.mark.first == 0L && now - f.started > 6000) f.mark = now to f.tail
                lock.notifyAll()
                // Warten bremst den Server; was der Player bald braucht, kommt trotzdem sofort.
                while (!f.closed && !f.paused && f.tail - f.cursor > AHEAD &&
                    f.tail - base > AHEAD + (SystemClock.elapsedRealtime() - since) / 1000.0 * pace
                ) lock.wait(250)
            }
        }
    }

    private inner class Reader : BaseDataSource(true) {
        private var feed: Feed? = null

        /** Endliche Datei: ohne Zwischenspeicher direkt lesen. */
        private var direct: DataSource? = null
        private var headers: Map<String, List<String>> = emptyMap()
        private var titled = false
        private var aligned = false
        private var untilTitle = INTERVAL
        private var sent: ByteArray? = null
        private var extra = ByteArray(0)
        private var extraAt = 0

        override fun open(dataSpec: DataSpec): Long {
            transferInitializing(dataSpec)
            val f = synchronized(lock) {
                val current = this@Timeshift.feed
                if (current != null && !current.closed && current.url == dataSpec.uri) {
                    current
                } else {
                    current?.let(::shut)
                    Feed(dataSpec.uri).also { this@Timeshift.feed = it }
                }
            }
            if (!synchronized(lock) { f.running }) {
                val (source, length) = connect(f)
                if (length != C.LENGTH_UNSET.toLong()) {
                    close()
                    synchronized(lock) { if (this@Timeshift.feed === f) this@Timeshift.close() }
                    direct = source
                    headers = source.responseHeaders
                    // Titelangaben stecken nur in Live-Streams.
                    transferStarted(dataSpec)
                    return length
                }
                synchronized(lock) {
                    if (f.closed) {
                        runCatching { source.close() }
                        throw IOException("geschlossen")
                    }
                    start(f, source)
                }
            }
            synchronized(lock) {
                f.cursor = (f.pending ?: f.cursor).coerceIn(f.head, f.tail)
                f.pending = null
                f.opened = f.cursor
                titled = f.headers.keys.any { it.equals("icy-metaint", ignoreCase = true) }
                headers = buildMap {
                    f.headers.forEach { (key, value) -> if (key != null) put(key.lowercase(), value) }
                    if (titled) put("icy-metaint", listOf(INTERVAL.toString()))
                }
            }
            feed = f
            transferStarted(dataSpec)
            return C.LENGTH_UNSET.toLong()
        }

        override fun read(buffer: ByteArray, offset: Int, length: Int): Int {
            if (length == 0) return 0
            direct?.let { return it.read(buffer, offset, length) }
            val f = feed ?: throw IOException("nicht geöffnet")
            if (!aligned) align(f)
            if (titled && untilTitle == 0) {
                extra = nextTitle(f)
                extraAt = 0
                untilTitle = INTERVAL
            }
            if (extraAt < extra.size) {
                val n = minOf(length, extra.size - extraAt)
                extra.copyInto(buffer, offset, extraAt, extraAt + n)
                extraAt += n
                return n
            }
            synchronized(lock) {
                while (f.cursor >= f.tail) {
                    f.failure?.let { throw it }
                    if (f.ended) return C.RESULT_END_OF_INPUT
                    await()
                }
                if (f.closed) throw IOException("geschlossen")
                if (f.cursor < f.head) f.cursor = f.head
                val at = f.cursor % f.capacity
                val n = minOf(length.toLong(), f.tail - f.cursor, f.capacity - at, untilTitle.toLong()).toInt()
                f.ring.seek(at)
                f.ring.readFully(buffer, offset, n)
                f.cursor += n
                if (titled) untilTitle -= n
                bytesTransferred(n)
                return n
            }
        }

        /** Setzt den Anfang auf ein ganzes Tonpaket; nach einem Sprung liegt er fast immer mittendrin. */
        private fun align(f: Feed) = synchronized(lock) {
            while (f.aac && !f.closed) {
                f.cursor = maxOf(f.cursor, f.head)
                val data = f.copy(f.cursor, SEARCH)
                val start = Adts.start(data)
                if (start > 0) f.cursor += start
                if (start >= 0 || data.size >= SEARCH || f.ended || f.failure != null) break
                await()
            }
            aligned = true
        }

        private fun await() = try {
            lock.wait()
        } catch (_: InterruptedException) {
            Thread.currentThread().interrupt()
            throw InterruptedIOException()
        }

        /** Längenbyte und Titel, der an dieser Stelle galt; ein leerer Block heisst "unverändert". */
        private fun nextTitle(f: Feed): ByteArray = synchronized(lock) {
            val title = f.titles.lastOrNull { it.first <= f.cursor }?.second
            if (title == null || title === sent) return byteArrayOf(0)
            sent = title
            byteArrayOf((title.size / 16).toByte()) + title
        }

        override fun getUri(): Uri? = direct?.uri ?: feed?.url
        override fun getResponseHeaders(): Map<String, List<String>> = headers

        override fun close() {
            // Der Netz-Thread läuft weiter, damit beim Springen nichts verloren geht.
            if (feed != null || direct != null) transferEnded()
            feed = null
            runCatching { direct?.close() }
            direct = null
        }
    }
}

/**
 * Spielt eine heruntergeladene Folge vom Gerät. Ihre Adresse bleibt die aus dem Netz, darum stimmen
 * die gemerkte Stelle und Chromecast. Entschieden wird nur am Anfang: Wird der Download mitten in
 * der Folge fertig, kommt der Rest aus derselben Quelle wie der Anfang.
 */
@UnstableApi
class SavedFirst(private val find: (String) -> File?) : ResolvingDataSource.Resolver {
    private var choice: Pair<Uri, File?>? = null

    @Synchronized
    override fun resolveDataSpec(dataSpec: DataSpec): DataSpec {
        if (dataSpec.uri.scheme?.startsWith("http") != true) return dataSpec
        val made = choice?.takeIf { it.first == dataSpec.uri && dataSpec.position > 0 && it.second?.exists() != false }
            ?: (dataSpec.uri to find(dataSpec.uri.toString())).also { choice = it }
        return made.second?.let { dataSpec.withUri(Uri.fromFile(it)) } ?: dataSpec
    }
}

/** Leitet Live-Streams über den Zwischenspeicher, alles andere direkt zur Quelle. */
@UnstableApi
class LiveOrDirect(private val timeshift: Timeshift, private val other: DataSource.Factory) : DataSource.Factory {
    override fun createDataSource(): DataSource = object : DataSource {
        private val listeners = mutableListOf<TransferListener>()
        private var active: DataSource? = null

        override fun addTransferListener(transferListener: TransferListener) {
            listeners += transferListener
        }

        override fun open(dataSpec: DataSpec): Long {
            val source = if (dataSpec.key == LIVE_KEY) timeshift.source() else other.createDataSource()
            listeners.forEach(source::addTransferListener)
            active = source
            return source.open(dataSpec)
        }

        override fun read(buffer: ByteArray, offset: Int, length: Int) = active!!.read(buffer, offset, length)
        override fun getUri(): Uri? = active?.uri
        override fun getResponseHeaders(): Map<String, List<String>> = active?.responseHeaders ?: emptyMap()
        override fun close() {
            val source = active
            active = null
            source?.close()
        }
    }
}
