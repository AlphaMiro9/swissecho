package ch.swissecho

import android.content.Context
import android.content.SharedPreferences
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.mutableStateOf
import kotlin.reflect.KProperty

enum class Buffer { FAST, NORMAL, SAFE }

/** AUTO spart nur in Netzen, in denen Daten kosten. */
enum class Quality { AUTO, HIGH, SAVER }

/** Alle Einstellungen, gespeichert und zugleich als Compose-Zustand lesbar. */
class Settings(context: Context) {
    private val prefs: SharedPreferences = context.getSharedPreferences("settings", Context.MODE_PRIVATE)

    private class Pref<T>(private val state: MutableState<T>, private val save: (T) -> Unit) {
        operator fun getValue(owner: Any, property: KProperty<*>): T = state.value
        operator fun setValue(owner: Any, property: KProperty<*>, value: T) {
            state.value = value
            save(value)
        }
    }

    private fun flag(key: String, default: Boolean) =
        Pref(mutableStateOf(prefs.getBoolean(key, default))) { prefs.edit().putBoolean(key, it).apply() }

    private fun number(key: String, default: Int) =
        Pref(mutableStateOf(prefs.getInt(key, default))) { prefs.edit().putInt(key, it).apply() }

    private fun time(key: String, default: Long) =
        Pref(mutableStateOf(prefs.getLong(key, default))) { prefs.edit().putLong(key, it).apply() }

    private fun text(key: String, default: String) =
        Pref(mutableStateOf(prefs.getString(key, default) ?: default)) { prefs.edit().putString(key, it).apply() }

    private inline fun <reified E : Enum<E>> choice(key: String, default: E) = Pref(
        mutableStateOf(enumValues<E>().firstOrNull { it.name == prefs.getString(key, null) } ?: default),
    ) { prefs.edit().putString(key, it.name).apply() }

    var onboarded by flag("onboarded", false)
    var autoplay by flag("autoplay", false)
    var wifiOnly by flag("wifiOnly", false)

    /** Den Knopf zeigen, wo es eine Folge auch als Video gibt. */
    var videos by flag("videos", false)
    var autoUpdate by flag("autoUpdate", true)
    /** Neue Folgen abonnierter Podcasts melden. */
    var news by flag("news", true)
    var buffer by choice("buffer", Buffer.FAST)
    var quality by choice("quality", Quality.AUTO)

    /** "DE", "FR", "IT", "RM" oder leer für alle. */
    var region by text("region", "")
    var genres by Pref(mutableStateOf(prefs.getStringSet("genres", emptySet())!!.toSet())) {
        prefs.edit().putStringSet("genres", it).apply()
    }

    /** Fünf Reglerwerte in Dezibel, mit Komma getrennt. */
    var equalizer by text("equalizer", "")

    var alarmEnabled by flag("alarmEnabled", false)
    var alarmMinutes by number("alarmMinutes", 7 * 60)
    var alarmStation by text("alarmStation", "")

    /** Wochentage als Bits, Montag zuerst; 0 heisst einmalig. */
    var alarmDays by number("alarmDays", EVERY_DAY)

    /** Bis wann der Wecker schlummert, 0 wenn nicht. */
    var alarmSnooze by time("alarmSnooze", 0)

    /** Vorschläge aus dem eigenen Hören; gelernt wird nur auf dem Gerät. */
    var personal by flag("personal", true)

    /** Tempo von Podcasts in Prozent. */
    var speed by number("speed", 100)

    /** Sender in der Suche als Kacheln statt als Liste. */
    var tiles by flag("tiles", true)

    /** Der Vorschlag, den Computer zu verbinden, kommt nur einmal. */
    var pairingOffered by flag("pairingOffered", false)

    /** Senderwahl im Player weggewischt. */
    var dialFolded by flag("dialFolded", false)

    /** Weitere Folgen im Player weggewischt. */
    var episodesFolded by flag("episodesFolded", false)
}
