package ch.swissecho

import android.content.pm.PackageManager
import androidx.camera.camera2.Camera2Config
import androidx.camera.core.CameraSelector
import androidx.camera.core.CameraXConfig
import android.annotation.SuppressLint
import android.app.Application
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.util.LruCache
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import ch.swissecho.playback.CLIP
import ch.swissecho.visuals.mark
import java.io.File
import java.security.MessageDigest
import kotlin.concurrent.thread
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import uniffi.swissecho.Catalog
import uniffi.swissecho.Habit
import uniffi.swissecho.Moment
import uniffi.swissecho.Region
import uniffi.swissecho.Station
import uniffi.swissecho.Wish
import uniffi.swissecho.matching
import android.content.BroadcastReceiver
import android.content.Intent
import android.content.IntentFilter
import androidx.core.content.ContextCompat

open class App : Application(), CameraXConfig.Provider {
    val settings by lazy { Settings(this) }
    val whereabouts by lazy { Whereabouts(this) }
    val downloads by lazy { Downloads(this, settings) }
    val learning by lazy { Learning(this, settings) }
    private val loading = lazy { Repository(this, settings, learning) }
    val repository by loading
    val devices by lazy { Devices(this) }

    /** Ob der Katalog schon gelesen ist; vorher würde der Zugriff den Hauptthread aufhalten. */
    val ready: Boolean get() = loading.isInitialized()

    override fun onCreate() {
        super.onCreate()
        if (unlocked) return warm()
        // Vor dem ersten Entsperren läuft hier höchstens der Wecker; alles andere ist noch verschlüsselt.
        val unlocking = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                unregisterReceiver(this)
                warm()
            }
        }
        ContextCompat.registerReceiver(this, unlocking, IntentFilter(Intent.ACTION_USER_UNLOCKED), ContextCompat.RECEIVER_NOT_EXPORTED)
    }

    /** Für den QR-Code genügt die Kamera hinten; die andern gar nicht erst zu suchen, öffnet sie schneller. */
    @SuppressLint("UnsupportedChromeOsCameraSystemFeature") // Ohne Kamera hinten gilt jede andere.
    override fun getCameraXConfig(): CameraXConfig = CameraXConfig.Builder.fromConfig(Camera2Config.defaultConfig()).apply {
        if (packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA)) setAvailableCamerasLimiter(CameraSelector.DEFAULT_BACK_CAMERA)
    }.build()

    private fun warm() {
        Podcasts.remember(this)
        // Der Katalog braucht einen Moment; bis die Oberfläche steht, ist er meist schon da.
        thread(name = "Katalog") { News.schedule(this, repository.podcasts) }
        // Muss schon horchen, bevor das erste Fenster aufgeht.
        devices
    }
}

val Context.repository: Repository get() = (applicationContext as App).repository
val Context.downloads: Downloads get() = (applicationContext as App).downloads
val Context.devices: Devices get() = (applicationContext as App).devices
val Context.learning: Learning get() = (applicationContext as App).learning
val Context.whereabouts: Whereabouts get() = (applicationContext as App).whereabouts
val Context.settings: Settings get() = (applicationContext as App).settings

/** Ein Titel, den ein Sender mitgeschickt hat. */
data class Played(val time: Long, val station: String, val title: String)

private const val HISTORY = 100
private const val RECENT = 12
private const val SEEN = 300

/** Längster Suchtext. */
private const val QUERY = 100

/** Senderkatalog aus dem Rust-Kern, eigene Sender, Favoriten und Icons. */
class Repository(private val context: Context, private val settings: Settings, private val learning: Learning) {
    private val prefs = context.getSharedPreferences("swissecho", Context.MODE_PRIVATE)
    val downloaded = File(context.filesDir, "catalog.json")

    @Volatile
    private var catalog = load()
    private var own by mutableStateOf(loadOwn())
    private var listed by mutableStateOf(catalog.search("", null, null, null))

    // Wird auch von Binder-Threads gelesen, darum als fertige Tabelle ausgetauscht.
    @Volatile
    private var byId = index(listed)

    /** Auch unter früheren Kennungen, seit doppelte Einträge zusammengelegt sind. */
    private fun index(list: List<Station>): Map<String, Station> =
        list.flatMap { s -> s.aliases.map { it to s } }.toMap() + list.associateBy { it.id }

    var groups by mutableStateOf(loadGroups())
        private set

