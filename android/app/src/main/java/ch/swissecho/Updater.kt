package ch.swissecho

import android.content.Context
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.swissecho.Catalog
import uniffi.swissecho.verifyCatalog
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.time.LocalDate

enum class UpdateResult { UPDATED, FAILED }

/** Holt einen neueren Senderkatalog. Ohne gültige Signatur wird nichts übernommen. */
object Updater {
    val configured get() = BuildConfig.CATALOG_URL.isNotEmpty() && BuildConfig.CATALOG_KEY.isNotEmpty()

    private const val HOUR = 60 * 60 * 1000L
    private const val DAY = 24 * HOUR

    /** Höchstens einmal am Tag, nach einem Fehlschlag frühestens nach einer Stunde wieder. */
    internal suspend fun runIfDue(context: Context, now: Long = System.currentTimeMillis(), fetch: suspend () -> UpdateResult = { run(context) }) {
        val prefs = context.getSharedPreferences("update", Context.MODE_PRIVATE)
        if (!context.settings.autoUpdate || !configured) return
        if (context.settings.wifiOnly && context.metered) return
        // Liegt der letzte Versuch in der Zukunft, wurde die Uhr zurückgestellt.
        if (now - prefs.getLong("checked", 0) in 0 until DAY) return
        // Vorher merken: Auch ein abgebrochener Versuch zählt.
        prefs.edit().putLong("checked", now - DAY + HOUR).apply()
        if (fetch() == UpdateResult.UPDATED) prefs.edit().putLong("checked", now).apply()
    }

    /** Ein Datum in der Zukunft sperrte alle späteren Kataloge aus; zwei Tage Spielraum für falsch gestellte Uhren. */
    internal fun newer(built: String, current: String, today: LocalDate = LocalDate.now()): Boolean {
        val date = runCatching { LocalDate.parse(built) }.getOrNull() ?: return false
        return built >= current && date <= today.plusDays(2)
    }

    suspend fun run(context: Context): UpdateResult {
        val repository = context.repository
        val ok = withContext(Dispatchers.IO) {
            runCatching {
                val data = fetch(BuildConfig.CATALOG_URL, 5_000_000)
                val signature = fetch(BuildConfig.CATALOG_URL + ".sig", 1_000).decodeToString()
                check(verifyCatalog(data, signature, BuildConfig.CATALOG_KEY)) { "Signatur ungültig" }
                val next = Catalog(data.decodeToString())
                val size = next.search("", null, null, null).size
                check(size * 10 >= (repository.all.size - repository.ownCount) * 9) { "zu wenige Sender: $size" }
                // Ein älterer, gültig signierter Stand soll keinen neueren ersetzen.
                check(newer(next.built(), repository.built)) { "veraltet" }
                val part = File(repository.downloaded.path + ".part")
                part.writeBytes(data)
                check(part.renameTo(repository.downloaded))
            }.isSuccess
        }
        if (ok) repository.reload()
        return if (ok) UpdateResult.UPDATED else UpdateResult.FAILED
    }

    private fun fetch(url: String, limit: Int): ByteArray {
        val connection = URL(url).openConnection() as HttpURLConnection
        connection.connectTimeout = 10_000
        connection.readTimeout = 20_000
        try {
            check(connection.responseCode == 200) { "HTTP ${connection.responseCode}" }
            return connection.inputStream.use { input ->
                val data = input.readNBytesCompat(limit + 1)
                check(data.size <= limit) { "Datei zu gross" }
                data
            }
        } finally {
            connection.disconnect()
        }
    }

    private fun java.io.InputStream.readNBytesCompat(max: Int): ByteArray {
        val out = java.io.ByteArrayOutputStream()
        val chunk = ByteArray(16 * 1024)
        while (out.size() < max) {
            val n = read(chunk, 0, minOf(chunk.size, max - out.size()))
            if (n < 0) break
            out.write(chunk, 0, n)
        }
        return out.toByteArray()
    }
}
