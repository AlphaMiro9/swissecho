package ch.swissecho

import ch.swissecho.ui.notesHtml
import org.junit.Assert.assertTrue
import org.junit.Assert.assertFalse
import ch.swissecho.ui.lineOf
import ch.swissecho.ui.itemAt
import ch.swissecho.ui.Window
import ch.swissecho.playback.MeteredException
import ch.swissecho.playback.addresses
import ch.swissecho.playback.alarmVolume
import ch.swissecho.playback.around
import ch.swissecho.playback.gainAt
import ch.swissecho.playback.isMetered
import ch.swissecho.playback.nextNap
import ch.swissecho.playback.retryDelay
import ch.swissecho.playback.parseGains
import ch.swissecho.visuals.initials
import org.junit.Assert.assertEquals
import org.junit.Test
import java.util.Calendar
import java.util.TimeZone

class LogicTest {
    private fun at(day: Int, hour: Int, minute: Int) = Calendar.getInstance(TimeZone.getTimeZone("Europe/Zurich")).apply {
        clear()
        set(2026, Calendar.MARCH, day, hour, minute)
    }

    @Test
    fun alarmRingsTodayOrTomorrow() {
        assertEquals(at(10, 7, 30).timeInMillis, nextAlarm(450, at(10, 6, 0)))
        assertEquals(at(11, 7, 30).timeInMillis, nextAlarm(450, at(10, 7, 30)))
        assertEquals(at(11, 7, 30).timeInMillis, nextAlarm(450, at(10, 22, 0)))
    }

    @Test
    fun alarmKeepsClockTimeAcrossSummerTime() {
        // Am 29. März 2026 wird die Uhr vorgestellt.
        assertEquals(at(29, 7, 0).timeInMillis, nextAlarm(420, at(28, 20, 0)))
    }

    @Test
    fun alarmHonoursWeekdays() {
        // Der 10. März 2026 ist ein Dienstag.
        assertEquals(at(14, 7, 30).timeInMillis, nextAlarm(450, at(10, 6, 0), 0b1100000))
        assertEquals(at(17, 7, 30).timeInMillis, nextAlarm(450, at(10, 8, 0), 0b0000010))
        assertEquals(at(10, 7, 30).timeInMillis, nextAlarm(450, at(10, 6, 0), 0b0000010))
        // Ohne Tage läutet er beim nächsten Mal.
        assertEquals(at(11, 7, 30).timeInMillis, nextAlarm(450, at(10, 8, 0), 0))
    }

    @Test
    fun alarmStartsQuietAndGetsLoud() {
        assertEquals(0.08f, alarmVolume(0), 0.001f)
        assertEquals(1f, alarmVolume(40), 0.001f)
        assertEquals(true, alarmVolume(10) < alarmVolume(20))
    }

    @Test
    fun napStepsThroughAndOff() = assertEquals(listOf(30, 60, 0), listOf(nextNap(0), nextNap(30), nextNap(60)))

    @Test
    fun everyAddressGetsItsTurn() {
        val s = station.copy(url = "a", low = "b", alternates = listOf("c", "a"))
        assertEquals(listOf("a", "b", "c"), addresses(s, false))
        assertEquals(listOf("b", "a", "c"), addresses(s, true))
        assertEquals(listOf("a"), addresses(s.copy(low = "", alternates = emptyList()), true))
        assertEquals(listOf(1000L, 2000L, 4000L), (0..2).map(::retryDelay))
        assertEquals(30_000L, retryDelay(99))
    }

    @Test
    fun meteredErrorIsFoundInCauses() {
        assertEquals(true, isMetered(java.io.IOException(RuntimeException(MeteredException()))))
        assertEquals(false, isMetered(java.io.IOException("weg")))
    }

    @Test
    fun neighboursSurroundTheStation() {
        val list = (0 until 100).map { station.copy(id = "$it") }
        assertEquals((35..65).map { "$it" }, around(list[50], list).map { it.id })
        assertEquals("0", around(list[0], list).first().id)
        assertEquals(listOf("x"), around(station, list).map { it.id })
    }

