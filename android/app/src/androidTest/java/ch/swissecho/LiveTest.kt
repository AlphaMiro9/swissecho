package ch.swissecho

import androidx.lifecycle.ViewModelProvider
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import ch.swissecho.playback.Recorder
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import kotlin.math.abs

/**
 * Prüft mit echten Sendern und läuft darum nur auf Wunsch: -e live 1.
 * Mit -e proxy <port> geht der Verkehr über einen Proxy am Computer (adb reverse).
 */
@androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)
@RunWith(AndroidJUnit4::class)
class LiveTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val context = instrumentation.targetContext
    private lateinit var vm: PlayerViewModel

    @Before
    fun open() {
        val args = InstrumentationRegistry.getArguments()
        assumeTrue(args.getString("live") != null)
        args.getString("proxy")?.let { port ->
            for (s in listOf("http", "https")) {
                System.setProperty("$s.proxyHost", "127.0.0.1")
                System.setProperty("$s.proxyPort", port)
            }
        }
        main { context.settings.onboarded = true; context.settings.pairingOffered = true }
        ActivityScenario.launch(MainActivity::class.java).onActivity { vm = ViewModelProvider(it)[PlayerViewModel::class.java] }
        Thread.sleep(1500)
    }

    private fun main(block: () -> Unit) = instrumentation.runOnMainSync(block)

    private fun await(what: String, seconds: Int = 20, test: () -> Boolean) {
        val end = System.currentTimeMillis() + seconds * 1000
        while (System.currentTimeMillis() < end) {
            var ok = false
            main { ok = test() }
            if (ok) return
            Thread.sleep(100)
        }
        throw AssertionError("Nicht eingetreten: $what (Titel ${vm.title}, Versatz ${vm.shift}, Fehler ${vm.failed})")
    }

    private fun station(name: String) = context.repository.all.first { it.name == name }

    @Test
    fun rewindAndRecord() {
        val s = station("Radio SRF 3")
        main { vm.open(s, listOf(s)) }
        await("spielt") { vm.playing && vm.canShift }
        Thread.sleep(20_000)
        main { vm.toggleRecording() }
        await("nimmt auf") { vm.recordingSince > 0 }
        // Während der Aufnahme bleibt der Ton am Stück.
        await("kein Zurückspulen") { !vm.canShift }
        main { vm.jump(12) }
        Thread.sleep(8000)
        assertEquals(0, vm.shift)
        main { vm.toggleRecording() }
        await("gespeichert") { vm.recordingSince == 0L }
        val recording = Recorder.list(context).first()
        assertTrue("${recording.duration}", recording.duration in 6000..14_000)
        main { vm.playClip(recording.uri.toString(), recording.name, "Aufnahmen", "") }
        await("Aufnahme spielt") { vm.clip != null && vm.playing && vm.position > 1000 }
        assertTrue(abs(vm.durationNow() - recording.duration) < 500)
        assertTrue(Recorder.delete(context, recording))
        // Zurück zum Sender: wieder live und nach einer Pause ebenso.
        main { vm.open(s, listOf(s)) }
        await("Sender spielt") { vm.clip == null && vm.playing }
        main { vm.toggle() }
        await("Pause") { !vm.playing }
        Thread.sleep(8000)
        main { vm.toggle() }
        await("weiter an derselben Stelle") { vm.playing && vm.shift in 7..12 }
        main { vm.goLive() }
        await("live") { vm.shift == 0 && vm.playing }
        Thread.sleep(8000)
        main { vm.jump(12) }
        await("zurückgespult") { vm.shift in 10..13 && vm.playing }
        main { vm.jump(-5) }
        await("vorgespult") { vm.shift in 5..9 && vm.playing }
        // Die Knöpfe neben Pause: zurück, und vorwärts nie weiter als Live.
        main { vm.skip(-1) }
        await("Knopf zurück") { vm.shift in 12..25 && vm.playing }
        main { vm.skip(1) }
        await("Knopf vor") { vm.shift == 0 && vm.playing }
        assertEquals(s.id, vm.station?.id)
        main { vm.toggle() }
    }

    @Test
    fun saverUsesThriftyStream() {
        val before = context.settings.quality
        try {
            main { context.settings.quality = Quality.SAVER }
            val picks = context.repository.all.filter { it.low.isNotEmpty() }.distinctBy { android.net.Uri.parse(it.low).host!!.takeLast(12) }.take(4)
            for (s in picks) {
                main { vm.play(s, listOf(s)) }
                await(s.name + " " + s.low) { vm.playing && vm.station?.id == s.id }
                Thread.sleep(5000)
                main { vm.jump(3) }
                await(s.name + " zurück") { vm.shift in 1..4 && vm.playing }
            }
            main { vm.toggle() }
        } finally {
            main { context.settings.quality = before }
        }
    }

    /** Hält die App zum Ansehen offen: -e hold <Sekunden> */
    @Test
    fun hold() {
        val seconds = InstrumentationRegistry.getArguments().getString("hold")?.toLong()
        assumeTrue(seconds != null)
        val s = station("Radio SRF 1")
        main { vm.open(s, context.repository.favoriteStations()) }
        Thread.sleep(seconds!! * 1000)
    }

    private fun PlayerViewModel.durationNow(): Long {
        var d = 0L
        main { d = duration }
        return d
    }

    @Test
    fun programmeAndPodcasts() = runBlocking {
        for (name in listOf("Radio SRF 1", "RTS La Première", "RSI Rete Uno", "RTR Radio Rumantsch", "Radio 24")) {
            val s = station(name)
            if (Programme.scheduled(s)) assertNotNull(name, Programme.now(s))
            val shows = Programme.shows(s)
            assertTrue(name, !shows.isNullOrEmpty())
            val episodes = Programme.episodes(shows!!.first())
            assertTrue(name, !episodes.isNullOrEmpty())
            val e = episodes!!.first()
            val address = Programme.address(e)
            assertNotNull("$name ${e.title}", address)
            main { vm.playClip(address!!, e.title, e.show, e.image) }
            await("$name: ${e.title}") { vm.clip?.title == e.title && vm.playing && vm.duration > 0 && vm.position > 500 }
        }
        val id = vm.clip!!.id
        main { vm.jump(-30) }
        await("gesprungen") { vm.position > 30_000 }
        main { vm.toggle() }
        await("gemerkt") { context.repository.position(id) > 30_000 }
        assertEquals(0, vm.shift)
    }

    /** Je ein Sender der grossen Anbieter und Formate; jeder muss anlaufen und zurückspulen können. */
    @Test
    fun manyStationsStartAndRewind() {
        val all = context.repository.all.filter { !it.hls && it.codec != "OGG" }
        val picks = all.groupBy { android.net.Uri.parse(it.url).host!!.split('.').takeLast(2) to it.codec }.values.map { it.first() }.take(12)
        val broken = mutableListOf<String>()
        for (s in picks) {
            val result = runCatching {
                main { vm.play(s, listOf(s)) }
                await(s.name, 12) { vm.station?.id == s.id && vm.playing }
                Thread.sleep(6000)
                main { vm.jump(4) }
                await(s.name + " zurück", 8) { vm.shift in 2..5 && vm.playing }
            }
            result.onFailure { broken += "${s.name} ${s.url}: ${it.message}" }
        }
        main { vm.toggle() }
        assertTrue(broken.joinToString("\n"), broken.size <= 1)
    }
}
