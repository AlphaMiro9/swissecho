package ch.swissecho

import android.os.SystemClock
import android.util.Log
import android.util.LruCache
import android.util.Xml
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder
import java.time.Instant
import java.time.OffsetDateTime
import java.time.ZonedDateTime
import java.time.format.DateTimeFormatter
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.withContext
import org.json.JSONObject
import org.xmlpull.v1.XmlPullParser
import uniffi.swissecho.Station

/** Eine laufende oder kommende Sendung. */
data class Airing(val title: String, val start: Long, val end: Long)

/** Eine Sendung, von der es Folgen zum Nachhören gibt. */
data class Show(val id: String, val title: String, val lead: String, val image: String)

/** Eine Folge; ohne [url] muss sie über [urn] nachgeschlagen werden. */
data class Episode(val id: String, val title: String, val show: String, val time: Long, val duration: Long, val url: String, val urn: String, val image: String, val notes: String = "", val video: String = "") {
    /** Woran die App erkennt, ob sie schon einmal lief. */
    val key get() = url.ifEmpty { id }
}

private val PROMO = Regex("(www\\.|https?:|\\b[\\w-]+\\.(ch|com|fm|net|org|radio)\\b|Angebot der SRG)", RegexOption.IGNORE_CASE)

/** Der Titel, sofern es ein Titel ist und nicht der Sendername oder Eigenwerbung. */
fun songOf(station: Station, title: String): String? {
    val clean = title.trim().trim('-').trim()
    return clean.takeIf { it.length >= 3 && !it.equals(station.name, ignoreCase = true) && !PROMO.containsMatchIn(it) }
}

/** Zeitangabe aus Feed oder Schnittstelle in Millisekunden, 0 wenn unlesbar. */
fun parseTime(text: String): Long {
    // laut.fm schreibt "2026-12-25 01:00:00 +0100".
    val clean = text.trim().replace(Regex("^(\\S{10}) (\\S{8}) ([+-]\\d\\d):?(\\d\\d)$"), "$1T$2$3:$4")
    return runCatching { OffsetDateTime.parse(clean).toInstant() }
        .recoverCatching { ZonedDateTime.parse(clean, DateTimeFormatter.RFC_1123_DATE_TIME).toInstant() }
        .getOrDefault(Instant.EPOCH).toEpochMilli()
}

/** "1:02:03", "62:03" oder Sekunden, in Millisekunden. */
fun parseDuration(text: String): Long {
    val parts = text.trim().split(':').map { it.toDoubleOrNull()?.toLong() ?: return 0 }
    return if (parts.size > 3) 0 else parts.fold(0L) { sum, n -> sum * 60 + n } * 1000
}

/** Sendungen, Titel und Podcasts: bei der SRG aus ihrer Schnittstelle, sonst aus laut.fm oder RSS-Feeds. */
object Programme {
    private const val SRG = "https://il.srgssr.ch/integrationlayer/2.0"
    private const val EPISODES = 40

    /** Längere Shownotes werden gekürzt, damit wenige Feeds nicht den Speicher füllen. */
    private const val NOTES = 20_000

    /** Feeds sind bis zu einigen Megabyte gross; was weit darüber liegt, füllte nur den Speicher. */
    private const val FEED_BYTES = 20_000_000L
    private const val TEXT_BYTES = 5_000_000L
    private val REDIRECTS = setOf(301, 302, 303, 307, 308)
    private const val FRESH = 15 * 60_000L

    private class Copy(val time: Long, val feed: Pair<Show, List<Episode>>)

    private val feeds = LruCache<String, Copy>(60)

    /** Ob es zu diesem Sender Sendungsdaten oder Podcasts gibt. */
    fun available(station: Station) = scheduled(station) || hasShows(station)

    fun hasShows(station: Station) = station.channel.isNotEmpty() || station.feeds.isNotEmpty()

    /** Ob die laufende Sendung bekannt ist. */
    fun scheduled(station: Station) = station.channel.isNotEmpty() || lautfm(station) != null

    private val LAUT = Regex("//(?:[\\w-]+\\.)?laut\\.fm/([\\w-]+)")

    private fun lautfm(station: Station) = LAUT.find(station.url)?.groupValues?.get(1)