    @Test
    fun nearbyKeepsOrderAndRadius() {
        fun s(id: String, canton: String, lon: Double?, lat: Double?) = station.copy(id = id, name = "Sender $id", canton = canton, lon = lon, lat = lat)
        val all = listOf(s("genf", "GE", 6.14, 46.2), s("bern", "BE", null, null), s("thun", "BE", 7.63, 46.75), s("koeniz", "", 7.41, 46.92))
        assertEquals(listOf("bern", "thun", "koeniz"), near(all, Place("", 7.44f, 46.95f)).map { it.id })
    }

    @Test
    fun gainsSurviveBadInput() {
        assertEquals(listOf(0f, 0f, 0f, 0f, 0f), parseGains(""))
        assertEquals(listOf(10f, -10f, 0f, 0f, 0f), parseGains("99,-99,x,NaN"))
    }

    @Test
    fun gainIsInterpolatedBetweenBands() {
        val gains = listOf(6f, 0f, 0f, 0f, -4f)
        assertEquals(6f, gainAt(gains, 20f), 0f)
        assertEquals(-4f, gainAt(gains, 20_000f), 0f)
        assertEquals(0f, gainAt(gains, 910f), 0.001f)
        assertEquals(3f, gainAt(gains, 117.5f), 0.05f)
    }

    private val station = uniffi.swissecho.Station(
        id = "x", name = "Radio SRF 3", url = "", homepage = "", genres = emptyList(), region = uniffi.swissecho.Region.DE, canton = "",
        codec = "", bitrate = 0u, hls = false, lat = null, lon = null, logo = "", low = "", channel = "", feeds = emptyList(), alternates = emptyList(), aliases = emptyList(),
    )

    @Test
    fun adsAndStationNamesAreNoSongs() {
        assertEquals(null, songOf(station, "Radio SRF 3 - Ein Angebot der SRG SSR"))
        assertEquals(null, songOf(station, "radio srf 3"))
        assertEquals(null, songOf(station, "www.radio.ch"))
        assertEquals(null, songOf(station, " - "))
        assertEquals("Patent Ochsner - W. Nuss vo Bümpliz", songOf(station, "Patent Ochsner - W. Nuss vo Bümpliz "))
    }

    @Test
    fun timesFromAllSourcesAreRead() {
        val expected = 1_766_617_200_000
        assertEquals(expected, parseTime("2025-12-25T00:00:00+01:00"))
        assertEquals(expected, parseTime("2025-12-25 00:00:00 +0100"))
        assertEquals(expected, parseTime("Thu, 25 Dec 2025 00:00:00 +0100"))
        assertEquals(expected, parseTime("Wed, 24 Dec 2025 23:00:00 GMT"))
        assertEquals(0, parseTime("gestern"))
        assertEquals(3_723_000, parseDuration("1:02:03"))
        assertEquals(90_000, parseDuration("90"))
        assertEquals(0, parseDuration("lang"))
    }

    @Test
    fun groupsSurviveEditing() {
        val g = listOf(Group("", listOf("a", "b")), Group("Pop", listOf("c")), Group("Leer", emptyList()))
        assertEquals(g, groups(rows(g)))
        // Überschrift entfernt: die Sender bleiben und rücken auf.
        assertEquals(listOf(Group("", listOf("a", "b", "c")), Group("Leer", emptyList())), groups(rows(g).filter { it != Line.Header("Pop") }))
        // Doppelte Sender und Namen werden zusammengelegt.
        assertEquals(
            listOf(Group("", listOf("a")), Group("Pop", listOf("b", "c"))),
            tidy(listOf(Group("Pop", listOf("b")), Group("", listOf("a", "b")), Group(" Pop ", listOf("c", "a")))),
        )
    }

