package ch.swissecho

import android.app.SearchManager
import android.content.Intent
import android.graphics.Color
import android.os.Bundle
import android.provider.MediaStore
import android.view.View
import android.view.ViewTreeObserver
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.systemBars
import androidx.compose.ui.platform.LocalDensity
import androidx.lifecycle.lifecycleScope
import ch.swissecho.ui.SwissEchoApp
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

class MainActivity : ComponentActivity() {
    private val player: PlayerViewModel by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val bars = SystemBarStyle.auto(Color.TRANSPARENT, Color.TRANSPARENT)
        enableEdgeToEdge(bars, bars)
        // Die Test-App liegt neben der echten und sieht gleich aus; beim Öffnen sagt sie, welche sie ist.
        if (BuildConfig.BUILD_TYPE != "release" && savedInstanceState == null) {
            Toast.makeText(this, "Das ist die Test-App, Version ${BuildConfig.VERSION_NAME}", Toast.LENGTH_LONG).show()
        }
        val app = application as App
        // Eine zurückgespielte Sicherung schaltet den Wecker ein, ohne ihn bei Android anzumelden.
        Alarm.schedule(this)
        val laid = CompletableDeferred<Unit>()
        var shown = false
        // Das Startbild bleibt stehen, bis der Katalog gelesen und die erste Seite fertig ist.
        val content = findViewById<View>(android.R.id.content)
        content.viewTreeObserver.addOnPreDrawListener(object : ViewTreeObserver.OnPreDrawListener {
            override fun onPreDraw(): Boolean {
                laid.complete(Unit)
                if (shown) content.viewTreeObserver.removeOnPreDrawListener(this)
                return shown
            }
        })
        // Die Abstände schon messen lassen, sonst rutscht die erste Seite nachträglich unter die Statusleiste.
        setContent { WindowInsets.systemBars.getTop(LocalDensity.current) }
        lifecycleScope.launch {
            withContext(Dispatchers.Default) { app.repository }
            laid.await()
            if (savedInstanceState == null) handle(intent)
            setContent { SwissEchoApp(player) }
            shown = true
            content.invalidate()
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handle(intent)
    }

    /** Angetippte Meldung, Sprachbefehl "spiele … auf SwissEcho" oder der QR-Code des Computers. */
    private fun handle(intent: Intent) {
        // Aus der Liste der letzten Apps geöffnet käme der alte Auftrag noch einmal.
        if (intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0) return
        if (intent.action == ACTION_INBOX) player.inboxWanted = true
        if (intent.action == Intent.ACTION_VIEW) {
            devices.invitation = intent.dataString?.takeIf { it.startsWith(CONNECT_LINK) }
            return
        }
        if (intent.action != MediaStore.INTENT_ACTION_MEDIA_PLAY_FROM_SEARCH) return
        intent.getStringExtra(SearchManager.QUERY)?.let(player::playSearch)
    }
}
