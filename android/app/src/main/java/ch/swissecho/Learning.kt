package ch.swissecho

import android.content.Context
import android.net.ConnectivityManager
import android.os.SystemClock
import android.util.AtomicFile
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import uniffi.swissecho.Kind
import uniffi.swissecho.Known
import uniffi.swissecho.Moment
import uniffi.swissecho.Taste
import java.io.File
import java.time.DayOfWeek
import java.time.LocalDateTime

/** Tag, Stunde und Wochenende nach Ortszeit; genauer braucht es das Lernen nicht. */
fun moment(time: LocalDateTime = LocalDateTime.now()) =
    Moment(time.toLocalDate().toEpochDay().toInt(), time.hour.toUByte(), time.dayOfWeek >= DayOfWeek.SATURDAY)

/** Ob das Netz gerade Daten kostet. */
val Context.metered: Boolean get() = getSystemService(ConnectivityManager::class.java).isActiveNetworkMetered

/**
 * Persönliche Vorschläge. Gerechnet wird im Rust-Kern, abgelegt nur auf diesem Gerät: Der Ordner
 * ist von Sicherungen ausgenommen, und keine Anfrage ins Netz enthält etwas davon.
 */
class Learning(context: Context, private val settings: Settings) {
    private val file = AtomicFile(File(context.noBackupFilesDir, "taste.json"))
    private val stored = Taste(runCatching { file.readFully().decodeToString() }.getOrDefault(""))
    private val blank = Taste("")
    private val writer = CoroutineScope(SupervisorJob() + Dispatchers.IO.limitedParallelism(1))
    private var savedAt = SystemClock.elapsedRealtime()

    /** Steigt nur, wenn der Nutzer etwas ändert: Beim blossen Hören springt keine Seite um. */
    var revision by mutableIntStateOf(0)
        private set

    val on: Boolean get() = settings.personal

    /** Grundlage der Vorschläge; ausgeschaltet zählen nur Region und Genres. */
    val taste: Taste get() = if (on) stored else blank

    /** Das Gelernte zum Ansehen, auch wenn gerade nichts dazukommt. */
    val known: Taste get() = stored

    fun heard(kind: Kind, id: String, name: String, minutes: Float) {
        if (!on || id.isEmpty()) return
        stored.listen(kind, id, name, minutes, moment())
        if (SystemClock.elapsedRealtime() - savedAt > 5 * 60_000) save()
    }

    fun skipped(id: String) {
        if (on) stored.skip(id, moment().day)
    }

    fun less(kind: Kind, id: String, name: String, less: Boolean = true) {
        stored.setLess(kind, id, name, less, moment().day)
        revision++
        save()
    }

    fun hidden(kind: Kind): List<Known> = stored.less(kind)

    fun clear() {
        stored.clear()
        revision++
        writer.launch { file.delete() }
    }

    fun switch(on: Boolean) {
        settings.personal = on
        revision++
    }

    /** Schreibt den Stand; die Aufträge laufen der Reihe nach, damit Löschen das letzte Wort hat. */
    fun save() {
        savedAt = SystemClock.elapsedRealtime()
        writer.launch {
            // Erst hier gelesen: Nach dem Löschen ist nichts mehr zu schreiben.
            if (stored.isEmpty()) return@launch file.delete()
            val out = runCatching { file.startWrite() }.getOrElse { return@launch }
            runCatching {
                out.write(stored.json().encodeToByteArray())
                file.finishWrite(out)
            }.onFailure {
                file.failWrite(out)
                Log.w("SwissEcho", "Vorschläge", it)
            }
        }
    }
}

/**
 * Misst, was wirklich gehört wird. Erst ab zwei Minuten zählt es, dann von Anfang an; wer einen
 * Sender nach wenigen Sekunden gegen einen anderen tauscht, hat ihn weggeschaltet.
 */
class Ear(private val heard: (String, Float) -> Unit, private val skipped: (from: String, to: String) -> Unit) {
    private var item: String? = null
    private var running = false
    private var last = 0L
    private var total = 0L
    private var open = 0L

    /** [item] ist, was im Player steht, [now] eine gleichmässig laufende Uhr in Millisekunden. */
    fun update(item: String?, playing: Boolean, now: Long) {
        if (running) {
            total += now - last
            open += now - last
        }
        last = now
        running = playing && item != null
        val old = this.item
        if (old != null && total >= ENOUGH && open > 0) {
            heard(old, open / 60_000f)
            open = 0
        }
        if (item != old) {
            if (old != null && item != null && total in GLANCE..BRIEF) skipped(old, item)
            this.item = item
            total = 0
            open = 0
        }
    }

    private companion object {
        const val ENOUGH = 120_000L

        /** Kürzer ist nur Durchdrehen der Senderwahl, länger schon Zuhören. */
        const val GLANCE = 8_000L
        const val BRIEF = 60_000L
    }
}
