package ch.swissecho.playback

import android.content.Context
import android.content.pm.ApplicationInfo
import android.os.Process
import androidx.media3.common.util.UnstableApi
import androidx.media3.session.MediaSession

/** Gegenstellen, die nicht auf jedem Gerät vorinstalliert sind: Android Auto, Uhr und Sprachassistent. */
private val COMPANIONS = setOf(
    "com.google.android.projection.gearhead",
    "com.google.android.wearable.app",
    "com.google.android.googlequicksearchbox",
)

/**
 * Darf diese Gegenstelle mithören und steuern? Sie sieht Favoriten, zuletzt Gehörtes und Vorschläge; das geht nur das
 * System, das Auto und die Uhr etwas an, nicht jede installierte App.
 */
@UnstableApi
fun familiar(context: Context, controller: MediaSession.ControllerInfo): Boolean {
    // Bis Android 8.1 nennt das System den Absender von Tasten und Mitteilung nicht. Ordner öffnet so niemand.
    if (controller.packageName == MediaSession.ControllerInfo.LEGACY_CONTROLLER_PACKAGE_NAME) return true
    // Trusted: vom System zur Mediensteuerung berechtigt oder vom Nutzer für Mitteilungen zugelassen.
    return controller.isTrusted || familiar(context, controller.packageName, controller.uid)
}

internal fun familiar(context: Context, name: String, uid: Int): Boolean {
    if (uid == Process.myUid() || uid in 0 until Process.FIRST_APPLICATION_UID) return true
    val packages = context.packageManager
    // Den Namen nennt die Gegenstelle selbst; massgebend ist, wem die Nummer gehört.
    if (packages.getPackagesForUid(uid)?.contains(name) != true) return false
    if (name in COMPANIONS) return true
    val flags = runCatching { packages.getApplicationInfo(name, 0).flags }.getOrDefault(0)
    return flags and (ApplicationInfo.FLAG_SYSTEM or ApplicationInfo.FLAG_UPDATED_SYSTEM_APP) != 0
}
