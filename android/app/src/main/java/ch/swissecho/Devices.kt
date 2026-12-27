package ch.swissecho

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.app.Application
import android.content.Context
import android.content.SharedPreferences
import android.content.pm.PackageManager
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.Settings.Global
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import java.io.File
import kotlin.concurrent.thread
import ch.swissecho.playback.CLIP
import ch.swissecho.playback.Recorder
import uniffi.swissecho.DuetNow
import uniffi.swissecho.DuetSide
import uniffi.swissecho.SyncBeacon
import uniffi.swissecho.SyncChoice
import uniffi.swissecho.SyncDuet
import uniffi.swissecho.SyncFile
import uniffi.swissecho.SyncHost
import uniffi.swissecho.SyncJob
import uniffi.swissecho.SyncService
import uniffi.swissecho.SyncView

/** Anfang jedes Links, den der Computer als QR-Code zeigt. */
const val CONNECT_LINK = "swissecho://verbinden/"

/** So sucht der Computer im WLAN, siehe `search.rs`. */
private const val SERVICE = "_swissecho._udp"

/** Nach dem Schliessen noch kurz weiterlaufen, damit die letzte Änderung hinauskommt. */
private const val LINGER = 5_000L

/** Mehrere Änderungen kurz nacheinander zählen als eine. */
private const val SETTLE = 400L

/** Was beide Geräte teilen; alles andere löst keinen Abgleich aus. */
private val SHARED = setOf("groups", "own", "saved", "podcasts", "started", "seen", "cleared", "region", "genres")

private object Native {
    init {
        System.loadLibrary("swissecho")
    }

    @JvmStatic
    external fun install(context: Context)
}

/**
 * Abgleich mit dem Computer. Läuft nur, wenn einer verbunden ist, und nur solange die App offen ist oder spielt.
 * Schlüssel und Buch liegen im Ordner, den Android nie sichert.
 */
@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
class Devices(private val app: App) : SyncHost {
    private val main = Handler(Looper.getMainLooper())
    private val folder = File(app.noBackupFilesDir, "abgleich")
    private var service: SyncService? = null
    private var announced: SyncBeacon? = null
    private var announcement: NsdManager.RegistrationListener? = null
    private val users = mutableSetOf<Any>()

    /** Solange eine Folge läuft, ändert sich ihre Stelle dauernd; das eilt nicht. */
    private var episode = false

    var view by mutableStateOf(SyncView(emptyList(), true, null, false, false, null, SyncChoice(true, true, true, false)))
        private set

    /** Der Link aus dem QR-Code, bis der Nutzer zugestimmt oder abgelehnt hat. */
    var invitation by mutableStateOf<String?>(null)

    /** Wohin die Wiedergabe springen soll, wenn die angehaltene Folge am Computer weiterlief. */
    var onMoved: ((id: String, position: Long) -> Unit)? = null

    private val stop = Runnable { if (users.isEmpty()) close() }
    private val note = Runnable { service?.note(app.repository.shared(), !episode) }
    private val watching = SharedPreferences.OnSharedPreferenceChangeListener { prefs, key ->
        if (key == "wifiOnly") adapt()
        if (service != null && (key in SHARED || prefs === positions)) {
            main.removeCallbacks(note)
            main.postDelayed(note, SETTLE)
        }
    }
    private val positions = app.getSharedPreferences("positions", Context.MODE_PRIVATE)

    init {
        for (name in listOf("swissecho", "settings")) app.getSharedPreferences(name, Context.MODE_PRIVATE).registerOnSharedPreferenceChangeListener(watching)
        positions.registerOnSharedPreferenceChangeListener(watching)
        app.registerActivityLifecycleCallbacks(object : Application.ActivityLifecycleCallbacks {
            override fun onActivityStarted(activity: Activity) = use(activity, true)
            override fun onActivityStopped(activity: Activity) = use(activity, false)
            override fun onActivityCreated(activity: Activity, state: Bundle?) = Unit
            override fun onActivityResumed(activity: Activity) = Unit
            override fun onActivityPaused(activity: Activity) = Unit
            override fun onActivitySaveInstanceState(activity: Activity, state: Bundle) = Unit
            override fun onActivityDestroyed(activity: Activity) = Unit
        })
    }

    /** Solange jemand die App braucht, das Fenster oder die Wiedergabe, läuft auch der Abgleich. */
    fun use(user: Any, on: Boolean) {
        if (on) users += user else users -= user
        main.removeCallbacks(stop)
        if (users.isEmpty()) main.postDelayed(stop, LINGER)
        else if (service == null && File(folder, "geraete.json").exists()) open()
    }

    /** Was die Wiedergabe gerade macht. */
    fun playing(on: Boolean, episode: Boolean) {
        this.episode = on && episode
        use(this, on)
    }

    private fun open() {
        // Der Katalog wird noch gelesen; der Hauptthread soll nicht darauf warten.
        if (!app.ready) {
            main.postDelayed({ if (users.isNotEmpty() && service == null) open() }, 300)
            return
        }
        start()
    }

    private fun start(): SyncService {
        service?.let { return it }
        Native.install(app)
        val name = Global.getString(app.contentResolver, Global.DEVICE_NAME)?.ifBlank { null } ?: Build.MODEL
        folder.mkdirs()
        val started = SyncService(folder.path, name, this)
        service = started
        view = started.view()
        val manager = app.getSystemService(ConnectivityManager::class.java)
        metered = manager.isActiveNetworkMetered
        manager.registerDefaultNetworkCallback(network, main)
        return started
    }

