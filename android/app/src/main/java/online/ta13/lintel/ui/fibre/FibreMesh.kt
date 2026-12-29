package online.ta13.lintel.ui.fibre

import android.graphics.Canvas
import android.graphics.Paint
import kotlin.math.max
import kotlin.math.sqrt

/**
 * All strands as one triangle mesh: a bright middle line with a soft edge on
 * each side. One call for the whole picture costs the render thread far less
 * than a line for every segment. Hardware canvases draw meshes from Android 10.
 */
class FibreMesh {
    private val points = FibreState.SEGMENTS + 1
    private val capacity = FibreState.BUNDLES * FibreState.STRAND_TIERS[0] * points
    private val vertices = FloatArray(capacity * 2 * ACROSS)
    private val colors = IntArray(capacity * ACROSS)
    private val indices = ShortArray(capacity * PER_SEGMENT)

    /** [tint] holds the colour of each bundle where it is held, [loose] the one of the rest. */
    fun draw(canvas: Canvas, geometry: FibreGeometry, tint: IntArray, loose: Int, density: Float, paint: Paint) {
        var used = 0
        for (n in 0 until FibreState.BUNDLES * geometry.strands) {
            val color = tint[n / geometry.strands]
            val first = n * points
            for (k in 0 until points) {
                val at = first + k
                val lit = geometry.light[at]
                val joins = k < points - 1 && (lit > 0f || geometry.light[at + 1] > 0f)
                if (!joins && lit <= 0f && (k == 0 || geometry.light[at - 1] <= 0f)) continue
                vertex(geometry, at, k, lit, color, loose, density)
                if (joins) used = join(at * ACROSS, used)
            }
        }
        if (used == 0) return
        canvas.drawVertices(
            Canvas.VertexMode.TRIANGLES, capacity * 2 * ACROSS, vertices, 0,
            null, 0, colors, 0, indices, 0, used, paint,
        )
    }

    private fun vertex(g: FibreGeometry, at: Int, k: Int, lit: Float, color: Int, loose: Int, density: Float) {
        val x = g.px[at]
        val y = g.py[at]
        val from = if (k == 0) at else at - 1
        val to = if (k == points - 1) at else at + 1
        val dx = g.px[to] - g.px[from]
        val dy = g.py[to] - g.py[from]
        val heat = g.heat[at]
        // The edge fades out, so it reaches as far as a hard line is wide.
        val reach = (1.1f + 0.3f * heat) * density / max(sqrt(dx * dx + dy * dy), 1e-3f)
        val v = at * 2 * ACROSS
        vertices[v] = x - dy * reach
        vertices[v + 1] = y + dx * reach
        vertices[v + 2] = x
        vertices[v + 3] = y
        vertices[v + 4] = x + dy * reach
        vertices[v + 5] = y - dx * reach
        val hold = g.hold[at]
        val base = if (hold < 0.01f) loose else if (hold > 0.99f) color else mix(loose, color, hold)
        val ink = if (heat > 0.01f) mix(base, WHITE, heat) else base
        colors[at * ACROSS] = ink
        colors[at * ACROSS + 1] = ink or ((lit * 255f).toInt() shl 24)
        colors[at * ACROSS + 2] = ink
    }

    /** Four triangles from this point to the next one. */
    private fun join(v: Int, from: Int): Int {
        var i = from
        for (side in 0 until ACROSS - 1) {
            val a = v + side
            indices[i++] = a.toShort()
            indices[i++] = (a + 1).toShort()
            indices[i++] = (a + ACROSS).toShort()
            indices[i++] = (a + 1).toShort()
            indices[i++] = (a + ACROSS + 1).toShort()
            indices[i++] = (a + ACROSS).toShort()
        }
        return i
    }

    private fun mix(a: Int, b: Int, k: Float): Int {
        fun part(shift: Int): Int {
            val from = a shr shift and 0xFF
            return (from + ((b shr shift and 0xFF) - from) * k).toInt() shl shift
        }
        return part(16) or part(8) or part(0)
    }

    private companion object {
        const val WHITE = 0xFFFFFF
        const val ACROSS = 3
        const val PER_SEGMENT = 12
    }
}
