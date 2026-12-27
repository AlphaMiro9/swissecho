package ch.swissecho

import android.content.Context
import android.content.SharedPreferences
import androidx.annotation.StringRes
import java.io.File
import java.net.URLEncoder
import java.time.Duration
import java.time.Instant
import java.util.concurrent.ConcurrentHashMap
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

/** Kennzeichnet Podcasts, deren Feed erst nachgeschlagen werden muss. */
private const val CHART = "itunes:"

/**
 * Ein Thema mit seiner Nummer im öffentlichen Podcast-Verzeichnis von Apple; 0 steht für alle.
 * Themen ohne eigene Rangliste füllt die Suche nach [term] oder die feste Auswahl [picks].
 */
enum class Topic(val genre: Int, @param:StringRes val label: Int, val term: String = "", val picks: List<Long> = emptyList()) {
    TOP(0, R.string.topic_top),
    NEWS(1489, R.string.topic_news),
    SPORT(1545, R.string.topic_sport),
    COMEDY(1303, R.string.topic_comedy),
    CRIME(1488, R.string.topic_crime),
    SOCIETY(1324, R.string.topic_society),
    SCIENCE(1533, R.string.topic_science),
    HISTORY(1487, R.string.topic_history),
    BUSINESS(1321, R.string.topic_business),
    BITCOIN(-1, R.string.topic_bitcoin, "bitcoin"),
    INDEPENDENT(
        -2, R.string.topic_independent,
        picks = listOf(
            1623077169, // {ungeskriptet}
            1740623521, // Jasmin Kosubek
            1728649446, // AUF1
            1611023702, // Daniele Ganser
            1622583996, // Weltwoche Daily
            860471185, // Jung & Naiv
            1508590245, // Punkt.Preradovic
            1521017219, // De Weck: Im Gespräch (Republik)
            1092957894, // Lage der Nation
            605750505, // NachDenkSeiten
            1168045239, // Hotel Matze
            1612024603, // Kontrafunk: Die Sonntagsrunde
            476856034, // Logbuch:Netzpolitik
            1613537516, // Republik «Vorgelesen»
            1683129613, // Tsüri Stadtgespräch
            1582444562, // apolut: Standpunkte
            1658994001, // Kontrafunk aktuell
            1473344115, // Tichys Einblick
            1674370696, // Unipolar-Multipolar
            1588534030, // Nacktes Niveau
            847357386, // Radio München
            1562192693, // Bern einfach
            1564872377, // Schweizer Monat
        ),
    ),
    HEALTH(1512, R.string.topic_health),
    MUSIC(1310, R.string.topic_music),
    KIDS(1305, R.string.topic_kids),
    TECH(1318, R.string.topic_tech);

    /** Ob die Reihenfolge eine Rangliste ist. */
    val ranked get() = genre >= 0

    /** Kürzel für die Kopie auf dem Gerät; eine geänderte Auswahl gilt so sofort. */
    val key get() = term.ifEmpty { if (picks.isEmpty()) "$genre" else "auswahl-${picks.hashCode()}" }
}

/** Eine angefangene Folge mit allem, was es zum Weiterhören braucht. */
data class Started(val url: String, val title: String, val show: String, val image: String, val duration: Long, val showId: String = "")

/** So kennt der Rust-Kern eine Folge. */
fun entryJson(e: Started): JSONObject =
    JSONObject().put("url", e.url).put("title", e.title).put("show", e.show).put("show_id", e.showId).put("image", e.image).put("duration", e.duration).put("position", 0)

/** Die meistgehörten Podcasts der Schweiz je Thema. Angefragt wird nur das Thema, nichts über den Nutzer. */
object Podcasts {
    const val COUNT = 50

    /** So viele Folgen je Abo werden nach Neuem abgesucht. */
    const val LATEST = 8
    private const val FRESH = 6 * 3_600_000L
    private val memory = ConcurrentHashMap<Topic, List<Show>>()
    private val feeds = ConcurrentHashMap<String, String>()

    /** Was die Seite zuletzt zeigte. Beim Zurückwischen muss sie sofort wieder ganz dastehen. */
    var similar: List<Show> = emptyList()
    private var searched: Pair<String, List<Show>>? = null
    private var inbox: Pair<List<Show>, List<Pair<Show, Episode>>>? = null

    fun known(topic: Topic): List<Show>? = memory[topic]

    fun searched(text: String): List<Show>? = searched?.takeIf { it.first == text.trim() }?.second

    fun collected(shows: List<Show>): List<Pair<Show, Episode>>? = inbox?.takeIf { it.first == shows }?.second

    private var store: SharedPreferences? = null

    /** Einmal nachgeschlagene Adressen bleiben gemerkt; so erfährt Apple nicht bei jedem Öffnen davon. */
    fun remember(context: Context) {
        store = context.getSharedPreferences("feeds", Context.MODE_PRIVATE)
    }

    private fun copy(context: Context, topic: Topic) = File(context.cacheDir, "podcasts-${topic.key}.json")

    /** Schon geladene Ranglisten, ohne neue Anfrage; die allgemeine sagt nichts über Vorlieben. */
    suspend fun loaded(context: Context): List<List<Show>> = withContext(Dispatchers.IO) {
        Topic.entries.filter { it != Topic.TOP }.mapNotNull { topic ->
            memory[topic] ?: runCatching {
                val text = copy(context, topic).takeIf(File::exists)?.readText()
                text?.let(if (topic.ranked) ::parseChart else ::parseActive)
            }.getOrNull()
        }
    }

