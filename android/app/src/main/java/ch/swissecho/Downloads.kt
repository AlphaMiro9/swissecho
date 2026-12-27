package ch.swissecho

import android.app.DownloadManager
import android.content.Context
import android.net.Uri
import android.os.Environment
import android.os.ParcelFileDescriptor
import android.util.Log
import android.widget.Toast
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import uniffi.swissecho.SyncFile

/** Eine Folge auf dem Gerät oder auf dem Weg dorthin; [job] ist die Nummer beim Downloaddienst. */
data class Download(val id: String, val entry: Started, val job: Long, val file: String, val done: Boolean = false)

fun downloadsJson(list: List<Download>): JSONArray = JSONArray(
    list.map {
        val e = it.entry
        JSONObject().put("id", it.id).put("u", e.url).put("t", e.title).put("s", e.show).put("i", e.image).put("d", e.duration).put("p", e.showId)
            .put("job", it.job).put("file", it.file).put("done", it.done)
    },
)

fun downloadsFrom(json: JSONArray): List<Download> = List(json.length()) { i ->
    json.getJSONObject(i).run {
        val entry = Started(getString("u"), getString("t"), getString("s"), getString("i"), getLong("d"), getString("p"))
        Download(getString("id"), entry, getLong("job"), getString("file"), getBoolean("done"))
    }
}

/**
 * Folgen zum Hören ohne Netz. Das Laden übernimmt der Downloaddienst von Android: Er macht auch
 * weiter, wenn die App beendet ist, setzt nach einem Unterbruch fort und zeigt den Fortschritt an.
 */
class Downloads(private val context: Context, private val settings: Settings) {
    private val prefs = context.getSharedPreferences("downloads", Context.MODE_PRIVATE)
    private val manager = context.getSystemService(DownloadManager::class.java)
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private var watching: Job? = null

    /** Neuste zuerst. Wird auch vom Ladefaden des Players gelesen. */
    var all by mutableStateOf(runCatching { downloadsFrom(JSONArray(prefs.getString("all", "[]"))) }.getOrDefault(emptyList()))
        private set

    /** Fortschritt laufender Downloads von 0 bis 1. */
    var progress by mutableStateOf<Map<Long, Float>>(emptyMap())
        private set

    init {
        watch()
    }

    /** Die SRG nennt die Adresse mancher Folgen erst später, darum gilt auch die Kennung. */
    fun find(id: String, url: String): Download? = all.firstOrNull { it.id == id || url.isNotEmpty() && it.entry.url == url }

    fun file(url: String): File? = all.firstOrNull { it.done && it.entry.url == url }?.let(::place)?.takeIf(File::exists)

    /** Adresse einer Folge; für geladene braucht es dazu kein Netz. */
    suspend fun address(episode: Episode): String? = find(episode.id, episode.url)?.entry?.url ?: Programme.address(episode)

    private fun place(name: String) = File(context.getExternalFilesDir(Environment.DIRECTORY_PODCASTS), name)

    private fun place(download: Download) = place(download.file)

    private fun name(url: String) = "${System.currentTimeMillis()}-${url.hashCode().toUInt().toString(16)}.audio"