    /** Kennungen aller Favoriten, zum schnellen Nachschlagen. */
    val favorites: Set<String> get() = groups.flatMapTo(mutableSetOf()) { it.ids }

    /** Frühere Versionen kannten nur eine ungeordnete Menge. */
    private fun loadGroups(): List<Group> {
        val stored = prefs.getString("groups", null)?.let { runCatching { groupsFrom(JSONArray(it)) }.getOrNull() }
        if (stored != null) return stored
        val old = prefs.getStringSet("favorites", emptySet())!!
        return listOf(Group("", listed.map { it.id }.filter { it in old } + own.map { it.id }.filter { it in old }))
    }

    fun arrange(list: List<Group>) {
        groups = tidy(list)
        prefs.edit().putString("groups", toJson(groups).toString()).apply()
    }

    /** Heutige Kennung eines Senders, der früher unter einer anderen geführt wurde. */
    private fun canonical(id: String) = station(id)?.id ?: id

    /** Stellt Gespeichertes auf die heutigen Kennungen um. */
    private fun adopt() {
        val renewed = groups.map { g -> g.copy(ids = g.ids.map(::canonical).distinct()) }
        if (renewed != groups) arrange(renewed)
        recentIds = recentIds.map(::canonical).distinct()
        if (settings.alarmStation.isNotEmpty()) settings.alarmStation = canonical(settings.alarmStation)
    }

    /** Von Hand gemerkte Titel, neuste zuerst. */
    var saved by mutableStateOf(loadTitles("saved"))
        private set

    fun isSaved(title: String) = saved.any { it.title == title }

    fun toggleSaved(station: String, title: String) {
        saved = if (isSaved(title)) saved.filter { it.title != title } else listOf(Played(System.currentTimeMillis(), station, title)) + saved
        prefs.edit().putString("saved", titlesJson(saved).toString()).apply()
    }

    var history by mutableStateOf(loadTitles("history"))
        private set
    private var recentIds by mutableStateOf(prefs.getString("recent", "")!!.split(',').filter { it.isNotEmpty() })
    val recent: List<Station> get() = recentIds.mapNotNull(::station)

    fun forgetRecent(id: String) {
        recentIds = recentIds - id
        prefs.edit().putString("recent", recentIds.joinToString(",")).apply()
    }

    init {
        adopt()
    }

    /** Merkt sich einen Titel; Wiederholungen und der blosse Sendername zählen nicht. */
    fun addTitle(station: Station, title: String) {
        val clean = songOf(station, title) ?: return
        if (history.firstOrNull()?.let { it.title.equals(clean, ignoreCase = true) && it.station == station.name } == true) return
        history = (listOf(Played(System.currentTimeMillis(), station.name, clean)) + history).take(HISTORY)
        prefs.edit().putString("history", titlesJson(history).toString()).apply()
    }

    fun clearHistory() {
        history = emptyList()
        prefs.edit().remove("history").apply()
    }

    private fun titlesJson(list: List<Played>) =
        JSONArray(list.map { JSONObject().put("t", it.time).put("s", it.station).put("n", it.title) })

    private fun loadTitles(key: String): List<Played> = runCatching { titlesFrom(JSONArray(prefs.getString(key, "[]"))) }.getOrDefault(emptyList())

    private fun titlesFrom(json: JSONArray): List<Played> =
        List(json.length()) { i -> json.getJSONObject(i).let { Played(it.getLong("t"), it.getString("s"), it.getString("n")) } }

    /** Gemerkte Podcasts, der zuletzt hinzugefügte zuerst. */
    var podcasts by mutableStateOf(runCatching { Podcasts.fromJson(JSONArray(prefs.getString("podcasts", "[]"))) }.getOrDefault(emptyList()))
        private set

    fun follows(show: Show) = podcasts.any { it.id == show.id }

    fun toggleFollow(show: Show) = storePodcasts(if (follows(show)) podcasts.filter { it.id != show.id } else listOf(show) + podcasts)

    private fun storePodcasts(list: List<Show>) {
        podcasts = list
        prefs.edit().putString("podcasts", Podcasts.toJson(list).toString()).apply()
        News.schedule(context, list)
    }

    /** Zuletzt gehörte Folgen; angezeigt werden nur jene, die noch nicht fertig sind. */
    var started by mutableStateOf(loadStarted())
        private set

