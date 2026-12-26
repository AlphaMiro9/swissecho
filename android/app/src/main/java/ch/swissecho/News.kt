package ch.swissecho

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.util.AtomicFile
import androidx.core.app.NotificationCompat
import coil3.SingletonImageLoader
import coil3.request.ImageRequest
import coil3.request.allowHardware
import coil3.toBitmap
import java.io.File
import java.io.FileNotFoundException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.cancel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

/** Öffnet den Posteingang. */
const val ACTION_INBOX = "ch.swissecho.INBOX"

/** So viele Kennungen je Podcast bleiben bekannt; mehr als eine Abfrage liefert, falls ein Feed sie umordnet. */
private const val KNOWN = 40

/** Älteres meldet niemand mehr als neu, etwa wenn ein Feed umzieht und alle Kennungen ändert. */
private const val RECENT = 7 * 86_400_000L

/** Neue Folgen und der nachgeführte Stand; ein Podcast ohne Stand wird nur gemerkt, sonst käme beim Abonnieren alles auf einmal. */
internal fun unheard(known: Map<String, List<String>>, found: Map<Show, List<Episode>>, seen: Set<String>, now: Long): Pair<List<Pair<Show, Episode>>, Map<String, List<String>>> {
    val fresh = found.flatMap { (show, list) ->
        val before = known[show.id] ?: return@flatMap emptyList()
        list.filter { it.id !in before && it.key !in seen && it.time > now - RECENT }.map { show to it }
    }
    return fresh to known + found.map { (show, list) -> show.id to (list.map { it.id } + known[show.id].orEmpty()).distinct().take(KNOWN) }
}

/** Meldet neue Folgen der abonnierten Podcasts. Gefragt werden nur deren eigene Server, wie beim Öffnen des Posteingangs. */
object News {
    private const val CHANNEL = "episodes"
    private const val GROUP = "episodes"
    private const val JOB = 1
    private const val SUMMARY = 9
    private const val EVERY = 4 * 3_600_000L
    private val lock = Mutex()

    private fun manager(context: Context) = context.getSystemService(NotificationManager::class.java)

    /** Meldet die Abfrage bei Android an oder ab; ohne Abos oder ausgeschaltet läuft im Hintergrund nichts. */
    fun schedule(context: Context, shows: List<Show>) {
        val jobs = context.getSystemService(JobScheduler::class.java)
        if (!context.settings.news || shows.isEmpty()) return jobs.cancel(JOB)
        val job = JobInfo.Builder(JOB, ComponentName(context, NewsJob::class.java))
            .setRequiredNetworkType(if (context.settings.wifiOnly) JobInfo.NETWORK_TYPE_UNMETERED else JobInfo.NETWORK_TYPE_ANY)
            .setRequiresBatteryNotLow(true).setPeriodic(EVERY).setPersisted(true).build()
        // Neu anmelden begänne die vier Stunden bei jedem Start von vorn.
        @Suppress("DEPRECATION") // Der Nachfolger braucht Android 9.
        if (jobs.getPendingJob(JOB)?.networkType != job.networkType) jobs.schedule(job)
    }

    /** Ob Android Meldungen der App und dieser Art zeigt; abstellen lässt sich beides. */
    fun allowed(context: Context) = manager(context).run {
        areNotificationsEnabled() && getNotificationChannel(CHANNEL)?.importance != NotificationManager.IMPORTANCE_NONE
    }

    /** Der Stand gehört diesem Gerät und kommt in keine Sicherung. */
    private fun file(context: Context) = AtomicFile(File(context.noBackupFilesDir, "news.json"))

    private fun known(context: Context): Map<String, List<String>> = try {
        val json = JSONObject(file(context).readFully().decodeToString())
        json.keys().asSequence().associateWith { id -> json.getJSONArray(id).let { a -> List(a.length()) { a.getString(it) } } }
    } catch (_: FileNotFoundException) {
        emptyMap()
    } catch (_: org.json.JSONException) {
        // Kaputt heisst: neu merken, nicht alles noch einmal melden.
        emptyMap()
    }

