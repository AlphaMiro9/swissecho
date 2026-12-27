package ch.swissecho

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.content.pm.PackageManager
import android.os.Build
import android.util.Log
import android.widget.Toast
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.IntentCompat
import androidx.core.content.edit
import androidx.core.content.pm.PackageInfoCompat
import androidx.core.net.toUri
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import uniffi.swissecho.Package
import uniffi.swissecho.releasePackage
import uniffi.swissecho.releaseSource

/**
 * Erneuert die App von GitHub aus, wenn kein Store es tut: laden, prüfen und dem System übergeben, das nochmals fragt.
 * Beginnt immer erst mit einem Fingertipp.
 */
object AppUpdate {
    sealed interface State {
        data object Idle : State

        /** Android will zuerst wissen, ob die App überhaupt einrichten darf. */
        data object NeedsPermission : State
        data class Loading(val part: Float) : State
        data object Installing : State

        /** Das Fenster des Systems steht bereit; [asked] heisst, es war schon zu sehen. */
        data class Confirm(val question: Intent, val asked: Boolean = false) : State
        data object Failed : State
    }

    private const val WANTED = "wanted"
    private const val WISH_MS = 10 * 60 * 1000L
    private const val ZAPSTORE = "dev.zapstore.app"

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private var job: Job? = null

    var state by mutableStateOf<State>(State.Idle)
        private set

    private fun prefs(context: Context) = context.getSharedPreferences("app_update", Context.MODE_PRIVATE)

    /** Die Seite im Zapstore, falls die App von dort kommt; dann erneuert er sie. */
    fun store(context: Context): Intent? {
        val packages = context.packageManager
        val installer = runCatching {
            if (Build.VERSION.SDK_INT >= 30) packages.getInstallSourceInfo(context.packageName).installingPackageName
            else @Suppress("DEPRECATION") packages.getInstallerPackageName(context.packageName)
        }.getOrNull()
        if (installer != ZAPSTORE) return null
        val page = Intent(Intent.ACTION_VIEW, "market://details?id=${context.packageName}".toUri()).setPackage(ZAPSTORE)
        return page.takeIf { packages.resolveActivity(it, 0) != null }
    }

    fun start(context: Context) {
        val app = context.applicationContext
        if (app.settings.wifiOnly && app.metered) {
            Toast.makeText(context, R.string.wifi_blocked, Toast.LENGTH_SHORT).show()
            return
        }
        if (!app.packageManager.canRequestPackageInstalls()) {
            state = State.NeedsPermission
            return
        }
        prefs(app).edit { remove(WANTED) }
        if (job?.isActive == true) return
        state = State.Loading(0f)
        job = scope.launch {
            val apk = File(app.cacheDir, "neu.apk")
            try {
                val answer = connect(releaseSource()) { it.inputStream.bufferedReader().use { text -> text.readText() } }
                val found = releasePackage(answer, BuildConfig.VERSION_NAME, ".apk") ?: throw IOException("kein passendes APK")
                connect(found.url) { fetch(it.inputStream, found, apk) { part -> state = State.Loading(part) } }
                state = State.Installing
                check(app, apk)
                install(app, apk)
            } catch (e: CancellationException) {
                state = State.Idle
                throw e
            } catch (e: Exception) {
                Log.e("SwissEcho", "Neue Version", e)
                state = State.Failed
            } finally {
                apk.delete()
            }
        }
    }

    fun cancel() {
        job?.cancel()
    }

    /** Die Seite mit der Erlaubnis. Android beendet die App manchmal, wenn sie erteilt wird; darum steht der Wunsch auf der Platte. */
    fun permission(context: Context): Intent {
        prefs(context).edit { putLong(WANTED, System.currentTimeMillis()) }
        return Intent(android.provider.Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, "package:${context.packageName}".toUri())
    }

    /** Zurück von jener Seite: Es geht von selbst weiter, wenn die Erlaubnis jetzt da ist. */
    fun resume(context: Context) {
        val since = System.currentTimeMillis() - prefs(context).getLong(WANTED, 0)
        if (since in 0..WISH_MS && context.packageManager.canRequestPackageInstalls()) start(context)
    }

    fun asked(confirm: State.Confirm) {
        state = confirm.copy(asked = true)
    }