    /** Ziel einer Weiterleitung; was verschlüsselt begann, bleibt es. */
    internal fun redirected(from: URL, location: String): String {
        val to = URL(from, location).toString()
        check(to.startsWith("http")) { "Weiterleitung" }
        return if (from.protocol == "https" && to.startsWith("http://")) "https://" + to.removePrefix("http://") else to
    }

    private tailrec fun <T> open(url: String, hops: Int = 5, read: (InputStream) -> T): T {
        val connection = URL(url).openConnection() as HttpURLConnection
        val next: String
        try {
            // Von HTTP nach HTTPS leitet die Plattform nicht selbst weiter; viele Feeds brauchen das.
            connection.instanceFollowRedirects = false
            connection.connectTimeout = 8000
            connection.readTimeout = 10_000
            connection.setRequestProperty("User-Agent", "SwissEcho/${BuildConfig.VERSION_NAME}")
            val code = connection.responseCode
            if (code !in REDIRECTS) {
                check(code == 200) { "HTTP $code" }
                return connection.inputStream.use(read)
            }
            check(hops > 0) { "zu viele Weiterleitungen" }
            next = redirected(connection.url, checkNotNull(connection.getHeaderField("Location")))
        } finally {
            connection.disconnect()
        }
        return open(next, hops - 1, read)
    }

    internal fun text(url: String) = open(url, read = { Capped(it, TEXT_BYTES).readBytes().decodeToString() })

    private fun json(url: String) = JSONObject(text(url))

    /** Netzfehler sind hier normal und kein Grund für mehr als einen Eintrag im Protokoll. */
    internal suspend fun <T> attempt(block: suspend () -> T): T? = withContext(Dispatchers.IO) {
        try {
            block()
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            Log.w("SwissEcho", "Programm: ${e.message}")
            null
        }
    }

    private fun JSONObject.text(key: String) = if (isNull(key)) "" else optString(key).trim()

    private fun JSONObject.list(key: String): List<JSONObject> =
        optJSONArray(key)?.let { a -> List(a.length()) { a.getJSONObject(it) } }.orEmpty()

    private fun airing(json: JSONObject?): Airing? {
        val title = json?.text("title").orEmpty().ifEmpty { return null }
        return Airing(title, parseTime(json!!.text("startTime")), parseTime(json.text("endTime")))
    }

    /** Laufende und nächste Sendung. */
    suspend fun now(station: Station): Pair<Airing?, Airing?>? {
        lautfm(station)?.let { name ->
            return attempt {
                val json = json("https://api.laut.fm/station/$name")
                // Ein Mix, der die ganze Woche läuft, ist keine Sendung.
                fun playlist(key: String) = json.optJSONObject(key)?.let {
                    Airing(it.text("name"), parseTime(it.text("started_at")), parseTime(it.text("ends_at")))
                }?.takeIf { it.title.isNotEmpty() && it.end - it.start <= 86_400_000 }
                playlist("current_playlist") to playlist("next_playlist")
            }
        }
        val (house, channel) = station.channel.split(':', limit = 2).takeIf { it.size == 2 } ?: return null
        return attempt {
            val json = json("$SRG/$house/channel/$channel/radio/nowAndNext")
            airing(json.optJSONObject("now")) to airing(json.optJSONObject("next"))
        }
    }

    /** Der laufende Titel, "Interpret - Titel"; nur für SRF-Sender. */
    suspend fun song(station: Station): String? = attempt {
        val channel = station.channel.removePrefix("srf:")
        val song = json("$SRG/srf/songList/radio/byChannel/$channel?pageSize=1").list("songList")
            .firstOrNull { it.optBoolean("isPlayingNow") } ?: return@attempt null
        listOf(song.optJSONObject("artist")?.text("name").orEmpty(), song.text("title")).filter { it.isNotEmpty() }.joinToString(" - ")
    }

    /** Vorschaubild in passender Grösse; die Originale sind mehrere hundert Kilobyte gross. */
    private fun small(image: String) =
        if (image.isEmpty()) "" else "https://il.srgssr.ch/images/?imageUrl=${URLEncoder.encode(image, "UTF-8")}&format=jpg&width=480"

