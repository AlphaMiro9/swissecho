package ch.swissecho

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.widget.RemoteViews
import androidx.media3.common.util.UnstableApi
import ch.swissecho.playback.ACTION_NEXT
import ch.swissecho.playback.ACTION_TOGGLE
import ch.swissecho.playback.EXTRA_STATION
import ch.swissecho.playback.PlaybackService
import uniffi.swissecho.Station

/** Homescreen-Widget: Sender, Abspielen/Pause, nächster Sender. */
@androidx.annotation.OptIn(UnstableApi::class)
class RadioWidget : AppWidgetProvider() {
    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
        // Solange nichts geladen ist, schlägt das Widget den gewohnten Sender der Tageszeit vor.
        val shown = shown
        if (shown == null) rest(context) else refresh(context, shown.station, shown.playing, shown.clip)
    }

    companion object {
        /** Letzter gemeldeter Zustand; das System fordert auch mitten in der Wiedergabe neue Bilder an. */
        private var shown: Shown? = null

        private class Shown(val station: Station?, val playing: Boolean, val clip: String?)

        /** Der Dienst ist zu Ende: wieder der Vorschlag. */
        fun rest(context: Context) {
            shown = null
            refresh(context, context.repository.fitting(), false)
            shown = null
        }

        /** Zeigt [station] oder die Folge namens [clip]. */
        fun refresh(context: Context, station: Station?, playing: Boolean, clip: String? = null) {
            shown = Shown(station, playing, clip)
            val manager = AppWidgetManager.getInstance(context) ?: return
            val widget = ComponentName(context, RadioWidget::class.java)
            if (manager.getAppWidgetIds(widget).isEmpty()) return
            manager.updateAppWidget(widget, views(context, station, playing, clip))
        }

        internal fun views(context: Context, station: Station?, playing: Boolean, clip: String?): RemoteViews {
            val views = RemoteViews(context.packageName, R.layout.widget)
            views.setTextViewText(R.id.widget_name, clip ?: station?.name ?: "SwissEcho")
            val logo = station?.let { context.repository.loadLogo(it) }
            if (logo != null) {
                views.setImageViewBitmap(R.id.widget_logo, logo)
            } else {
                views.setImageViewResource(R.id.widget_logo, R.mipmap.ic_launcher)
            }
            views.setImageViewResource(R.id.widget_play, if (playing) R.drawable.ic_pause else R.drawable.ic_play)
            views.setContentDescription(R.id.widget_play, context.getString(if (playing) R.string.pause else R.string.play))
            views.setOnClickPendingIntent(
                R.id.widget_root,
                PendingIntent.getActivity(context, 2, Intent(context, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE),
            )
            // Pausieren läuft über einen bereits laufenden Dienst; Starten braucht den Vordergrunddienst.
            views.setOnClickPendingIntent(R.id.widget_play, command(context, ACTION_TOGGLE, foreground = !playing, station?.id))
            views.setOnClickPendingIntent(R.id.widget_next, command(context, ACTION_NEXT, foreground = true))
            return views
        }

        private fun command(context: Context, action: String, foreground: Boolean, station: String? = null): PendingIntent {
            val intent = Intent(context, PlaybackService::class.java).setAction(action).putExtra(EXTRA_STATION, station)
            val flags = PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
            return if (foreground) {
                PendingIntent.getForegroundService(context, 3, intent, flags)
            } else {
                PendingIntent.getService(context, 4, intent, flags)
            }
        }
    }
}