    private fun loadStarted(): List<Started> = runCatching {
        val json = JSONArray(prefs.getString("started", "[]"))
        List(json.length()) { i ->
            json.getJSONObject(i).let { Started(it.getString("u"), it.getString("t"), it.getString("s"), it.getString("i"), it.getLong("d"), it.optString("p")) }
        }
    }.getOrDefault(emptyList())

    fun rememberStarted(entry: Started) {
        // Ohne Längenangabe des Feeds bleibt eine früher gemessene stehen.
        val known = started.firstOrNull { it.url == entry.url }
        started = (listOf(entry.copy(duration = maxOf(entry.duration, known?.duration ?: 0), showId = entry.showId.ifEmpty { known?.showId.orEmpty() })) + started.filter { it.url != entry.url })
        // Mit dem Eintrag geht auch die gemerkte Stelle, ausser die Folge liegt noch auf dem Gerät.
        val gone = started.drop(20).filter { context.downloads.find("", it.url) == null }
        if (gone.isNotEmpty()) positions.edit().apply { gone.forEach { remove(CLIP + it.url) } }.apply()
        started = started.take(20)
        storeStarted()
        markSeen(entry.url)
    }

    /** Folgen, die schon einmal liefen oder weggeräumt wurden, gelten nicht mehr als neu. */
    var seen by mutableStateOf(prefs.getString("seen", "").orEmpty().split('\n').filter { it.isNotEmpty() }.toSet())
        private set

    fun markSeen(key: String) {
        if (key in seen) return
        seen = (seen + key).toList().takeLast(SEEN).toSet()
        prefs.edit().putString("seen", seen.joinToString("\n")).apply()
    }

    /** Aus dem Posteingang weggeräumte Folgen. */
    var cleared by mutableStateOf(prefs.getString("cleared", "").orEmpty().split('\n').filter { it.isNotEmpty() }.toSet())
        private set

    fun clearAway(key: String) {
        cleared = (cleared + key).toList().takeLast(SEEN).toSet()
        prefs.edit().putString("cleared", cleared.joinToString("\n")).apply()
        markSeen(key)
    }

    /** Nimmt eine Folge aus "Weiterhören" und vergisst die Stelle. */
    fun forgetStarted(url: String) {
        started = started.filter { it.url != url }
        storeStarted()
        positions.edit().remove(CLIP + url).apply()
        markSeen(url)
    }

    private fun storeStarted() {
        val json = started.map { JSONObject().put("u", it.url).put("t", it.title).put("s", it.show).put("i", it.image).put("d", it.duration).put("p", it.showId) }
        prefs.edit().putString("started", JSONArray(json).toString()).apply()
    }

    private val positions = context.getSharedPreferences("positions", Context.MODE_PRIVATE)

    /** Wo eine Folge weitergeht; fast fertig gehörte beginnen wieder von vorn. */
    fun position(id: String): Long = positions.getLong(id, 0)

    fun rememberPosition(id: String, position: Long, duration: Long) {
        val edit = positions.edit()
        if (position < 10_000 || duration > 0 && position > duration - 20_000) edit.remove(id) else edit.putLong(id, position)
        edit.apply()
    }

    fun exportBackup(): String = JSONObject()
        .put("swissecho", 1)
        .put("favorites", JSONArray(groups.flatMap { it.ids }))
        .put("groups", toJson(groups))
        .put("saved", titlesJson(saved))
        .put("own", ownJson(own))
        .put("podcasts", Podcasts.toJson(podcasts))
        .put("region", settings.region)
        .put("genres", JSONArray(settings.genres.sorted()))
        .toString(2)

    /** Was der Abgleich mit dem Computer teilt, in den Namen des Rust-Kerns (`Shared` in `sync.rs`). */
    fun shared(): String = JSONObject()
        .put("groups", toJson(groups))
        .put("own", ownJson(own))
        .put("saved", titlesJson(saved))
        .put("podcasts", Podcasts.toJson(podcasts))
        .put("started", JSONArray(started.map {
            JSONObject().put("url", it.url).put("title", it.title).put("show", it.show).put("show_id", it.showId)
                .put("image", it.image).put("duration", it.duration).put("position", position(CLIP + it.url))
        }))
        .put("seen", JSONArray(seen))
        .put("cleared", JSONArray(cleared))
        .put("region", settings.region)
        .put("genres", JSONArray(settings.genres.sorted()))
        .toString()