    private fun store(context: Context, known: Map<String, List<String>>) {
        val file = file(context)
        val out = file.startWrite()
        runCatching { out.write(JSONObject(known.mapValues { JSONArray(it.value) }).toString().encodeToByteArray()) }
            .onSuccess { file.finishWrite(out) }.onFailure { file.failWrite(out) }
    }

    /** Fragt alle Abos ab; mit [tell] meldet es Neues, sonst gilt es als gesehen. False, wenn nichts erreichbar war. */
    suspend fun check(context: Context, shows: List<Show>, tell: Boolean): Boolean = lock.withLock {
        val found = coroutineScope { shows.map { s -> async { Programme.episodes(s, Podcasts.LATEST)?.let { s to it } } }.awaitAll() }.filterNotNull().toMap()
        val fresh = withContext(Dispatchers.IO) {
            val ids = shows.map { it.id }.toSet()
            val (fresh, next) = unheard(known(context).filterKeys { it in ids }, found, context.repository.seen, System.currentTimeMillis())
            store(context, next)
            fresh
        }
        if (tell) fresh.groupBy({ it.first }, { it.second }).forEach { (show, list) -> tell(context, show, list) }
        shows.isEmpty() || found.isNotEmpty()
    }

    /** Eine Meldung je Podcast; [list] beginnt mit der neusten Folge. */
    internal suspend fun tell(context: Context, show: Show, list: List<Episode>) {
        val manager = manager(context)
        manager.createNotificationChannel(
            // Leise: Eine Folge um drei Uhr nachts soll niemanden wecken und kein Radio unterbrechen.
            NotificationChannel(CHANNEL, context.getString(R.string.news), NotificationManager.IMPORTANCE_LOW),
        )
        val open = PendingIntent.getActivity(
            context, 2, Intent(context, MainActivity::class.java).setAction(ACTION_INBOX), PendingIntent.FLAG_IMMUTABLE,
        )
        fun notice() = NotificationCompat.Builder(context, CHANNEL).setSmallIcon(R.drawable.ic_mic).setContentIntent(open).setAutoCancel(true).setGroup(GROUP)
        val cover = show.image.ifEmpty { list.first().image }.takeIf { it.isNotEmpty() }?.let {
            val request = ImageRequest.Builder(context).data(it).size(256).allowHardware(false).build()
            SingletonImageLoader.get(context).execute(request).image?.toBitmap()
        }
        val titles = list.joinToString("\n") { it.title }
        val single = notice().setContentTitle(show.title).setContentText(list.joinToString(" · ") { it.title }).setLargeIcon(cover)
            .setStyle(NotificationCompat.BigTextStyle().bigText(titles)).build()
        // Mehrere Podcasts fasst Android unter dieser einen Meldung zusammen.
        val summary = notice().setContentTitle(context.getString(R.string.news)).setGroupSummary(true).build()
        manager.notify(show.id, SUMMARY, single)
        manager.notify(SUMMARY, summary)
    }

    /** Wer den Posteingang vor sich hat, braucht die Meldungen nicht mehr. */
    fun dismiss(context: Context) = manager(context).run {
        activeNotifications.filter { it.id == SUMMARY }.forEach { cancel(it.tag, it.id) }
    }
}

class NewsJob : JobService() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

    override fun onStartJob(params: JobParameters): Boolean {
        // Wer Meldungen abgestellt hat, für den fragt auch niemand die Server.
        if (!News.allowed(this)) return false
        scope.launch {
            val ok = runCatching { News.check(this@NewsJob, repository.podcasts, tell = true) }.getOrDefault(false)
            jobFinished(params, !ok)
        }
        return true
    }

    override fun onStopJob(params: JobParameters): Boolean = true

    override fun onDestroy() {
        scope.cancel()
        super.onDestroy()
    }
}
