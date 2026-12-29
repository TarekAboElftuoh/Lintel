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
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.flow.first
import online.ta13.lintel.ui.fibre.gl.FibreGl
import online.ta13.lintel.ui.fibre.gl.FibreSurface

/**
 * The fibres under everything (blueprint §3.2).
 * - While the app is in front, a frame at the display's own pace, up to 120 a second.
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
        val screen = Screen(view, window.takeIf { gl != null })
        owner.repeatOnLifecycle(Lifecycle.State.RESUMED) { drive(state, screen, gl) }
    }
    if (gl != null) FibreSurface(gl, modifier) else FibreCanvas(state, modifier)
}

private suspend fun drive(state: FibreState, screen: Screen, gl: FibreGl?) {
    val most = if (gl != null) FramePace.MOST else FramePace.MOST_CANVAS
    fun ask(fps: Float) {
        gl?.ask(fps)
        screen.ask(fps)
    }
    var last = 0L
    var read = 0L
    state.resume(screen.isStill())
    state.load.rest()
    try {
        while (true) {
            val woken = state.wakeToken
            if (!state.isBusy && !state.isDrifting) {
                // Names may have been placed after the last step: show that too.
                withFrameNanos {}
                gl?.show(FibreInput(state))
                ask(0f)
                snapshotFlow { state.wakeToken }.first { it != woken }
                state.resume(screen.isStill())
                last = 0L
                read = 0L
                continue
            }
            val now = withFrameNanos { it }
            if (now - read >= READ_NS) {
                read = now
                screen.read()
                state.reducedMotion = screen.isStill()
                state.load.heat(screen.heat())
                if (gl != null) ask(screen.wish)
            }
            val refreshes = FramePace.refreshesPerFrame(screen.hz, most) * state.load.every
            if (last != 0L && !FramePace.due(now, last, screen.hz, refreshes)) continue
            state.step(if (last == 0L) FIRST_STEP else (now - last) / 1_000_000_000f)
            last = now
            if (gl != null) state.load.note(late = !gl.show(FibreInput(state)), now) else state.frame = now
        }
    } finally {
        ask(0f)
    }
}

/** What the system says about the display and about how much to move on it. */
private class Screen(private val view: View, private val window: Window?) {
    private val power = view.context.getSystemService(PowerManager::class.java)
    var hz = 60f
        private set
    var wish = 0f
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
        wish = FramePace.wish(same.map { it.refreshRate })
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

private const val FIRST_STEP = 0.016f
/** How often the display, the heat and the motion setting are asked again. */
private const val READ_NS = 1_000_000_000L