    private fun close() {
        val old = service ?: return
        service = null
        app.getSystemService(ConnectivityManager::class.java).unregisterNetworkCallback(network)
        announce(null)
        // Rust verabschiedet sich noch vom Computer; das darf einen Moment dauern.
        thread(name = "Abgleich endet") { old.destroy() }
    }

    private var metered = false
    private val network = object : ConnectivityManager.NetworkCallback() {
        override fun onAvailable(network: Network) = adapt()

        override fun onCapabilitiesChanged(network: Network, capabilities: NetworkCapabilities) {
            val now = !capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)
            if (now == metered) return
            metered = now
            adapt()
        }
    }

    /** «Nur über WLAN» gilt auch hier. */
    private fun adapt() {
        service?.network(app.settings.wifiOnly && metered)
    }

    /** Ob Android den Weg im WLAN versperrt; seit Android 17 braucht er eine Erlaubnis. */
    @get:SuppressLint("InlinedApi")
    val needsPermission: Boolean
        get() = Build.VERSION.SDK_INT >= Build.VERSION_CODES.CINNAMON_BUN &&
            app.checkSelfPermission(Manifest.permission.ACCESS_LOCAL_NETWORK) != PackageManager.PERMISSION_GRANTED

    fun join(link: String) = start().join(link)

    fun sync() = start().sync()

    /** Neue Wahl, was abgeglichen wird; sie gilt für alle verbundenen Geräte. */
    fun choose(choice: SyncChoice) {
        val service = start()
        service.choose(choice, app.repository.shared())
        view = service.view()
    }

    /** Ob schon ein Computer verbunden ist, auch wenn der Abgleich gerade ruht. */
    val paired: Boolean get() = view.devices.isNotEmpty() || File(folder, "geraete.json").exists()

    override fun files(): List<SyncFile> = Recorder.files(app) + app.downloads.files()

    override fun open(file: SyncFile): Int =
        (if (file.entry == null) Recorder.open(app, file.name) else app.downloads.open(file))?.detachFd() ?: -1

    override fun receive(file: SyncFile, part: String): Boolean =
        if (file.entry == null) Recorder.receive(app, file.name, File(part)) else app.downloads.receive(file, File(part))

    /** Handy und Computer spielen zugleich; das hört die Wiedergabe und steuert es. */
    var onTogether: ((SyncDuet) -> Unit)? = null
    var onPlayingThere: ((DuetNow) -> Unit)? = null
    var onApart: ((name: String, failed: Boolean) -> Unit)? = null

    /** Was auf welchem Gerät zu hören ist, solange zwei spielen; sonst null. */
    var side by mutableStateOf<DuetSide?>(null)
        private set
    /** So viele Millisekunden früher als der Computer spielt das Handy. */
    var shift by mutableIntStateOf(0)
        private set
    private var duet: SyncDuet? = null

    /** Spielt mit diesem Computer zugleich. */
    fun playTogether(id: String) = start().together(id)

    fun choose(side: DuetSide) {
        this.side = side
        duet?.side(side)
    }

    fun move(millis: Int) {
        shift = millis
        duet?.shift(millis)
    }

    override fun together(duet: SyncDuet) {
        main.post {
            this.duet = duet
            side = DuetSide.BOTH
            // Ohne Wiedergabe gibt es hier nichts mitzuspielen.
            onTogether?.invoke(duet) ?: duet.end()
        }
    }

    override fun playingThere(now: DuetNow) {
        main.post {
            if (side == null) return@post
            side = now.side
            shift = now.shift
            onPlayingThere?.invoke(now)
        }
    }

    override fun apart(name: String, failed: Boolean) {
        main.post {
            side = null
            duet = null
            onApart?.invoke(name, failed)
        }
    }

    fun part(id: String) = start().part(id)

    fun reach(anywhere: Boolean) = start().reach(anywhere)

    override fun post(job: SyncJob) {
        main.post {
            job.use { it.run(app.repository.shared()) }?.let(::take)
        }
    }

    override fun changed(view: SyncView) {
        main.post {
            if (service == null) return@post
            this.view = view
            announce(view.beacon.takeIf { view.devices.isNotEmpty() })
        }
    }

    private fun take(shared: String) {
        val repository = app.repository
        val last = repository.lastClip?.let { CLIP + it }
        val before = last?.let(repository::position)
        repository.share(shared)
        val after = last?.let(repository::position) ?: return
        if (after != before && after > 0) onMoved?.invoke(last, after)
    }

    /** Sagt im WLAN, wo dieses Handy ist. Der Computer sucht danach und braucht so keine Ausnahme in seiner Firewall. */
    private fun announce(beacon: SyncBeacon?) {
        val wanted = beacon?.takeUnless { needsPermission }
        if (wanted == announced) return
        val nsd = app.getSystemService(NsdManager::class.java)
        announcement?.let { runCatching { nsd.unregisterService(it) } }
        announcement = null
        announced = wanted
        if (wanted == null) return
        val info = NsdServiceInfo().apply {
            serviceName = wanted.name
            serviceType = SERVICE
            port = wanted.port.toInt()
        }
        val listener = object : NsdManager.RegistrationListener {
            override fun onRegistrationFailed(info: NsdServiceInfo, errorCode: Int) {
                Log.w("SwissEcho", "Ankündigung im WLAN: Fehler $errorCode")
            }

            override fun onUnregistrationFailed(info: NsdServiceInfo, errorCode: Int) = Unit
            override fun onServiceRegistered(info: NsdServiceInfo) = Unit
            override fun onServiceUnregistered(info: NsdServiceInfo) = Unit
        }
        announcement = listener
        nsd.registerService(info, NsdManager.PROTOCOL_DNS_SD, listener)
    }
}