    /** Übernimmt den gemeinsamen Bestand nach einem Abgleich. */
    fun share(shared: String) {
        val json = JSONObject(shared)
        fun strings(key: String) = json.getJSONArray(key).let { a -> List(a.length()) { a.getString(it) } }
        storeOwn(stationsFrom(json.getJSONArray("own")))
        storePodcasts(Podcasts.fromJson(json.getJSONArray("podcasts")))
        saved = titlesFrom(json.getJSONArray("saved"))
        prefs.edit().putString("saved", titlesJson(saved).toString()).apply()
        val places = json.getJSONArray("started").let { a -> List(a.length()) { a.getJSONObject(it) } }.associate { o ->
            Started(o.getString("url"), o.getString("title"), o.getString("show"), o.getString("image"), o.getLong("duration"), o.getString("show_id")) to o.getLong("position")
        }
        // Mit dem Eintrag geht auch die gemerkte Stelle, ausser die Folge liegt noch auf dem Gerät.
        val kept = places.keys.mapTo(mutableSetOf()) { it.url }
        val gone = started.filter { it.url !in kept && context.downloads.find("", it.url) == null }
        val edit = positions.edit()
        gone.forEach { edit.remove(CLIP + it.url) }
        places.forEach { (entry, at) -> if (at > 0) edit.putLong(CLIP + entry.url, at) else edit.remove(CLIP + entry.url) }
        edit.apply()
        started = places.keys.toList()
        storeStarted()
        seen = strings("seen").toSet()
        cleared = strings("cleared").toSet()
        prefs.edit().putString("seen", seen.joinToString("\n")).putString("cleared", cleared.joinToString("\n")).apply()
        settings.region = json.getString("region")
        settings.genres = strings("genres").toSet()
        arrange(groupsFrom(json.getJSONArray("groups")).map { g -> g.copy(ids = g.ids.map(::canonical).distinct()) })
    }

    /** Übernimmt eine Sicherung ganz oder gar nicht; vorhandene Favoriten bleiben erhalten. */
    fun importBackup(text: String): Boolean = runCatching {
        val json = JSONObject(text)
        check(json.getInt("swissecho") == 1)
        fun strings(key: String) = json.getJSONArray(key).let { a -> List(a.length()) { a.getString(it) } }
        val stations = json.getJSONArray("own").let { a -> List(a.length()) { a.getJSONObject(it) } }
            .map { customStation(it.getString("name").take(80), it.getString("url")) }
        check(stations.all { it.url.startsWith("https://") || it.url.startsWith("http://") })
        val restored = strings("favorites")
        val genres = strings("genres").toSet()
        val region = json.getString("region")
        check(region.isEmpty() || Region.entries.any { it.name == region })
        // Beides fehlt in Sicherungen älterer Versionen.
        val sorted = json.optJSONArray("groups")?.let(::groupsFrom) ?: listOf(Group("", restored))
        val titles = json.optJSONArray("saved")?.let(::titlesFrom).orEmpty()
        val shows = json.optJSONArray("podcasts")?.let(Podcasts::fromJson).orEmpty()
            .filter { s -> listOf("itunes:", "https://", "http://").any(s.id::startsWith) }
        storeOwn((own + stations).distinctBy { it.id })
        storePodcasts((podcasts + shows).distinctBy { it.id })
        arrange((groups + sorted).map { g -> g.copy(ids = g.ids.map(::canonical).distinct()) })
        saved = (saved + titles).distinctBy { it.title }.sortedByDescending { it.time }
        prefs.edit().putString("saved", titlesJson(saved).toString()).apply()
        settings.genres = genres
        settings.region = region
    }.isSuccess

    /** Katalog und eigene Sender, die meistgehörten zuerst. */
    val all: List<Station> by derivedStateOf { listed + own }
    val ownCount: Int get() = own.size
    val built: String get() = catalog.built()

    /** Die neuste Version der App, falls diese hier älter ist. */
    val newer: String? get() = catalog.newer(BuildConfig.VERSION_NAME)

    private fun bundled(): String = context.assets.open("catalog.json").bufferedReader().use { it.readText() }

    /** Der heruntergeladene Katalog gilt nur, wenn er neuer als der mitgelieferte ist. */
    private fun load(): Catalog {
        val shipped = Catalog(bundled())
        val update = runCatching { Catalog(downloaded.readText()) }.getOrNull()
        return if (update != null && update.built() >= shipped.built()) update else shipped
    }

