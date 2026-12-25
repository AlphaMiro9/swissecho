package ch.swissecho

import android.util.Log
import java.net.HttpURLConnection
import java.net.URL
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import uniffi.swissecho.Station

/** Rangliste der im Moment meistgewählten Sender: Abrufe der letzten 24 Stunden im offenen Senderverzeichnis. */
object Charts {
    private val HOSTS = listOf("all.api.radio-browser.info", "de1.api.radio-browser.info", "fi1.api.radio-browser.info")
    private const val QUERY = "/json/stations/bycountrycodeexact/CH?order=clickcount&reverse=true&hidebroken=true&limit=120"
    const val HOUR = 60 * 60 * 1000L

    /** Lädt die Rangliste neu; bei einem Fehler bleibt die bisherige stehen. */
    suspend fun refresh(repository: Repository): Boolean = withContext(Dispatchers.IO) {
        for (host in HOSTS) {
            try {
                val ids = rank(JSONArray(load("https://$host$QUERY")), repository.all)
                check(ids.size >= 5) { "zu wenige Sender" }
                withContext(Dispatchers.Main) { repository.storePopular(ids) }
                return@withContext true
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w("SwissEcho", "Rangliste von $host: ${e.message}")
            }
        }
        false
    }

    /** Das Verzeichnis führt viele Sender mehrfach; ihre Abrufe zählen zusammen. */
    fun rank(entries: JSONArray, stations: List<Station>): List<String> {
        val byId = stations.associateBy { it.id }
        val byUrl = stations.associateBy { it.url }
        // Bei gleichem Namen gilt der erste, also der beliebtere Eintrag.
        val byName = stations.asReversed().associateBy { key(it.name) }
        val clicks = LinkedHashMap<String, Int>()
        for (i in 0 until entries.length()) {
            val e = entries.getJSONObject(i)
            val station = byId[e.optString("stationuuid")] ?: byUrl[e.optString("url_resolved")] ?: byName[key(e.optString("name"))] ?: continue
            clicks.merge(station.id, e.optInt("clickcount"), Int::plus)
        }
        return clicks.entries.sortedByDescending { it.value }.map { it.key }
    }

    /** "Radio SRF 3 (AAC 192)" und "SRF 3" sind derselbe Sender. */
    private fun key(name: String) =
        name.lowercase().replace(Regex("\\(.*?\\)"), "").filter { it.isLetterOrDigit() }.removePrefix("radio")

    private fun load(url: String): String {
        val connection = URL(url).openConnection() as HttpURLConnection
        try {
            connection.connectTimeout = 6000
            connection.readTimeout = 10_000
            connection.setRequestProperty("User-Agent", "SwissEcho/${BuildConfig.VERSION_NAME}")
            check(connection.responseCode == 200) { "HTTP ${connection.responseCode}" }
            return connection.inputStream.use { it.readBytes().decodeToString() }
        } finally {
            connection.disconnect()
        }
    }
}
