package ch.swissecho

import android.annotation.SuppressLint
import android.content.Context
import android.location.Location
import android.location.LocationManager
import android.os.CancellationSignal
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.ContextCompat
import androidx.core.location.LocationManagerCompat
import kotlin.coroutines.resume
import kotlin.math.hypot
import kotlin.math.roundToInt
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withTimeoutOrNull
import uniffi.swissecho.Station

/** Kantonshauptorte (Länge, Breite) als Ersatz für Sender ohne Koordinaten. */
val CANTONS = mapOf(
    "ZH" to (8.54f to 47.38f), "BE" to (7.45f to 46.95f), "LU" to (8.31f to 47.05f), "UR" to (8.64f to 46.88f),
    "SZ" to (8.65f to 47.02f), "OW" to (8.25f to 46.90f), "NW" to (8.37f to 46.96f), "GL" to (9.07f to 47.04f),
    "ZG" to (8.52f to 47.17f), "FR" to (7.16f to 46.81f), "SO" to (7.54f to 47.21f), "BS" to (7.59f to 47.56f),
    "BL" to (7.73f to 47.48f), "SH" to (8.63f to 47.70f), "AR" to (9.28f to 47.39f), "AI" to (9.41f to 47.33f),
    "SG" to (9.38f to 47.42f), "GR" to (9.53f to 46.85f), "AG" to (8.05f to 47.39f), "TG" to (8.90f to 47.56f),
    "TI" to (9.02f to 46.19f), "VD" to (6.63f to 46.52f), "VS" to (7.36f to 46.23f), "NE" to (6.93f to 46.99f),
    "GE" to (6.14f to 46.20f), "JU" to (7.34f to 47.37f),
)

/** Gewählter Ort: ein Kanton oder die ungefähre Lage des Geräts. */
data class Place(val canton: String, val lon: Float, val lat: Float)

/** Länge und Breite des Senders, sonst die seines Kantons. */
fun Station.position(): Pair<Float, Float>? {
    val x = lon
    val y = lat
    return if (x != null && y != null) x.toFloat() to y.toFloat() else CANTONS[canton]
}

/** Entfernung in Kilometern; für die Schweiz genügt die ebene Näherung. */
private fun kilometres(a: Pair<Float, Float>, lon: Float, lat: Float) = hypot((a.first - lon) * 76f, (a.second - lat) * 111f)

/** Sender rund um [place], die meistgehörten zuerst; der Umkreis wächst, bis genug da sind. */
fun near(stations: List<Station>, place: Place, count: Int = 12): List<Station> {
    if (place.canton.isNotEmpty()) {
        val own = stations.filter { it.canton == place.canton }
        if (own.size >= count / 2) return own.distinctBy(Station::family).take(count)
    }
    for (radius in listOf(25f, 45f, 80f)) {
        val found = stations.filter { s -> s.position()?.let { kilometres(it, place.lon, place.lat) <= radius } == true }.distinctBy(Station::family)
        if (found.size >= count / 2 || radius == 80f) return found.take(count)
    }
    return emptyList()
}

/** Merkt sich den Ort nur auf diesem Gerät; von Sicherungen ist er ausgenommen. */
class Whereabouts(private val context: Context) {
    private val prefs = context.getSharedPreferences("place", Context.MODE_PRIVATE)
    var place by mutableStateOf(read())
        private set

    private fun read(): Place? {
        if (!prefs.contains("lon")) return null
        return Place(prefs.getString("canton", "").orEmpty(), prefs.getFloat("lon", 0f), prefs.getFloat("lat", 0f))
    }

    private fun store(value: Place) {
        place = value
        prefs.edit().putString("canton", value.canton).putFloat("lon", value.lon).putFloat("lat", value.lat).apply()
    }

    fun choose(canton: String) {
        val (lon, lat) = CANTONS[canton] ?: return
        store(Place(canton, lon, lat))
    }

    /** Fragt das Gerät einmal nach seiner ungefähren Lage; die Berechtigung muss schon erteilt sein. */
    @SuppressLint("MissingPermission")
    suspend fun locate(): Boolean {
        val manager = context.getSystemService(LocationManager::class.java)
        val providers = manager.getProviders(true)
        val provider = listOf("fused", LocationManager.NETWORK_PROVIDER, LocationManager.GPS_PROVIDER).firstOrNull { it in providers }
        val found = runCatching {
            providers.mapNotNull(manager::getLastKnownLocation).maxByOrNull { it.time }
                ?.takeIf { System.currentTimeMillis() - it.time < 3_600_000 }
                ?: provider?.let { fresh(manager, it) }
        }.getOrNull() ?: return false
        // Auf rund einen Kilometer gerundet, genauer braucht es niemand.
        fun rough(v: Double) = (v * 100).roundToInt() / 100f
        store(Place("", rough(found.longitude), rough(found.latitude)))
        return true
    }

    @SuppressLint("MissingPermission")
    private suspend fun fresh(manager: LocationManager, provider: String): Location? = withTimeoutOrNull(15_000) {
        suspendCancellableCoroutine { waiting ->
            val signal = CancellationSignal()
            waiting.invokeOnCancellation { signal.cancel() }
            LocationManagerCompat.getCurrentLocation(manager, provider, signal, ContextCompat.getMainExecutor(context)) {
                if (waiting.isActive) waiting.resume(it)
            }
        }
    }
}
