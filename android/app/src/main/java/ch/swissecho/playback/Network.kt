package ch.swissecho.playback

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.os.Handler
import java.io.IOException

/** Das Netz kostet Daten, erlaubt ist aber nur WLAN. */
class MeteredException : IOException("Nur über WLAN erlaubt")

/** Ob [error] oder eine seiner Ursachen von der Einstellung "Nur über WLAN" kommt. */
fun isMetered(error: Throwable?): Boolean = generateSequence(error) { it.cause }.take(8).any { it is MeteredException }

/** Beobachtet das Netz des Geräts und meldet Änderungen gesammelt an [onChange]. */
class NetworkWatch(context: Context, private val handler: Handler, private val onChange: () -> Unit) {
    private val manager = context.getSystemService(ConnectivityManager::class.java)

    /** Ob überhaupt ein Netz da ist. */
    @Volatile
    var online = manager.activeNetwork != null
        private set

    /** Ob das Netz Daten kostet. */
    @Volatile
    var metered = manager.isActiveNetworkMetered
        private set

    // Beim Wechsel zwischen WLAN und Mobilnetz kommen mehrere Meldungen kurz nacheinander.
    private val settled = Runnable(onChange)

    private val callback = object : ConnectivityManager.NetworkCallback() {
        override fun onCapabilitiesChanged(network: Network, capabilities: NetworkCapabilities) =
            update(true, !capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED))

        override fun onLost(network: Network) = update(false, metered)
    }

    init {
        manager.registerDefaultNetworkCallback(callback)
    }

    private fun update(online: Boolean, metered: Boolean) {
        if (online == this.online && metered == this.metered) return
        this.online = online
        this.metered = metered
        handler.removeCallbacks(settled)
        handler.postDelayed(settled, 1200)
    }

    fun release() {
        handler.removeCallbacks(settled)
        manager.unregisterNetworkCallback(callback)
    }
}
