package online.ta13.lintel.ui.fibre

import android.content.Context
import android.graphics.Paint
import android.graphics.PorterDuff
import android.graphics.PorterDuffXfermode
import android.os.PowerManager
import android.provider.Settings
import androidx.compose.foundation.Canvas
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.delay
import online.ta13.lintel.ui.theme.LintelColors

/**
 * Optical Fibers Compose Canvas (blueprint §3.2).
 * - Every frame while light or a device moves; about 30 a second while strands only drift.
 * - Zero frames with animations off or in battery saver: the strands are there, but still.
 * - The tick is read ONLY in draw and placement, preventing any recomposition while flowing.
 * - Stops automatically below `Lifecycle.State.STARTED`.
 */
@Composable
fun FibreCanvas(state: FibreState, modifier: Modifier = Modifier) {
    val context = LocalContext.current
    val lifecycleOwner = LocalLifecycleOwner.current
    val geometry = remember { FibreGeometry() }
    // Light adds up where strands cross, exactly as in the prototype.
    val paint = remember {
        Paint().apply {
            style = Paint.Style.STROKE
            isAntiAlias = true
            xfermode = PorterDuffXfermode(PorterDuff.Mode.ADD)
        }
    }

    LaunchedEffect(lifecycleOwner, state.wakeToken) {
        lifecycleOwner.repeatOnLifecycle(Lifecycle.State.STARTED) {
            // Read again on every return: it may have been changed in the meantime.
            state.resume(isReducedMotion(context))
            var last = 0L
            while (state.isBusy || state.isDrifting) {
                if (!state.isBusy) delay(DRIFT_GAP_MS)
                val now = withFrameNanos { it }
                // Skip frames under 15 ms apart (~60 fps cap).
                if (last != 0L && now - last < MIN_FRAME_NS) continue
                state.step(if (last == 0L) FIRST_STEP else (now - last) / 1_000_000_000f)
                last = now
                state.frame = now
            }
        }
    }

    Canvas(modifier = modifier) {
        // Read tick strictly in draw phase so composition is never triggered.
        state.frame
        val started = System.nanoTime()
        geometry.update(state)
        drawIntoCanvas { canvas ->
            for (group in 0 until FibreGeometry.GROUPS) {
                val white = group == FibreGeometry.WHITE
                val color = if (white) HOT else state.bundles[group].color()
                paint.strokeWidth = (if (white) 1.4f else 1.1f) * density
                for (level in 0 until FibreGeometry.LEVELS) {
                    val run = group * FibreGeometry.LEVELS + level
                    val from = geometry.runs[run]
                    val count = geometry.runs[run + 1] - from
                    if (count == 0) continue
                    paint.color = color.copy(alpha = FibreGeometry.alphaOf(level)).toArgb()
                    canvas.nativeCanvas.drawLines(geometry.lines, from, count, paint)
                }
            }
        }
        state.reportDrawMs((System.nanoTime() - started) / 1_000_000f)
    }
}

/** Unlit glass is grey stone; colour arrives with light. */
private fun BundleState.color(): Color {
    val k = ((opacity - 0.12f) / 0.43f).coerceIn(0f, 1f)
    val lit = lerp(LintelColors.Unlit, LintelColors.Main, k * k * (3f - 2f * k))
    return lerp(lit, LintelColors.Danger, danger)
}

private fun isReducedMotion(context: Context): Boolean = try {
    val scale = Settings.Global.getFloat(context.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f)
    scale == 0f || context.getSystemService(PowerManager::class.java)?.isPowerSaveMode == true
} catch (_: RuntimeException) {
    false
}

private val HOT = Color(0xFFD9FFF4)
private const val MIN_FRAME_NS = 15_000_000L
private const val FIRST_STEP = 0.016f
/** With the wait for the next display frame this comes to about 30 frames a second. */
private const val DRIFT_GAP_MS = 24L
