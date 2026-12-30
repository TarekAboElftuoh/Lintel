package online.ta13.lintel.ui

import android.content.ActivityNotFoundException
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.platform.LocalContext
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import online.ta13.lintel.bridge.EngineController
import online.ta13.lintel.bridge.pairQr
import online.ta13.lintel.bridge.scanUnread
import online.ta13.lintel.qr.GoogleScanner
import online.ta13.lintel.qr.QrDecoders
import online.ta13.lintel.qr.ZxingQrDecoder
import online.ta13.lintel.qr.portalLink
import java.io.File

/**
 * Opens the best scanner this phone has: Google's live one, else a photo from the camera,
 * else a picture from the gallery. One that fails hands over to the next by itself.
 */
@Composable
internal fun rememberScanner(engine: EngineController): () -> Unit {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val capture = rememberSaveable { mutableStateOf<String?>(null) }
    /** It read a code but not ours, which it may have altered: the next one is a photo. */
    val distrusted = remember { mutableStateOf(false) }

    LaunchedEffect(Unit) {
        val keep = capture.value
        withContext(Dispatchers.IO) { ZxingQrDecoder.sweepCaptureCache(context.cacheDir, keep) }
    }
    val image = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) {
        it?.let { uri -> scope.decode(engine, uri) }
    }
    val camera = rememberLauncherForActivityResult(ActivityResultContracts.TakePicture()) { captured ->
        val file = capture.value?.let(::File) ?: return@rememberLauncherForActivityResult
        capture.value = null
        val uri = if (captured) ZxingQrDecoder.captureUriFor(context, file) else null
        if (uri != null) scope.decode(engine, uri, file) else scope.launch(Dispatchers.IO) { file.delete() }
    }
    val pick = { image.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) }
    val photograph: () -> Unit = photograph@{
        if (!context.packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA_ANY)) return@photograph pick()
        val previous = capture.value
        capture.value = null
        scope.launch {
            val (file, uri) = withContext(Dispatchers.IO) {
                previous?.let { File(it).delete() }
                ZxingQrDecoder.createCaptureTarget(context)
            } ?: return@launch pick()
            capture.value = file.absolutePath
            val opened = try {
                camera.launch(uri)
                true
            } catch (_: ActivityNotFoundException) {
                false
            } catch (_: SecurityException) {
                false
            }
            if (opened) return@launch
            capture.value = null
            withContext(Dispatchers.IO) { file.delete() }
            pick()
        }
    }
    val fallback = rememberUpdatedState(photograph)
    val google = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) {
        when (val result = GoogleScanner.read(it.resultCode, it.data)) {
            is GoogleScanner.Result.Code -> if (!engine.scanned(result.bytes)) distrusted.value = true
            GoogleScanner.Result.Cancelled -> Unit
            GoogleScanner.Result.Unavailable -> fallback.value()
        }
    }
    return remember(engine) {
        scan@{
            if (QrDecoders.current == null) return@scan
            val intent = if (distrusted.value) null else GoogleScanner.intent(context)
            if (intent == null) return@scan fallback.value()
            try {
                google.launch(intent)
            } catch (_: ActivityNotFoundException) {
                fallback.value()
            } catch (_: SecurityException) {
                fallback.value()
            }
        }
    }
}

/** Pairs with what was scanned, or says that it was no use. [bytes] are wiped. */
private fun EngineController.scanned(bytes: ByteArray): Boolean {
    try {
        portalLink(bytes)?.let { link ->
            val open = Intent(Intent.ACTION_VIEW, Uri.parse(link)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            if (runCatching { context.startActivity(open) }.isSuccess) return true
        }
        if (pairQr(bytes)) return true
        scanUnread()
        return false
    } finally {
        bytes.fill(0)
    }
}

/** Decodes a captured or picked QR image away from the main thread. */
private fun CoroutineScope.decode(engine: EngineController, uri: Uri, temp: File? = null) {
    val decoder = QrDecoders.current
    if (decoder == null) {
        temp?.let { file -> launch(Dispatchers.IO) { file.delete() } }
        return
    }
    launch {
        val bytes = ZxingQrDecoder.decodeUri(engine.context, uri, decoder, temp)
        if (bytes == null) engine.scanUnread() else engine.scanned(bytes)
    }
}
