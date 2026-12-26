package ch.swissecho

import android.app.AlarmManager
import android.content.Intent
import android.os.UserManager
import java.util.Calendar
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.After
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowAlarmManager
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

@RunWith(RobolectricTestRunner::class)
class AlarmTest {
    private val context = RuntimeEnvironment.getApplication()

    @After
    fun reset() {
        ShadowAlarmManager.setCanScheduleExactAlarms(true)
        context.settings.alarmEnabled = false
        Alarm.schedule(context)
    }

    /** Nach dem Zurückspielen einer Sicherung ist er eingeschaltet, aber bei Android nicht angemeldet. */
    @Test
    fun openingTheAppSetsARestoredAlarm() {
        val alarms = shadowOf(context.getSystemService(AlarmManager::class.java))
        context.settings.alarmEnabled = true
        assertEquals(0, alarms.scheduledAlarms.size)
        Robolectric.buildActivity(MainActivity::class.java).create()
        assertEquals(1, alarms.scheduledAlarms.size)
    }

    @Test
    @Config(sdk = [32])
    fun withoutPermissionItRingsRoughlyInsteadOfNever() {
        val alarms = shadowOf(context.getSystemService(AlarmManager::class.java))
        context.settings.alarmEnabled = true
        ShadowAlarmManager.setCanScheduleExactAlarms(false)
        Alarm.schedule(context)
        assertEquals(1, alarms.scheduledAlarms.size)
        assertNull(alarms.scheduledAlarms.single().alarmClockInfo)
        Alarm.askIfNeeded(context)
        assertEquals("android.settings.REQUEST_SCHEDULE_EXACT_ALARM", shadowOf(context).nextStartedActivity.action)
        ShadowAlarmManager.setCanScheduleExactAlarms(true)
        Alarm.schedule(context)
        assertNotNull(alarms.scheduledAlarms.single().alarmClockInfo)
    }

    private fun alarms() = shadowOf(context.getSystemService(AlarmManager::class.java)).scheduledAlarms
    private fun lock(locked: Boolean) = shadowOf(context.getSystemService(UserManager::class.java)).setUserUnlocked(!locked)

    /** Ein Neustart löscht alle Wecker. */
    private fun reboot() {
        lock(true)
        val manager = context.getSystemService(AlarmManager::class.java)
        alarms().toList().forEach { manager.cancel(it.operation!!) }
        LockedBootReceiver().onReceive(context, Intent(Intent.ACTION_LOCKED_BOOT_COMPLETED))
    }

    @Test
    fun ringsAfterARebootBeforeUnlocking() {
        context.settings.alarmDays = 0
        context.settings.alarmEnabled = true
        Alarm.schedule(context)
        val time = alarms().single().triggerAtMs
        try {
            reboot()
            assertEquals(time, alarms().single().triggerAtMs)
            AlarmReceiver().onReceive(context, Intent())
            assertEquals(NightAlarm::class.java.name, shadowOf(context).nextStartedService.component!!.className)
            assertTrue("noch verschlüsselt", context.settings.alarmEnabled)
        } finally {
            lock(false)
        }
        // Nach dem Entsperren gilt der einmalige Wecker als erledigt.
        BootReceiver().onReceive(context, Intent(Intent.ACTION_BOOT_COMPLETED))
        assertFalse(context.settings.alarmEnabled)
        context.settings.alarmDays = EVERY_DAY
    }

    @Test
    fun switchedOffAlarmStaysSilentAfterReboot() {
        context.settings.alarmEnabled = true
        Alarm.schedule(context)
        context.settings.alarmEnabled = false
        Alarm.schedule(context)
        try {
            reboot()
            assertEquals(0, alarms().size)
        } finally {
            lock(false)
        }
    }

    @Test
    fun missedAlarmsRingOnlyWhileFresh() {
        val now = Calendar.getInstance()
        fun after(minutes: Int, days: Int): Long? {
            NightWatch.remember(context, now.timeInMillis - minutes * 60_000L, 420, days)
            context.getSystemService(AlarmManager::class.java).let { m -> alarms().toList().forEach { m.cancel(it.operation!!) } }
            NightWatch.restore(context, now)
            return alarms().singleOrNull()?.triggerAtMs
        }
        assertEquals(now.timeInMillis - 5 * 60_000L, after(5, 0))
        assertNull(after(60, 0))
        assertEquals(nextAlarm(420, now), after(60, EVERY_DAY))
    }
}