    /** Alle Sendungen eines Senders oder null, wenn sie nicht zu holen sind. */
    suspend fun shows(station: Station): List<Show>? {
        if (station.channel.isNotEmpty()) {
            return attempt {
                val (house, channel) = station.channel.split(':', limit = 2)
                json("$SRG/$house/showList/radio/alphabeticalByChannel/$channel?pageSize=200").list("showList")
                    .filter { it.optInt("numberOfEpisodes", 1) > 0 }
                    .map { Show("$house:${it.text("id")}", it.text("title"), it.text("lead").ifEmpty { it.text("description") }, small(it.text("podcastImageUrl").ifEmpty { it.text("imageUrl") })) }
            }
        }
        val found = coroutineScope { station.feeds.map { async { feed(it)?.first } }.awaitAll() }.filterNotNull()
        return found.takeIf { it.isNotEmpty() || station.feeds.isEmpty() }
    }

    /** Neuste Folgen zuerst oder null, wenn sie nicht zu holen sind. Ein kleines [limit] spart Daten: Feeds sind oft mehrere Megabyte gross. */
    suspend fun episodes(show: Show, limit: Int = EPISODES): List<Episode>? {
        if (show.id.startsWith("http") || show.id.startsWith("itunes:")) return Podcasts.feedOf(show.id)?.let { feed(it, limit) }?.second
        return attempt {
            val (house, id) = show.id.split(':', limit = 2)
            json("$SRG/$house/episodeComposition/latestByShow/radio/$id?pageSize=$limit").list("episodeList").mapNotNull { e ->
                val media = e.list("mediaList").firstOrNull() ?: return@mapNotNull null
                val urn = media.text("urn")
                Episode(
                    urn, e.text("title").ifEmpty { media.text("title") }, show.title, parseTime(media.text("date")), media.optLong("duration"),
                    media.text("podcastHdUrl").ifEmpty { media.text("podcastSdUrl") }, urn,
                    // Das Bild der Sendung ist quadratisch, die der Folgen sind Breitbilder.
                    show.image.ifEmpty { small(e.text("imageUrl")) },
                    listOf(e.text("lead"), e.text("description")).filter { it.isNotEmpty() }.distinct().joinToString("\n\n"),
                )
            }.let(::unique)
        }
    }

    /** Was der Podcast zu einer laufenden Folge schreibt; gefragt wird nur, wenn es nicht schon geladen ist. */
    suspend fun details(url: String, title: String, show: String, ask: Boolean): Episode? {
        fun List<Episode>.match() = firstOrNull { it.url == url } ?: firstOrNull { it.title == title }
        feeds.snapshot().values.firstNotNullOfOrNull { c -> c.feed.second.match()?.takeIf { it.notes.isNotEmpty() } }?.let { return it }
        if (!ask || show.isEmpty()) return null
        return episodes(Show(show, "", "", ""))?.match()
    }

    /** Adresse der Tondatei; manche SRG-Folgen nennen sie erst auf Nachfrage. */
    suspend fun address(episode: Episode): String? {
        if (episode.url.isNotEmpty()) return episode.url
        return attempt {
            val sources = json("$SRG/mediaComposition/byUrn/${episode.urn}.json").list("chapterList").first().list("resourceList")
            (sources.firstOrNull { it.text("protocol") == "HTTPS" } ?: sources.first()).text("url")
        }
    }

    private suspend fun feed(url: String, limit: Int = EPISODES): Pair<Show, List<Episode>>? {
        val key = "$limit $url"
        val copy = feeds.get(key)
        // Nach Neuem in allen gemerkten Podcasts wird seltener gefragt als beim Öffnen eines einzelnen.
        if (copy != null && SystemClock.elapsedRealtime() - copy.time < if (limit < EPISODES) 4 * FRESH else FRESH) return copy.feed
        // Ohne Netz ist der frühere Stand besser als keiner.
        return attempt { open(url, read = { parseFeed(url, Capped(it, FEED_BYTES), limit) }) }?.also { feeds.put(key, Copy(SystemClock.elapsedRealtime(), it)) } ?: copy?.feed
    }