    /** Liest den Katalog neu; gelesen wird im Hintergrund, ausgetauscht im Hauptthread. */
    suspend fun reload() {
        val (next, list) = withContext(Dispatchers.IO) { load().let { it to it.search("", null, null, null) } }
        withContext(Dispatchers.Main) {
            catalog = next
            byId = index(list)
            listed = list
            adopt()
        }
    }

    /** Weckt, wenn weder ein Wecksender gewählt noch je einer gehört wurde: der erste Favorit. */
    val wakeStation: Station? get() = favorites.firstNotNullOfOrNull(::station)

    fun station(id: String): Station? = byId[id] ?: own.firstOrNull { it.id == id || id in it.aliases }

    fun search(text: String, region: Region?, genre: String?, canton: String?): List<Station> {
        // Der Text kann von einer anderen App kommen; kein Sendername ist so lang.
        val query = text.take(QUERY)
        val mine = if (region == null && genre == null && canton == null) {
            matching(own.map { it.name }, query).map { own[it.toInt()] }
        } else {
            emptyList()
        }
        return mine + catalog.search(query, region, genre, canton)
    }

    private var popularIds by mutableStateOf(prefs.getString("popular", "").orEmpty().split(",").filter { it.isNotEmpty() })

    /** Wann die Rangliste zuletzt geladen wurde. */
    val popularTime: Long get() = prefs.getLong("popularTime", 0)

    fun storePopular(ids: List<String>) {
        popularIds = ids
        prefs.edit().putString("popular", ids.joinToString(",")).putLong("popularTime", System.currentTimeMillis()).apply()
    }

    /**
     * Die meistgewählten Sender aus [Charts]; bis zum ersten Laden in der Reihenfolge des Katalogs.
     * Von jeder Senderfamilie kommt nur der stärkste, sonst füllte eine die Reihe allein.
     */
    fun popular(): List<Station> = (popularIds.mapNotNull(::station) + listed).distinctBy(Station::family).take(10)

    /** Vorschläge nach Sprachregion und Lieblingsgenres, die Reihenfolge bleibt sonst erhalten. */
    fun suggested(): List<Station> {
        val region = Region.entries.firstOrNull { it.name == settings.region }
        val genres = settings.genres
        return all.sortedByDescending {
            (if (it.region == region) 2 else 0) + (if (it.genres.any(genres::contains)) 1 else 0)
        }
    }

    /**
     * Persönliche Vorschläge für [now]. Was in [hidden] steht, kommt nur, wenn es zu dieser
     * Tageszeit Gewohnheit ist.
     */
    fun forYou(now: Moment, limit: Int, hidden: Collection<String> = emptyList()): List<Station> {
        val region = Region.entries.firstOrNull { it.name == settings.region }
        val wish = Wish(region, settings.genres.toList(), hidden.toList(), limit.toUInt())
        return catalog.suggest(learning.taste, wish, now).mapNotNull(::station)
    }

    /** Womit das Hören jetzt am ehesten beginnt: der gewohnte Sender dieser Tageszeit, sonst der letzte. */
    fun fitting(): Station? = learning.taste.habit(moment())?.let(::station) ?: lastStation

    /** Was gelernt wurde, in Sendern dieses Katalogs. */
    fun habits(): List<Habit> = catalog.habits(learning.known, moment().day)

    var lastStation: Station?
        get() = prefs.getString("last", null)?.let(::station)
        set(value) {
            if (value == null) return
            recentIds = (listOf(value.id) + recentIds.filter { it != value.id }).take(RECENT)
            lastClip = null
            prefs.edit().putString("last", value.id).putString("recent", recentIds.joinToString(",")).apply()
        }

    /** Adresse der Folge, die zuletzt lief; leer, wenn seither ein Sender lief. */
    var lastClip: String?
        get() = prefs.getString("lastClip", null)
        set(value) {
            if (value != prefs.getString("lastClip", null)) prefs.edit().putString("lastClip", value).apply()
        }

    fun favoriteStations(): List<Station> = groups.flatMap { it.ids }.mapNotNull(::station)

    /** Wie viele Sender einen sparsamen Stream anbieten. */
    val thriftyCount: Int get() = listed.count { it.low.isNotEmpty() }

    fun toggleFavorite(id: String) {
        arrange(
            if (id in favorites) groups.map { it.copy(ids = it.ids - id) }
            else groups.mapIndexed { i, g -> if (i == 0) g.copy(ids = g.ids + id) else g },
        )
    }

