package ch.swissecho.playback

import android.content.Context
import android.net.nsd.DiscoveryRequest
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.util.Log
import androidx.annotation.RequiresApi
import java.net.Inet4Address
import java.net.InetAddress

private const val SERVICE = "_googlecast._tcp"

/** Seit Android 17 wählt man im Fenster des Systems; die App sieht nur das gewählte Gerät und braucht keine Berechtigung. */
val systemPicksSpeaker: Boolean get() = Build.VERSION.SDK_INT >= Build.VERSION_CODES.CINNAMON_BUN

@Suppress("DEPRECATION") // hostAddresses gibt es erst seit Android 14.
private fun NsdServiceInfo.speaker(): Speaker? {
    val hosts: List<InetAddress> = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) hostAddresses else listOfNotNull(host)
    val address = (hosts.firstOrNull { it is Inet4Address } ?: hosts.firstOrNull())?.hostAddress ?: return null
    val name = attributes["fn"]?.toString(Charsets.UTF_8)?.ifBlank { null } ?: serviceName
    return Speaker(name, address, port, if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) network else null)
}

/** Öffnet die Geräteauswahl des Systems. */
@RequiresApi(Build.VERSION_CODES.CINNAMON_BUN)
fun pickSpeaker(context: Context, onPicked: (Speaker) -> Unit, onFailed: () -> Unit) {
    val nsd = context.getSystemService(NsdManager::class.java)
    val request = DiscoveryRequest.Builder(SERVICE).setFlags(DiscoveryRequest.FLAG_SHOW_PICKER).setDisplayNameAttribute("fn").build()
    nsd.registerServiceInfoCallback(request, context.mainExecutor, object : NsdManager.ServiceInfoCallback {
        private var picked = false

        override fun onServiceUpdated(serviceInfo: NsdServiceInfo) {
            val speaker = serviceInfo.speaker()
            if (picked || speaker == null) return
            picked = true
            nsd.unregisterServiceInfoCallback(this)
            onPicked(speaker)
        }

        override fun onServiceInfoCallbackRegistrationFailed(errorCode: Int) {
            Log.w("SwissEcho", "Geräteauswahl: Fehler $errorCode")
            onFailed()
        }

        override fun onServiceLost() = Unit

        override fun onServiceInfoCallbackUnregistered() = Unit
    })
}

/** Sucht bis Android 16 selbst nach Geräten, solange die Liste offen ist. */
class SpeakerSearch(context: Context, private val onFound: (List<Speaker>) -> Unit) {
    private val nsd = context.getSystemService(NsdManager::class.java)
    private val main = Handler(Looper.getMainLooper())
    private val found = sortedMapOf<String, Speaker>()
    private val queue = ArrayDeque<NsdServiceInfo>()
    private var resolving = false
    private var stopped = false

    private val listener = object : NsdManager.DiscoveryListener {
        override fun onServiceFound(info: NsdServiceInfo) = onMain {
            queue += info
            next()
        }

        override fun onServiceLost(info: NsdServiceInfo) = onMain {
            if (found.remove(info.serviceName) != null) onFound(found.values.toList())
        }

        override fun onStartDiscoveryFailed(serviceType: String, errorCode: Int) {
            Log.w("SwissEcho", "Gerätesuche: Fehler $errorCode")
        }

        override fun onStopDiscoveryFailed(serviceType: String, errorCode: Int) = Unit
        override fun onDiscoveryStarted(serviceType: String) = Unit
        override fun onDiscoveryStopped(serviceType: String) = Unit
    }

    init {
        nsd.discoverServices(SERVICE, NsdManager.PROTOCOL_DNS_SD, listener)
    }

    fun stop() {
        stopped = true
        runCatching { nsd.stopServiceDiscovery(listener) }
    }

    private fun onMain(what: () -> Unit) {
        main.post { if (!stopped) what() }
    }

    /** Ältere Geräte lösen nur eine Adresse aufs Mal auf. */
    @Suppress("DEPRECATION")
    private fun next() {
        if (resolving) return
        val info = queue.removeFirstOrNull() ?: return
        resolving = true
        nsd.resolveService(info, object : NsdManager.ResolveListener {
            override fun onServiceResolved(resolved: NsdServiceInfo) = onMain {
                resolved.speaker()?.let { found[info.serviceName] = it }
                onFound(found.values.toList())
                resolving = false
                next()
            }

            override fun onResolveFailed(info: NsdServiceInfo, errorCode: Int) = onMain {
                resolving = false
                next()
            }
        })
    }
}
