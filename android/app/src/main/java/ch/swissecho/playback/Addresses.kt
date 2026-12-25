package ch.swissecho.playback

import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.HttpDataSource
import androidx.media3.exoplayer.upstream.DefaultLoadErrorHandlingPolicy
import androidx.media3.exoplayer.upstream.LoadErrorHandlingPolicy
import uniffi.swissecho.Station

/**
 * Alle Adressen eines Senders in der Reihenfolge, in der sie versucht werden:
 * zuerst die passende zur Tonqualität, dann die andere, dann Ersatzadressen.
 */
fun addresses(station: Station, thrifty: Boolean): List<String> {
    val main = listOf(station.low, station.url).filter { it.isNotEmpty() }
    return ((if (thrifty) main else main.reversed()) + station.alternates).distinct()
}

/** Wartezeit vor Versuch Nummer [attempt]: erst kurz, dann höchstens eine halbe Minute. */
fun retryDelay(attempt: Int): Long = (1000L shl attempt.coerceIn(0, 5)).coerceAtMost(30_000)

/** Ob der Server die Adresse klar abgelehnt hat (nicht gefunden, gesperrt, entfernt). */
@OptIn(UnstableApi::class)
fun refused(error: Throwable): Boolean = generateSequence(error) { it.cause }.take(10)
    .any { it is HttpDataSource.InvalidResponseCodeException && it.responseCode in listOf(401, 403, 404, 410) }

/** Abgelehnte und gesperrte Verbindungen meldet der Player sofort, statt sie still zu wiederholen. */
@UnstableApi
object Decisive : DefaultLoadErrorHandlingPolicy() {
    override fun getRetryDelayMsFor(loadErrorInfo: LoadErrorHandlingPolicy.LoadErrorInfo): Long {
        val error = loadErrorInfo.exception
        return if (refused(error) || isMetered(error)) C.TIME_UNSET else super.getRetryDelayMsFor(loadErrorInfo)
    }
}