    fun customStation(name: String, url: String) = Station(
        id = "custom-" + digest(url),
        name = name, url = url, homepage = "", genres = emptyList(), region = Region.OTHER,
        canton = "", codec = "", bitrate = 0u, hls = url.substringBefore('?').endsWith(".m3u8"),
        lat = null, lon = null, logo = "", low = "", channel = "", feeds = emptyList(),
        alternates = emptyList(),
        // Bis Version 0.9.1 war die Kennung so kurz, dass zwei Adressen dieselbe bekommen konnten.
        aliases = listOf("custom-" + url.hashCode().toUInt().toString(16)),
    )

    private fun digest(text: String) =
        MessageDigest.getInstance("SHA-256").digest(text.encodeToByteArray()).take(10).joinToString("") { "%02x".format(it) }

    fun saveOwn(station: Station) = storeOwn(own.filter { it.id != station.id } + station)

    fun clearOwn() {
        val gone = own.mapTo(mutableSetOf()) { it.id }
        storeOwn(emptyList())
        arrange(groups.map { g -> g.copy(ids = g.ids - gone) })
        recentIds = recentIds - gone
        if (settings.alarmStation in gone) settings.alarmStation = ""
    }

    private fun storeOwn(list: List<Station>) {
        own = list
        prefs.edit().putString("own", ownJson(list).toString()).apply()
    }

    private fun ownJson(list: List<Station>) = JSONArray(list.map { JSONObject().put("name", it.name).put("url", it.url) })

    private fun stationsFrom(json: JSONArray): List<Station> =
        List(json.length()) { json.getJSONObject(it).let { o -> customStation(o.getString("name"), o.getString("url")) } }

    private fun loadOwn(): List<Station> = runCatching {
        stationsFrom(JSONArray(prefs.getString("own", "[]")))
    }.getOrDefault(emptyList())

    private val logos = object : LruCache<String, Bitmap>(8 shl 20) {
        override fun sizeOf(key: String, value: Bitmap) = value.allocationByteCount
    }

    fun cachedLogo(station: Station): Bitmap? = logos.get(station.id)

    /** Icon des Senders; ohne eigenes Logo ein gestaltetes Kürzel. Nicht im Hauptthread aufrufen. */
    fun loadLogo(station: Station): Bitmap {
        logos.get(station.id)?.let { return it }
        val bitmap = station.logo.ifEmpty { null }?.let { file ->
            runCatching { context.assets.open("logos/$file").use(BitmapFactory::decodeStream) }.getOrNull()
        } ?: mark(station)
        logos.put(station.id, bitmap)
        return bitmap
    }

    /**
     * Auswahl für die Einrichtung: die meistgehörten Sender der Sprachregion, der stärkste zuerst.
     * Die ersten zwei sind vorgewählt, SRF ist immer dabei.
     */
    fun starters(): List<Station> {
        val german = listOf(
            "Radio SRF 1", "Radio SRF 3", "Radio Swiss Pop", "SRF Musikwelle", "Radio Pilatus",
            "Radio 24", "Energy Zürich (NRJ)", "Radio Zürisee", "Radio Central", "Radio FM1",
        )
        val names = when (settings.region) {
            Region.FR.name -> listOf(
                "RTS La Première", "Radio SRF 3", "Radio Swiss Pop", "LFM", "RTS Option Musique", "One FM",
                "Rhône FM", "Rouge FM", "RTS Couleur 3", "RadioFr. Fribourg", "Radio Lac",
            )
            Region.IT.name -> listOf(
                "RSI Rete Uno", "Radio SRF 3", "Radio 3i", "Radio Ticino", "RSI Rete Tre", "Radio Swiss Pop",
                "RSI Rete Due", "Radio Ticino Pop", "Radio Swiss Jazz", "Radio Svizzera Classica",
            )
            // Für die rätoromanische Schweiz gibt es keine eigene Messung.
            Region.RM.name -> listOf("RTR Radio Rumantsch", "Radio SRF 3") + (german - "Radio SRF 3").take(8)
            else -> german
        }
        return names.mapNotNull { name -> all.firstOrNull { it.name == name } }
    }
}

/** Gemeinsamer Name von Ablegern wie "1.FM - Blues Radio" und "1.FM - Deep House Radio". */
val Station.family: String get() = name.substringBefore(" - ").let { if (it.startsWith("1.FM", ignoreCase = true)) "1.FM" else it }