    /** Liest Kopf und neuste Folgen eines RSS-Feeds. */
    fun parseFeed(url: String, input: InputStream, limit: Int = EPISODES): Pair<Show, List<Episode>> {
        val parser = Xml.newPullParser()
        // Mit Kürzel lesen: "itunes:image" und "image" bedeuten Verschiedenes.
        parser.setFeature(XmlPullParser.FEATURE_PROCESS_NAMESPACES, false)
        parser.setInput(input, null)
        var title = ""
        var lead = ""
        var image = ""
        var episodes = mutableListOf<Episode>()
        var count = 0
        var first = 0L
        var item: MutableMap<String, String>? = null
        var inImage = false
        var filmed = false
        fun content(): String = if (parser.next() == XmlPullParser.TEXT) parser.text.trim() else ""
        // Manche Feeds beginnen mit der ältesten Folge; dann steht das Neuste ganz am Schluss.
        fun complete(): Boolean {
            if (count < limit) return false
            val rising = first in 1..<episodes.last().time
            return !rising || count >= 5000
        }
        while (!complete()) {
            val event = parser.next()
            if (event == XmlPullParser.END_DOCUMENT) break
            val name = parser.name
            val current = item
            if (event == XmlPullParser.START_TAG) {
                when {
                    name == "item" -> item = mutableMapOf()
                    name == "itunes:image" -> parser.getAttributeValue(null, "href")?.let { if (current != null) current["image"] = it else image = it }
                    name == "image" -> inImage = true
                    current != null && name == "enclosure" -> parser.getAttributeValue(null, "url")?.let {
                        current["url"] = it
                        if (parser.getAttributeValue(null, "type").orEmpty().startsWith("video/")) current.putIfAbsent("video", it)
                    }
                    // Eine zweite Fassung. Eine Liste kann auch nur Ton enthalten; erst die Höhe verrät ein Bild.
                    current != null && name == "podcast:alternateEnclosure" -> {
                        val kind = parser.getAttributeValue(null, "type").orEmpty().lowercase()
                        filmed = kind.startsWith("video/") || "mpegurl" in kind && parser.getAttributeValue(null, "height") != null
                    }
                    current != null && name == "podcast:source" && filmed ->
                        parser.getAttributeValue(null, "uri")?.takeIf { it.startsWith("https://") }?.let { current.putIfAbsent("video", it) }
                    current != null && name in setOf("title", "pubDate", "itunes:duration", "guid") -> current[name] = content()
                    // Von mehreren Beschreibungen zählt die ausführlichste.
                    current != null && name in setOf("description", "content:encoded", "itunes:summary") -> content().let {
                        if (it.length > current["notes"].orEmpty().length) current["notes"] = it.take(NOTES)
                    }
                    current != null -> Unit
                    name == "url" && inImage -> image = image.ifEmpty { content() }
                    inImage -> Unit
                    name == "title" && title.isEmpty() -> title = content()
                    name == "description" && lead.isEmpty() -> lead = content().replace(Regex("<[^>]*>"), "")
                }
            } else if (event == XmlPullParser.END_TAG) {
                if (name == "image") inImage = false
                if (name == "item" && current != null) {
                    val address = current["url"].orEmpty()
                    if (address.startsWith("http")) {
                        // Nur das Neuste behalten, auch wenn der Feed mit dem Ältesten beginnt.
                        if (episodes.size >= 2 * limit) episodes = episodes.sortedBy { it.time }.takeLast(limit).toMutableList()
                        episodes += Episode(
                            current["guid"].orEmpty().ifEmpty { address }, current["title"].orEmpty(), title,
                            parseTime(current["pubDate"].orEmpty()), parseDuration(current["itunes:duration"].orEmpty()),
                            address, "", current["image"] ?: image, current["notes"].orEmpty(), current["video"].orEmpty(),
                        )
                        if (count++ == 0) first = episodes.last().time
                    }
                    item = null
                }
            }
        }
        val list = episodes.map { if (it.image.isEmpty()) it.copy(image = image) else it }.sortedByDescending { it.time }.take(limit)
        return Show(url, title, lead, image) to unique(list)
    }

    /** Manche Podcasts vergeben eine Kennung mehrfach; Listen vertragen das nicht. Dann zählt die Adresse. */
    private fun unique(list: List<Episode>): List<Episode> {
        val ids = mutableSetOf<String>()
        return list.mapNotNull { e -> if (ids.add(e.id)) e else e.copy(id = e.url).takeIf { e.url.isNotEmpty() && ids.add(e.url) } }
    }
}
