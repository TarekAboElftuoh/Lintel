package online.ta13.lintel.ui.fibre

import android.app.ActivityManager
import android.content.Context
import android.os.Build
import android.os.PowerManager
import android.provider.Settings
import android.view.View
import android.view.Window
import androidx.activity.compose.LocalActivity
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.awaitCancellation
import online.ta13.lintel.ui.fibre.gl.FibreGl
import online.ta13.lintel.ui.fibre.gl.FibreSurface

/**
 * The fibres under everything (blueprint §3.2).
 * - While the app is in front, a frame at the display's own pace, up to 120 a second.
 *   When strands only drift and nobody touches the screen, the display is asked for 60.
 * - Not one frame otherwise: the loop ends with `ON_PAUSE`, so also with the screen off.
 * - With animations off or in battery saver the strands are there, but still.
 * - The GPU draws them on a surface and a thread of its own. Without OpenGL ES 3
 *   [FibreCanvas] does it, at no more than 60 a second.
 */
@Composable
fun FibreLayer(state: FibreState, modifier: Modifier = Modifier) {
    val view = LocalView.current
    val window = LocalActivity.current?.window
    val owner = LocalLifecycleOwner.current
    val gl = remember(state.gpuFailed) {
        if (state.gpuFailed || !hasGles3(view.context)) null else FibreGl(view.context) { state.gpuFailed = true }
    }
    DisposableEffect(gl) { onDispose { gl?.close() } }
    LaunchedEffect(owner, gl) {
        state.load.weak = view.context.getSystemService(ActivityManager::class.java)?.isLowRamDevice == true
        val screen = Screen(view, window.takeIf { gl != null })
        owner.repeatOnLifecycle(Lifecycle.State.RESUMED) {
            val loop = FibreLoop(state, screen, gl)
            try {
                loop.start()
                awaitCancellation()
            } finally {
                loop.stop()
            }
        }
    }
    if (gl != null) FibreSurface(gl, modifier) else FibreCanvas(state, modifier)
}

/** What the system says about the display and about how much to move on it. */
internal class Screen(private val view: View, private val window: Window?) {
    private val power = view.context.getSystemService(PowerManager::class.java)
    var hz = 60f
        private set
    /** What it can run at without a change of size. */
    var rates = listOf(60f)
        private set
    var calmWish = 0f
        private set
    private var asked = 0f

    fun read() {
        val display = view.display ?: return
        hz = display.refreshRate.takeIf { it >= 20f } ?: 60f
        // Only modes of the size in use: another one would blank the screen.
        val mode = display.mode
        val same = display.supportedModes.filter {
            it.physicalWidth == mode.physicalWidth && it.physicalHeight == mode.physicalHeight
        }
        rates = same.map { it.refreshRate }.ifEmpty { listOf(hz) }
        calmWish = FramePace.calmWish(rates)
    }

    /**
     * The window asks as well as the surface: before Android 11 only it can, and
     * ColorOS holds a window that does not at 60, whatever its surfaces want.
     */
    fun ask(fps: Float) {
        if (window == null || asked == fps) return
        asked = fps
        window.attributes = window.attributes.apply { preferredRefreshRate = fps }
    }

    fun heat(): Int = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) power?.currentThermalStatus ?: 0 else 0

    fun isStill(): Boolean = try {
        val scale = Settings.Global.getFloat(view.context.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f)
        scale == 0f || power?.isPowerSaveMode == true
    } catch (_: RuntimeException) {
        false
    }
}

private fun hasGles3(context: Context): Boolean {
    val info = context.getSystemService(ActivityManager::class.java)?.deviceConfigurationInfo
    return info != null && info.reqGlEsVersion >= 0x30000
}