    fun start(id: String, entry: Started) {
        if (find(id, entry.url) != null) return
        // Ein HLS-Stream besteht aus vielen Stücken; geladen würde nur ihr Verzeichnis.
        if (entry.url.substringBefore('?').endsWith(".m3u8")) return complain()
        val name = name(entry.url)
        val job = runCatching {
            manager.enqueue(
                DownloadManager.Request(Uri.parse(entry.url)).setTitle(entry.title).setDescription(entry.show)
                    .addRequestHeader("User-Agent", "SwissEcho/${BuildConfig.VERSION_NAME}")
                    .setAllowedOverMetered(!settings.wifiOnly)
                    .setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE)
                    .setDestinationInExternalFilesDir(context, Environment.DIRECTORY_PODCASTS, name),
            )
        }.getOrElse { return complain() }
        store(listOf(Download(id, entry, job, name)) + all)
        watch()
    }

    /** Fertig geladene Folgen für den Abgleich. */
    fun files(): List<SyncFile> = all.filter { it.done }.mapNotNull { d ->
        val size = place(d).length()
        if (size > 0) SyncFile("", size.toULong(), d.id, entryJson(d.entry).toString()) else null
    }

    fun open(file: SyncFile): ParcelFileDescriptor? = runCatching {
        val url = JSONObject(file.entry!!).getString("url")
        ParcelFileDescriptor.open(file(url), ParcelFileDescriptor.MODE_READ_ONLY)
    }.getOrNull()

    /** Eine Folge vom Computer. Sie kommt nicht vom Downloaddienst und hat darum keine Nummer von ihm. */
    fun receive(file: SyncFile, part: File): Boolean = runCatching {
        val o = JSONObject(file.entry!!)
        val entry = Started(o.getString("url"), o.getString("title"), o.getString("show"), o.getString("image"), o.getLong("duration"), o.getString("show_id"))
        if (find(file.id, entry.url) != null) return true
        val name = name(entry.url)
        part.copyTo(place(name), overwrite = true)
        scope.launch {
            if (find(file.id, entry.url) == null) store(listOf(Download(file.id, entry, -System.nanoTime(), name, true)) + all)
            else place(name).delete()
        }
        true
    }.onFailure { Log.w("SwissEcho", "Folge vom Computer", it) }.getOrDefault(false)

    /** Löscht eine Folge vom Gerät oder bricht ihren Download ab. */
    fun remove(download: Download) {
        store(all.filter { it.job != download.job })
        progress = progress - download.job
        scope.launch(Dispatchers.IO) {
            if (download.job > 0) runCatching { manager.remove(download.job) }
            place(download).delete()
        }
    }

    private fun store(list: List<Download>) {
        all = list
        prefs.edit().putString("all", downloadsJson(list).toString()).apply()
    }

    private fun complain() = Toast.makeText(context, R.string.download_failed, Toast.LENGTH_LONG).show()

    /** Fragt den Dienst ab, solange etwas lädt. */
    private fun watch() {
        if (watching?.isActive == true || all.all { it.done }) return
        watching = scope.launch {
            while (true) {
                val open = all.filterNot { it.done }
                if (open.isEmpty()) break
                val found = withContext(Dispatchers.IO) { runCatching { query(open) }.getOrNull() }
                if (found != null) settle(open, found)
                delay(700)
            }
            progress = emptyMap()
        }
    }

    /** Zustand und Fortschritt je Nummer; was der Dienst nicht mehr kennt, fehlt. */
    private fun query(open: List<Download>): Map<Long, Pair<Int, Float>> = buildMap {
        manager.query(DownloadManager.Query().setFilterById(*open.map { it.job }.toLongArray()))?.use { c ->
            val id = c.getColumnIndexOrThrow(DownloadManager.COLUMN_ID)
            val status = c.getColumnIndexOrThrow(DownloadManager.COLUMN_STATUS)
            val loaded = c.getColumnIndexOrThrow(DownloadManager.COLUMN_BYTES_DOWNLOADED_SO_FAR)
            val total = c.getColumnIndexOrThrow(DownloadManager.COLUMN_TOTAL_SIZE_BYTES)
            while (c.moveToNext()) {
                val size = c.getLong(total)
                put(c.getLong(id), c.getInt(status) to if (size > 0) (c.getLong(loaded).toFloat() / size).coerceIn(0f, 1f) else 0f)
            }
        }
    }

    private fun settle(open: List<Download>, found: Map<Long, Pair<Int, Float>>) {
        progress = found.mapValues { it.value.second }
        val ready = open.filter { found[it.job]?.first == DownloadManager.STATUS_SUCCESSFUL }.map { it.job }
        if (ready.isNotEmpty()) store(all.map { if (it.job in ready) it.copy(done = true) else it })
        // In der Mitteilung abgebrochene Downloads verschwinden still, gescheiterte mit Hinweis.
        open.filter { it.job !in found }.forEach(::remove)
        val failed = open.filter { found[it.job]?.first == DownloadManager.STATUS_FAILED }
        failed.forEach(::remove)
        if (failed.isNotEmpty()) complain()
    }
}
