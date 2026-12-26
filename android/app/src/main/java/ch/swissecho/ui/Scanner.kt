package ch.swissecho.ui

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.util.Log
import android.util.Size
import androidx.camera.compose.CameraXViewfinder
import androidx.camera.core.CameraSelector
import androidx.camera.core.CameraState
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.core.SurfaceRequest
import androidx.camera.core.resolutionselector.ResolutionSelector
import androidx.camera.core.resolutionselector.ResolutionStrategy
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.lifecycle.awaitInstance
import androidx.camera.viewfinder.core.ImplementationMode
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Observer
import androidx.lifecycle.compose.LocalLifecycleOwner
import ch.swissecho.CONNECT_LINK
import ch.swissecho.R
import java.util.concurrent.CancellationException
import java.util.concurrent.Executors
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.launch
import uniffi.swissecho.readCode

internal fun mayUseCamera(context: Context) = context.checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED

/** Sucht im Bild der Kamera den Code vom Computer. Nichts davon wird gespeichert. */
@Composable
internal fun Scanner(found: (String) -> Unit) {
    val context = LocalContext.current
    val owner = LocalLifecycleOwner.current
    val haptics = LocalHapticFeedback.current
    val done by rememberUpdatedState(found)
    var request by remember { mutableStateOf<SurfaceRequest?>(null) }
    var foreign by remember { mutableStateOf(false) }
    var broken by remember { mutableStateOf(false) }
    LaunchedEffect(owner) {
        val reader = Executors.newSingleThreadExecutor()
        val preview = Preview.Builder().build().apply { setSurfaceProvider { request = it } }
        // Der Link ist lang und der Code darum fein; das übliche kleine Bild reicht nur ganz nah.
        val size = ResolutionSelector.Builder()
            .setResolutionStrategy(ResolutionStrategy(Size(1280, 720), ResolutionStrategy.FALLBACK_RULE_CLOSEST_HIGHER_THEN_LOWER)).build()
        val analysis = ImageAnalysis.Builder().setResolutionSelector(size).build()
        var over = false
        analysis.setAnalyzer(reader) { image ->
            val link = image.use(::code)
            if (link != null) launch {
                foreign = !link.startsWith(CONNECT_LINK)
                if (foreign || over) return@launch
                over = true
                haptics.performHapticFeedback(HapticFeedbackType.Confirm)
                done(link)
            }
        }
        // Eine andere App hat die Kamera, oder sie ist gesperrt; kommt sie zurück, geht es von selbst weiter.
        val watching = Observer<CameraState> { broken = it.error != null }
        var state: androidx.lifecycle.LiveData<CameraState>? = null
        var cameras: ProcessCameraProvider? = null
        try {
            cameras = ProcessCameraProvider.awaitInstance(context)
            val side = if (cameras.hasCamera(CameraSelector.DEFAULT_BACK_CAMERA)) CameraSelector.DEFAULT_BACK_CAMERA else CameraSelector.DEFAULT_FRONT_CAMERA
            state = cameras.bindToLifecycle(owner, side, preview, analysis).cameraInfo.cameraState.apply { observe(owner, watching) }
            awaitCancellation()
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            Log.w("SwissEcho", "Kamera", e)
            broken = true
        } finally {
            state?.removeObserver(watching)
            cameras?.unbind(preview, analysis)
            reader.shutdown()
        }
    }
    val label = stringResource(R.string.connect_scan)
    Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
        Box(
            Modifier.widthIn(max = 320.dp).fillMaxWidth().aspectRatio(1f).clip(RoundedCornerShape(28.dp))
                .background(MaterialTheme.colorScheme.surfaceContainerHighest).semantics { contentDescription = label },
            contentAlignment = Alignment.Center,
        ) {
            // Eingebettet, damit das Bild die runden Ecken und die Bewegung des Fensters mitmacht.
            if (!broken) request?.let { CameraXViewfinder(it, Modifier.fillMaxSize(), ImplementationMode.EMBEDDED) }
            if (broken) Text(stringResource(R.string.connect_no_camera), Modifier.padding(24.dp), textAlign = TextAlign.Center, style = MaterialTheme.typography.bodyLarge)
            else Box(Modifier.fillMaxSize().padding(36.dp).border(3.dp, Color.White.copy(alpha = 0.8f), RoundedCornerShape(24.dp)))
        }
        if (foreign) Text(
            stringResource(R.string.connect_wrong), Modifier.padding(top = 12.dp).semantics { liveRegion = LiveRegionMode.Polite },
            color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyLarge,
        )
    }
}

/** Die Helligkeit genügt, sie liegt im ersten Teil des Bildes. */
private fun code(image: ImageProxy): String? {
    val light = image.planes[0]
    val bytes = ByteArray(light.buffer.remaining()).also(light.buffer::get)
    return readCode(bytes, image.width.toUInt(), image.height.toUInt(), light.rowStride.toUInt())
}
