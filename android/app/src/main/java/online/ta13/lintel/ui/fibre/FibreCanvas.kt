package online.ta13.lintel.ui.fibre

import android.graphics.Paint
import android.graphics.PorterDuff
import android.graphics.PorterDuffXfermode
import android.os.Build
import androidx.compose.foundation.Canvas
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.nativeCanvas

/**
 * The fibres without OpenGL ES 3: built on the main thread, drawn by the window's own
 * canvas. [FibreLayer] moves them. The tick is read ONLY in draw, so nothing recomposes.
 */
@Composable
internal fun FibreCanvas(state: FibreState, modifier: Modifier = Modifier) {
    val geometry = remember { FibreGeometry() }
    val mesh = remember { if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) FibreMesh() else null }
    val lines = remember { if (mesh == null) FibreLines() else null }
    val tint = remember { IntArray(FibreState.BUNDLES) }
    // Light adds up where strands cross, exactly as in the prototype.
    val paint = remember {
        Paint().apply {
            // Meshes take their colours from the points, times this white.
            color = android.graphics.Color.WHITE
            style = if (mesh != null) Paint.Style.FILL else Paint.Style.STROKE
            isAntiAlias = mesh == null
            xfermode = PorterDuffXfermode(PorterDuff.Mode.ADD)
        }
    }

    // A layer of its own: a new frame then redraws the strands, not every word above them.
    Canvas(modifier = modifier.graphicsLayer()) {
        // Read tick strictly in draw phase so composition is never triggered.
        state.frame
        val started = System.nanoTime()
        geometry.update(state)
        drawIntoCanvas { canvas ->
            for (b in state.bundles) tint[b.kind.index] = b.ink.rgb
            val target = canvas.nativeCanvas
            mesh?.draw(target, geometry, tint, state.loose.rgb, density, paint)
            lines?.draw(target, geometry, tint, state.loose.rgb, density, paint)
        }
        val done = System.nanoTime()
        state.load.note(late = (done - started) / 1_000_000f > SLOW_MS, done)
    }
}

/** Three quarters of a frame at 60 a second. */
private const val SLOW_MS = 12f
