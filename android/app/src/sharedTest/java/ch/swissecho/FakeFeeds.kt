package ch.swissecho

import java.net.InetAddress
import java.net.ServerSocket
import java.time.ZoneOffset
import java.time.ZonedDateTime
import java.time.format.DateTimeFormatter
import java.util.UUID
import kotlin.concurrent.thread

/** Kleiner Server auf dem Gerät selbst mit zwei Podcasts, damit Tests ohne Netz auskommen. */
class FakeFeeds : AutoCloseable {
    /** Eigene Adressen je Lauf: Weggeräumtes merkt sich die App, und der nächste Lauf auf demselben Gerät fände es nicht mehr. */
    private val run = UUID.randomUUID()
    private val socket = ServerSocket(0, 50, InetAddress.getByName("127.0.0.1"))
    val shows = listOf("Alpenfunk", "Dorfgespräch mit einem langen Namen").mapIndexed { i, name ->
        Show("http://127.0.0.1:${socket.localPort}/$i", name, "Testpodcast", "")
    }

    init {
        thread(isDaemon = true) {
            while (!socket.isClosed) runCatching {
                socket.accept().use { client ->
                    val request = client.getInputStream().bufferedReader()
                    val index = request.readLine().substringAfter(" /").substringBefore(" ").toInt()
                    while (request.readLine().isNotEmpty()) Unit
                    val body = feed(index).encodeToByteArray()
                    client.getOutputStream().apply {
                        write("HTTP/1.1 200 OK\r\nContent-Length: ${body.size}\r\nConnection: close\r\n\r\n".encodeToByteArray())
                        write(body)
                        flush()
                    }
                }
            }
        }
    }

    fun episode(index: Int, days: Long) = "https://example.org/$run/$index-$days.mp3"

    private fun feed(index: Int): String {
        val now = ZonedDateTime.now(ZoneOffset.UTC)
        val items = listOf(1L, 5L, 60L).joinToString("") { days ->
            val at = now.minusDays(days).minusHours(index.toLong()).format(DateTimeFormatter.RFC_1123_DATE_TIME)
            """<item><title>Folge $index-$days mit einem Titel über zwei Zeilen</title><guid>$run-$index-$days</guid><pubDate>$at</pubDate>
            <enclosure url="${episode(index, days)}"/><itunes:duration>25:00</itunes:duration>
            <description>Kurz</description>
            <content:encoded><![CDATA[<p>Heute reden wir über <b>Bergwetter</b> und die Frage, wie man den Hüttenweg findet.</p><p>Mehr: https://example.org/wetter und <a href="https://example.org/huette">zur Hütte</a></p>]]></content:encoded></item>"""
        }
        return """<rss xmlns:itunes="i" xmlns:content="c"><channel><title>${shows[index].title}</title>$items</channel></rss>"""
    }

    override fun close() = socket.close()
}