    @Test
    fun notesBecomeHtmlWithLinks() {
        assertEquals("A &lt; B &amp; C<br><a href=\"https://e.org/x\">https://e.org/x</a>.", notesHtml("A < B & C\nhttps://e.org/x."))
        // Bestehende Links werden nicht doppelt verpackt, Zählbilder nicht geladen.
        assertEquals("<a href=\"https://e.org\">https://e.org</a>", notesHtml("<a href=\"https://e.org\">https://e.org</a><img src=\"https://t.org/1.gif\">"))
        assertEquals("<p>Mehr: <a href=\"https://e.org\">https://e.org</a></p>", notesHtml("<p>Mehr: https://e.org</p>"))
    }

    @Test
    fun reportOpensAFilledIssue() {
        val link = java.net.URI(reportLink("custom-1", "Radio \"Nord\" & Süd", "https://e.org/a?b=1&c=2"))
        assertEquals("github.com", link.host)
        val fields = link.rawQuery.split('&').associate { it.substringBefore('=') to java.net.URLDecoder.decode(it.substringAfter('='), "UTF-8") }
        assertEquals(setOf("title", "body"), fields.keys)
        assertTrue(fields["body"]!!.contains("name = \"Radio \\\"Nord\\\" & Süd\"\nurl = \"https://e.org/a?b=1&c=2\""))
    }

    @Test
    fun streamAddressForgivesAMissingScheme() {
        assertEquals("https://radio.ch/live", streamAddress(" radio.ch/live "))
        assertEquals("http://radio.ch:8000/live", streamAddress("http://radio.ch:8000/live"))
        for (wrong in listOf("", "Radio Nord", "radio", "ftp://radio.ch/x", "https://", "radio.")) assertEquals(wrong, "", streamAddress(wrong))
    }

    @Test
    fun scrollLinesAndItemsAgree() {
        for (columns in 1..5) for (line in 0..50) assertEquals(line, lineOf(itemAt(line, columns), columns))
        assertEquals(1f, Window(90f, 10f, 100).place, 0f)
        assertFalse(Window(0f, 10f, 12).scrollable)
    }

    @Test
    fun droppingOnAGroupStaysThere() {
        val start = rows(listOf(Group("", listOf("a", "b")), Group("Pop", listOf("c")), Group("Leer", emptyList())))
        for (name in listOf("Pop", "Leer")) {
            val once = dropped(start, Line.Item("a"), Line.Header(name))
            assertEquals("a", groups(once).first { it.name == name }.ids.first())
            assertEquals(once, dropped(once, Line.Item("a"), Line.Header(name)))
        }
        assertEquals(listOf("b", "a"), groups(dropped(start, Line.Item("a"), Line.Item("b"))).first().ids)
    }

    @Test
    fun menuMovesIntoExistingAndNewGroups() {
        val g = listOf(Group("", listOf("a", "b")), Group("Pop", listOf("c")))
        assertEquals(listOf(Group("", listOf("b")), Group("Pop", listOf("c", "a"))), moveTo(g, "a", "Pop"))
        assertEquals(listOf(Group("", listOf("a", "b")), Group("Pop", emptyList()), Group("Neu", listOf("c"))), moveTo(g, "c", "Neu"))
        assertEquals(listOf("a", "b", "c"), moveTo(g, "c", "").first().ids)
    }

    @Test
    fun recordingNamesAreValidFileNames() {
        val name = ch.swissecho.playback.recordingName("AC/DC: *Radio*", java.util.Date(0))
        assertEquals(true, name.startsWith("AC DC Radio 1970-01-01"))
        assertEquals(false, name.contains(Regex("[/:*]")))
    }

    @Test
    fun initialsAreShortAndNeverEmpty() {
        assertEquals("BS", initials("Radio Bärner Schlagerwelt"))
        assertEquals("1000", initials("1000 Indie"))
        assertEquals("KFM", initials("KFM Radio"))
        assertEquals("R", initials("Radio"))
        assertEquals("♪", initials("***"))
    }
}
