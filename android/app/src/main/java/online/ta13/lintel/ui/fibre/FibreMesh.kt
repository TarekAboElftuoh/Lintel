package online.ta13.lintel.ui.fibre

import android.graphics.Canvas
import android.graphics.Paint
import kotlin.math.max
import kotlin.math.sqrt

/**
 * All strands as one triangle mesh: a bright middle line with a soft edge on
 * each side, and for the glass fibres among them a faint sheath around it. One call for the whole picture costs the render thread far less
 * than a line for every segment. Hardware canvases draw meshes from Android 10.
 */
class FibreMesh {
    private val points = FibreState.SEGMENTS + 1
    private val capacity = FibreState.BUNDLES * FibreState.STRAND_TIERS[0] * points
    private val corners = capacity * ACROSS + SHEATHS * points * SHEATH_ACROSS
    private val vertices = FloatArray(corners * 2)
    private val colors = IntArray(corners)
    private val indices = ShortArray(capacity * PER_SEGMENT + SHEATHS * points * SHEATH_PER_SEGMENT)

    /** [tint] holds the colour of each bundle where it is held, [loose] the one of the rest. */
    fun draw(canvas: Canvas, geometry: FibreGeometry, tint: IntArray, loose: Int, density: Float, paint: Paint) {
        var used = 0
        var sheaths = 0
        for (n in 0 until FibreState.BUNDLES * geometry.strands) {
            val color = tint[n / geometry.strands]
            val first = n * points
            val sheath = if (geometry.tables.glass[n] && sheaths < SHEATHS) capacity * ACROSS + sheaths++ * points * SHEATH_ACROSS else -1
            for (k in 0 until points) {
                val at = first + k
                val lit = geometry.light[at]
                val joins = k < points - 1 && (lit > 0f || geometry.light[at + 1] > 0f)
                if (!joins && lit <= 0f && (k == 0 || geometry.light[at - 1] <= 0f)) continue
                vertex(geometry, at, k, lit, color, loose, density)
                if (joins) used = join(at * ACROSS, used, ACROSS)
                if (sheath < 0) continue
                sheath(at, sheath + k * SHEATH_ACROSS, lit, density * geometry.tables.taper[k])
                if (joins) used = join(sheath + k * SHEATH_ACROSS, used, SHEATH_ACROSS)
            }
        }
        if (used == 0) return
        canvas.drawVertices(
            Canvas.VertexMode.TRIANGLES, corners * 2, vertices, 0,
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
        // The edge fades out, so it reaches as far as a hard line is wide. Near
        // strands are wider, and a line swells where a packet passes.
        val wide = (0.75f + 0.5f * g.depth[at]) * g.tables.taper[k] + 0.7f * heat
        val reach = max(wide, 0.7f) * density / max(sqrt(dx * dx + dy * dy), 1e-3f)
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

    /** A flat tube around the line that [vertex] has just placed. */
    private fun sheath(at: Int, first: Int, lit: Float, density: Float) {
        val m = at * 2 * ACROSS
        val x = vertices[m + 2]
        val y = vertices[m + 3]
        val dx = vertices[m] - x
        val dy = vertices[m + 1] - y
        val out = SHEATH_REACH * density / max(sqrt(dx * dx + dy * dy), 1e-3f)
        val ink = colors[at * ACROSS]
        val faint = ink or ((lit * 0.26f * 255f).toInt() shl 24)
        for (i in 0 until SHEATH_ACROSS) {
            val off = out * (if (i == 0) 1f else if (i == 1) 0.72f else if (i == 2) -0.72f else -1f)
            vertices[(first + i) * 2] = x + dx * off
            vertices[(first + i) * 2 + 1] = y + dy * off
            colors[first + i] = if (i == 0 || i == SHEATH_ACROSS - 1) ink else faint
        }
    }

    /** Two triangles for each strip from this point to the next one. */
    private fun join(v: Int, from: Int, across: Int): Int {
        var i = from
        for (side in 0 until across - 1) {
            val a = v + side
            indices[i++] = a.toShort()
            indices[i++] = (a + 1).toShort()
            indices[i++] = (a + across).toShort()
            indices[i++] = (a + 1).toShort()
            indices[i++] = (a + across + 1).toShort()
            indices[i++] = (a + across).toShort()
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
        const val SHEATHS = 24
        const val SHEATH_ACROSS = 4
        const val SHEATH_PER_SEGMENT = 18
        const val SHEATH_REACH = 2.5f
    }
}
