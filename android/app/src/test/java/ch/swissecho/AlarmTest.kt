package ch.swissecho

import android.app.AlarmManager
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
}
