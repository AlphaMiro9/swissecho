package ch.swissecho.ui

import android.view.SurfaceView
import android.widget.Toast
import androidx.activity.compose.LocalActivity
import androidx.annotation.OptIn
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.VideoSize
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.ExoPlayer
import ch.swissecho.PlayerViewModel
import ch.swissecho.R
import ch.swissecho.metered
import ch.swissecho.settings
import kotlinx.coroutines.delay

/** So lange bleiben die Knöpfe stehen, während das Video läuft. */
private const val SHOWN = 3000L

/**
 * Die laufende Folge als Video. Es hat seinen eigenen Player: Der Ton pausiert so lange und macht danach dort weiter, wo
 * das Video aufhörte. Verlässt jemand die App, bleibt also der Ton allein, und das Bild kostet keine Daten mehr.
 */
@OptIn(UnstableApi::class)
@Composable
fun VideoScreen(player: PlayerViewModel, url: String, title: String, close: () -> Unit) {
    val context = LocalContext.current
    val activity = LocalActivity.current
    val end by rememberUpdatedState(close)
    var playing by remember { mutableStateOf(true) }
    var loading by remember { mutableStateOf(true) }
    var ratio by remember { mutableFloatStateOf(16f / 9f) }
    var position by remember { mutableLongStateOf(player.position) }
    var length by remember { mutableLongStateOf(0L) }
    var shown by remember { mutableStateOf(true) }
    var dragged by remember { mutableStateOf<Float?>(null) }
    // Über das Drehen des Handys hinaus: Danach pausiert der Ton ja schon.
    val resume = rememberSaveable { player.active }
    val film = remember {
        ExoPlayer.Builder(context)
            .setAudioAttributes(AudioAttributes.Builder().setUsage(C.USAGE_MEDIA).setContentType(C.AUDIO_CONTENT_TYPE_MOVIE).build(), true)
            .setHandleAudioBecomingNoisy(true)
            .build()
    }
    DisposableEffect(film) {
        val listener = object : Player.Listener {
            override fun onEvents(player: Player, events: Player.Events) {
                playing = player.playWhenReady
                loading = player.playbackState == Player.STATE_BUFFERING
                if (player.duration != C.TIME_UNSET) length = player.duration
            }

            override fun onVideoSizeChanged(size: VideoSize) {
                if (size.height > 0) ratio = size.width * size.pixelWidthHeightRatio / size.height
            }

            override fun onPlayerError(error: PlaybackException) {
                val blocked = context.settings.wifiOnly && context.metered
                Toast.makeText(context, if (blocked) R.string.wifi_blocked else R.string.load_failed, Toast.LENGTH_SHORT).show()
                end()
            }
        }
        player.hold()
        film.addListener(listener)
        film.setMediaItem(MediaItem.fromUri(url), player.position)
        film.playWhenReady = true
        film.prepare()
        onDispose {
            val at = film.currentPosition
            film.removeListener(listener)
            film.release()
            // Beim Drehen des Handys kommt gleich das nächste Bild; der Ton soll dazwischen nicht aufblitzen.
            player.resumeAt(at, resume && activity?.isChangingConfigurations != true)
        }
    }
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) { if (activity?.isChangingConfigurations != true) end() }
    LaunchedEffect(film) {
        while (true) {
            position = film.currentPosition
            // Wechselt das Handy unterwegs ins Mobilfunknetz, ist Schluss, bevor es teuer wird.
            if (context.settings.wifiOnly && context.metered) {
                Toast.makeText(context, R.string.wifi_blocked, Toast.LENGTH_SHORT).show()
                end()
            }
            delay(500)
        }
    }
    LaunchedEffect(shown, playing, dragged) {
        if (!shown || !playing || dragged != null) return@LaunchedEffect
        delay(SHOWN)
        shown = false
    }
    Dialog(close, DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        Box(Modifier.fillMaxSize().background(Color.Black).clickable(onClickLabel = stringResource(R.string.more)) { shown = !shown }, Alignment.Center) {
            AndroidView({ SurfaceView(it).apply { keepScreenOn = true; film.setVideoSurfaceView(this) } }, Modifier.aspectRatio(ratio))
            if (loading) CircularProgressIndicator(color = Color.White)
            if (shown) Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.45f)).safeDrawingPadding()) {
                Row(Modifier.align(Alignment.TopStart).fillMaxWidth().padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
                    IconButton(close) { Icon(painterResource(R.drawable.ic_close), stringResource(R.string.close), tint = Color.White) }
                    Text(title, Modifier.padding(horizontal = 8.dp), color = Color.White, maxLines = 2, overflow = TextOverflow.Ellipsis)
                }
                IconButton({ film.playWhenReady = !film.playWhenReady }, Modifier.align(Alignment.Center).size(96.dp)) {
                    if (!loading) Icon(
                        painterResource(if (playing) R.drawable.ic_pause else R.drawable.ic_play),
                        stringResource(if (playing) R.string.pause else R.string.play), Modifier.size(64.dp), tint = Color.White,
                    )
                }
                if (length > 0) Row(Modifier.align(Alignment.BottomStart).fillMaxWidth().padding(16.dp), verticalAlignment = Alignment.CenterVertically) {
                    val at = dragged ?: position.toFloat()
                    Text(time(at.toLong()), color = Color.White)
                    Slider(
                        at.coerceIn(0f, length.toFloat()), { dragged = it }, Modifier.weight(1f).padding(horizontal = 12.dp), valueRange = 0f..length.toFloat(),
                        onValueChangeFinished = {
                            dragged?.let { film.seekTo(it.toLong()); position = it.toLong() }
                            dragged = null
                        },
                    )
                    Text(time(length), color = Color.White)
                }
            }
        }
    }
}

private fun time(ms: Long): String = android.text.format.DateUtils.formatElapsedTime(ms / 1000)
