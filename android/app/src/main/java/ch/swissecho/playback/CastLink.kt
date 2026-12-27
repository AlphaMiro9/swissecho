package ch.swissecho.playback

import android.annotation.SuppressLint
import android.net.Network
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.util.Log
import androidx.core.os.BundleCompat
import java.io.IOException
import java.net.InetSocketAddress
import java.net.Socket
import java.security.SecureRandom
import java.security.cert.X509Certificate
import java.util.concurrent.Executors
import java.util.concurrent.RejectedExecutionException
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLSocket
import javax.net.ssl.X509TrustManager
import kotlin.concurrent.thread
import uniffi.swissecho.CastMedia
import uniffi.swissecho.CastPhase
import uniffi.swissecho.CastStatus
import uniffi.swissecho.CastTalk

/** Ein Chromecast im Heimnetz. */
data class Speaker(val name: String, val host: String, val port: Int, val network: Network? = null) {
    constructor(from: Bundle) : this(
        from.getString("name").orEmpty(), from.getString("host").orEmpty(), from.getInt("port"),
        BundleCompat.getParcelable(from, "network", Network::class.java),
    )

    fun bundle() = Bundle().apply {
        putString("name", name)
        putString("host", host)
        putInt("port", port)
        putParcelable("network", network)
    }
}

/** Das Gerät hinter einem [CastOutput]: Es holt oder liefert den Ton und tut, was gesagt wird. */
interface OutputLink {
    fun load(media: CastMedia)
    fun play()
    fun pause()
    fun stop()
    fun seek(seconds: Double)
    fun speed(rate: Double)
    fun volume(level: Double)
    fun mute(muted: Boolean)
    fun close()
}

/**
 * Verbindung zu einem Chromecast. Das Gespräch selbst führt der Rust-Kern; hier werden nur Bytes getragen. Nach einem
 * Aussetzer im WLAN verbindet sie sich neu und setzt fort, was auf dem Gerät noch läuft.
 */
class CastLink(private val speaker: Speaker, private val onStatus: (CastStatus) -> Unit, private val onLost: () -> Unit) : OutputLink {
    private val main = Handler(Looper.getMainLooper())
    private val writer = Executors.newSingleThreadExecutor()

    @Volatile private var talk = CastTalk(null)

    @Volatile private var socket: Socket? = null

    @Volatile private var closed = false

    /** Was zuletzt spielen sollte; kam die Verbindung nie zustande, wird es nochmals geladen. */
    @Volatile private var wanted: CastMedia? = null

    init {
        thread(name = "cast") { run() }
    }

    override fun load(media: CastMedia) {
        wanted = media
        tell { load(media) }
    }

    override fun play() = tell { play() }
    override fun pause() = tell { pause() }
    override fun stop() {
        wanted = null
        tell { stop() }
    }

    override fun seek(seconds: Double) = tell { seek(seconds) }
    override fun speed(rate: Double) = tell { speed(rate) }
    override fun volume(level: Double) = tell { volume(level) }
    override fun mute(muted: Boolean) = tell { mute(muted) }

    /** Beendet den Player auf dem Gerät und trennt. */
    override fun close() {
        if (closed) return
        closed = true
        main.removeCallbacksAndMessages(null)
        talk.end()
        flush()
        writer.execute { runCatching { socket?.close() } }
        writer.shutdown()
    }

    private fun tell(what: CastTalk.() -> Unit) {
        talk.what()
        flush()
    }

    private fun flush() {
        try {
            writer.execute {
                // Ohne Verbindung bleibt alles im Kern liegen, bis sie steht.
                val out = socket ?: return@execute
                try {
                    out.getOutputStream().run { write(talk.output()); flush() }
                } catch (e: IOException) {
                    // Der Lesende merkt es ebenfalls und verbindet neu.
                    runCatching { out.close() }
                }
            }
        } catch (_: RejectedExecutionException) {
            // Schon getrennt.
        }
    }

    private val beat = object : Runnable {
        override fun run() {
            tell { ping() }
            main.postDelayed(this, BEAT)
        }
    }

    private fun run() {
        var attempts = 0
        var session: String? = null
        while (!closed) {
            try {
                connect().use { s ->
                    socket = s
                    flush()
                    main.post(beat)
                    val buffer = ByteArray(8192)
                    while (!closed) {
                        val count = s.getInputStream().read(buffer)
                        if (count < 0 || !talk.feed(buffer.copyOf(count))) throw IOException("beendet")
                        flush()
                        val status = talk.status()
                        if (status.phase != CastPhase.CONNECTING) attempts = 0
                        main.post { if (!closed) onStatus(status) }
                        if (status.phase == CastPhase.CLOSED) return
                    }
                }
            } catch (e: IOException) {
                if (closed) return
                Log.i("SwissEcho", "Chromecast: ${e.message}")
            } finally {
                socket = null
                main.removeCallbacks(beat)
            }
            if (attempts >= PAUSES.size) break
            Thread.sleep(PAUSES[attempts++])
            // Eine laufende Sitzung geht weiter; sonst beginnt das Gespräch von vorn und lädt, was gewünscht war.
            session = talk.session() ?: session
            talk = CastTalk(session).apply { if (session == null) wanted?.let(::load) }
        }
        main.post { if (!closed) onLost() }
    }

    private fun connect(): SSLSocket {
        val plain = Socket()
        try {
            // Am VPN vorbei ins Heimnetz; verbietet das System das, gilt der normale Weg.
            speaker.network?.let { n -> runCatching { n.bindSocket(plain) } }
            plain.connect(InetSocketAddress(speaker.host, speaker.port), 5000)
            val secure = TLS.socketFactory.createSocket(plain, speaker.host, speaker.port, true) as SSLSocket
            // Das Gerät antwortet auf jeden Herzschlag; bleibt es länger still, ist es weg.
            secure.soTimeout = (3 * BEAT).toInt()
            secure.startHandshake()
            return secure
        } catch (e: IOException) {
            runCatching { plain.close() }
            throw e
        }
    }

    private companion object {
        const val BEAT = 5000L
        val PAUSES = longArrayOf(500, 2000, 5000, 10_000)

        /**
         * Jeder Chromecast stellt sich sein Zertifikat selbst aus; prüfen lässt es sich nicht. Darüber geht nur, was
         * spielen soll: öffentliche Adressen, nichts über den Nutzer. Gilt allein für diese Verbindung.
         */
        @SuppressLint("CustomX509TrustManager", "TrustAllX509TrustManager")
        val TLS: SSLContext = SSLContext.getInstance("TLS").apply {
            val anyone = object : X509TrustManager {
                override fun checkClientTrusted(chain: Array<X509Certificate>, type: String) = Unit
                override fun checkServerTrusted(chain: Array<X509Certificate>, type: String) = Unit
                override fun getAcceptedIssuers() = emptyArray<X509Certificate>()
            }
            init(null, arrayOf(anyone), SecureRandom())
        }
    }
}