    /**
     * Neue Folgen der letzten zwei Wochen aus [shows], höchstens zwei je Podcast. Gefragt werden nur
     * die Server dieser Podcasts selbst, denen man folgt.
     */
    suspend fun news(shows: List<Show>, seen: Set<String>): List<Pair<Show, Episode>> = coroutineScope {
        val since = System.currentTimeMillis() - 14 * 86_400_000L
        shows.take(20).map { show -> async { show to Programme.episodes(show, LATEST).orEmpty() } }.awaitAll().flatMap { (show, list) ->
            list.filter { it.time > since && it.key !in seen }.take(2).map { show to it }
        }
    }

    /**
     * Folgen der letzten 30 Tage aus allen abonnierten Podcasts, neuste zuerst; null, wenn keiner erreichbar ist.
     * [LATEST] je Podcast, wie bei [news]: So wird jeder Feed nur einmal geholt und nur sein Anfang gelesen.
     */
    suspend fun inbox(shows: List<Show>): List<Pair<Show, Episode>>? = coroutineScope {
        val since = System.currentTimeMillis() - 30 * 86_400_000L
        val found = shows.map { show -> async { Programme.episodes(show, LATEST)?.map { show to it } } }.awaitAll()
        if (found.all { it == null }) null
        else found.filterNotNull().flatten().filter { it.second.time > since }.distinctBy { it.second.key }.sortedByDescending { it.second.time }
    }?.also { inbox = shows to it }

    /** Die Rangliste oder null, wenn weder Netz noch frühere Kopie da ist. */
    suspend fun chart(context: Context, topic: Topic): List<Show>? {
        val copy = copy(context, topic)
        val parse = if (topic.ranked) ::parseChart else ::parseActive
        val fresh = System.currentTimeMillis() - copy.lastModified() < FRESH
        if (fresh) memory[topic]?.let { return it }
        return Programme.attempt {
            val text = if (fresh) copy.readText() else runCatching {
                val genre = if (topic.genre == 0) "" else "genre=${topic.genre}/"
                val address = when {
                    topic.ranked -> "https://itunes.apple.com/ch/rss/toppodcasts/limit=$COUNT/${genre}json"
                    topic.picks.isNotEmpty() -> "https://itunes.apple.com/lookup?country=ch&id=${topic.picks.joinToString(",")}"
                    else -> found(topic.term)
                }
                Programme.text(address).also {
                    check(parse(it).isNotEmpty())
                    copy.writeText(it)
                }
            }.getOrElse { if (copy.exists()) copy.readText() else throw it }
            parse(text)
        }?.also { memory[topic] = it }
    }

    fun parseChart(text: String): List<Show> {
        val entries = JSONObject(text).getJSONObject("feed").optJSONArray("entry") ?: return emptyList()
        return List(entries.length()) { entries.getJSONObject(it) }.mapNotNull { e ->
            fun label(key: String) = e.optJSONObject(key)?.optString("label").orEmpty()
            val id = e.optJSONObject("id")?.optJSONObject("attributes")?.optString("im:id").orEmpty().ifEmpty { return@mapNotNull null }
            val images = e.optJSONArray("im:image")
            val image = images?.optJSONObject(images.length() - 1)?.optString("label").orEmpty()
            Show(CHART + id, label("im:name"), label("im:artist"), sized(image))
        }
    }

    /** Das Verzeichnis liefert jede Bildgrösse; die kleine Angabe wird durch eine scharfe ersetzt. */
    private fun sized(image: String) = image.replace(Regex("/\\d+x\\d+bb(-\\d+)?\\.\\w+$"), "/600x600bb.jpg")

    suspend fun search(text: String): List<Show>? = Programme.attempt {
        shows(results(Programme.text(found(text))))
    }?.also { searched = text.trim() to it }

    private fun found(text: String) =
        "https://itunes.apple.com/search?media=podcast&country=ch&limit=$COUNT&term=${URLEncoder.encode(text.trim(), "UTF-8")}"

    private fun results(text: String): List<JSONObject> {
        val list = JSONObject(text).getJSONArray("results")
        return List(list.length()) { list.getJSONObject(it) }.filter { it.optString("feedUrl").startsWith("http") }
    }

    private fun shows(results: List<JSONObject>) = results.map {
        val id = CHART + it.getLong("collectionId")
        feeds[id] = it.getString("feedUrl")
        Show(id, it.optString("collectionName"), it.optString("artistName"), it.optString("artworkUrl600"))
    }

    /** Suchtreffer ohne eingeschlafene Podcasts, deren letzte Folge über ein halbes Jahr zurückliegt. */
    fun parseActive(text: String): List<Show> {
        val limit = Instant.now().minus(Duration.ofDays(180))
        return shows(results(text).filter { r -> runCatching { Instant.parse(r.getString("releaseDate")) > limit }.getOrDefault(false) })
    }

    /** Adresse des Feeds zu einem Eintrag der Rangliste. */
    internal suspend fun feedOf(id: String): String? {
        if (!id.startsWith(CHART)) return id
        (feeds[id] ?: store?.getString(id, null))?.let { return it }
        return Programme.attempt {
            JSONObject(Programme.text("https://itunes.apple.com/lookup?country=ch&id=${id.removePrefix(CHART)}")).getJSONArray("results")
                .getJSONObject(0).getString("feedUrl")
        }?.also {
            feeds[id] = it
            store?.edit()?.putString(id, it)?.apply()
        }
    }

    fun toJson(shows: List<Show>) = JSONArray(shows.map { JSONObject().put("id", it.id).put("t", it.title).put("l", it.lead).put("i", it.image) })

    fun fromJson(json: JSONArray): List<Show> = List(json.length()) { i ->
        json.getJSONObject(i).let { Show(it.getString("id"), it.getString("t"), it.optString("l"), it.optString("i")) }
    }
}