    private inline fun <T> connect(url: String, read: (HttpURLConnection) -> T): T {
        val connection = URL(url).openConnection() as HttpURLConnection
        connection.connectTimeout = 15_000
        connection.readTimeout = 30_000
        connection.setRequestProperty("User-Agent", "SwissEcho/${BuildConfig.VERSION_NAME}")
        try {
            if (connection.responseCode != HttpURLConnection.HTTP_OK) throw IOException("HTTP ${connection.responseCode}")
            return read(connection)
        } finally {
            connection.disconnect()
        }
    }

    internal suspend fun fetch(from: java.io.InputStream, found: Package, to: File, onProgress: (Float) -> Unit) {
        val sum = MessageDigest.getInstance("SHA-256")
        val size = found.size.toLong()
        var have = 0L
        from.use { input ->
            to.outputStream().use { out ->
                val chunk = ByteArray(256 * 1024)
                while (true) {
                    currentCoroutineContext().ensureActive()
                    val n = input.read(chunk)
                    if (n < 0) break
                    have += n
                    if (have > size) throw IOException("grösser als angekündigt")
                    out.write(chunk, 0, n)
                    sum.update(chunk, 0, n)
                    onProgress(have.toFloat() / size)
                }
            }
        }
        if (have != size || sum.digest().joinToString("") { "%02x".format(it) } != found.sha256) throw IOException("die Prüfsumme stimmt nicht")
    }

    /** Sagt vor dem System, was nicht stimmt: eine andere App, eine alte Version, ein fremder Schlüssel. */
    private fun check(context: Context, apk: File) {
        val packages = context.packageManager
        val flags = if (Build.VERSION.SDK_INT >= 28) PackageManager.GET_SIGNING_CERTIFICATES else 0
        val new = packages.getPackageArchiveInfo(apk.path, flags) ?: throw IOException("kein gültiges APK")
        val own = packages.getPackageInfo(context.packageName, flags)
        if (new.packageName != own.packageName) throw IOException("eine andere App")
        if (PackageInfoCompat.getLongVersionCode(new) <= PackageInfoCompat.getLongVersionCode(own)) throw IOException("nicht neuer")
        if (Build.VERSION.SDK_INT < 28) return
        val keys = new.signingInfo?.apkContentsSigners?.toSet().orEmpty()
        // Nicht jedes Android liest den Schlüssel aus einer Datei; dann bleibt die Prüfung des Systems.
        if (keys.isNotEmpty() && keys != own.signingInfo?.apkContentsSigners?.toSet()) throw IOException("mit einem anderen Schlüssel signiert")
    }

    private fun install(context: Context, apk: File) {
        val installer = context.packageManager.packageInstaller
        // Übrig von einem Mal, das niemand bestätigt hat.
        installer.mySessions.forEach { runCatching { installer.abandonSession(it.sessionId) } }
        val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
            setAppPackageName(context.packageName)
            setSize(apk.length())
            setInstallReason(PackageManager.INSTALL_REASON_USER)
        }
        val id = installer.createSession(params)
        try {
            installer.openSession(id).use { session ->
                session.openWrite("base.apk", 0, apk.length()).use { out ->
                    apk.inputStream().use { it.copyTo(out) }
                    session.fsync(out)
                }
                // Das System schreibt seine Antwort hinein, darum veränderlich.
                val mutable = if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0
                val answer = Intent(context, InstallAnswer::class.java)
                session.commit(PendingIntent.getBroadcast(context, id, answer, PendingIntent.FLAG_UPDATE_CURRENT or mutable).intentSender)
            }
        } catch (e: Exception) {
            runCatching { installer.abandonSession(id) }
            throw e
        }
    }

    internal fun answered(answer: Intent) {
        val status = answer.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)
        state = when (status) {
            PackageInstaller.STATUS_PENDING_USER_ACTION ->
                IntentCompat.getParcelableExtra(answer, Intent.EXTRA_INTENT, Intent::class.java)?.let { State.Confirm(it) } ?: State.Failed
            // Nach dem Erfolg beendet Android die App ohnehin; wer Nein sagt, behält das Angebot.
            PackageInstaller.STATUS_SUCCESS, PackageInstaller.STATUS_FAILURE_ABORTED -> State.Idle
            else -> {
                Log.e("SwissEcho", "Neue Version: $status ${answer.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)}")
                State.Failed
            }
        }
    }
}

/** Was das System zum Einrichten meldet. */
class InstallAnswer : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) = AppUpdate.answered(intent)
}
