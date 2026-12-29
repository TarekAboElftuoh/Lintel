package online.ta13.lintel.ui.fibre

import android.graphics.Canvas
import android.graphics.Paint
import kotlin.math.max
import kotlin.math.pow
import kotlin.math.sqrt

/**
 * The strands as separate lines, sorted by colour and brightness level, for
 * Android 9 and older, whose hardware canvas cannot draw a [FibreMesh].
 */
class FibreLines {
    private val points = FibreState.SEGMENTS + 1
    private val capacity = FibreState.BUNDLES * FibreState.STRAND_TIERS[0] * points
    private val key = ByteArray(capacity)
    private val level = IntArray(GROUPS * LEVELS)
    private val lines = FloatArray(capacity * 4)
    /** First float of each run; the next entry ends it. */
    private val runs = IntArray(GROUPS * LEVELS + 1)

    fun draw(canvas: Canvas, geometry: FibreGeometry, tint: IntArray, loose: Int, density: Float, paint: Paint) {
        sort(geometry)
        for (run in 0 until GROUPS * LEVELS) {
            val count = runs[run + 1] - runs[run]
            if (count == 0) continue
            val group = run / LEVELS
            val alpha = ((run % LEVELS + 0.5f) / LEVELS).pow(2)
            paint.color = (if (group == HOT_GROUP) WHITE else if (geometry.held(group)) tint[group] else loose) or ((alpha * 255f).toInt() shl 24)
            paint.strokeWidth = (if (group == HOT_GROUP) 1.4f else 1.1f) * density
            canvas.drawLines(lines, runs[run], count, paint)
        }
    }

    private fun sort(g: FibreGeometry) {
        level.fill(0)
        val total = FibreState.BUNDLES * g.strands * points
        for (at in 0 until total) {
            key[at] = NONE
            if (at % points == points - 1 || g.light[at] <= 0f || g.light[at + 1] <= 0f) continue
            val group = if (g.heat[at] > 0.33f) HOT_GROUP else at / (points * g.strands)
            // Levels are spaced by square root: dim strands need finer steps.
            val light = sqrt(max(g.light[at], g.light[at + 1]))
            val slot = group * LEVELS + (light * LEVELS).toInt().coerceIn(0, LEVELS - 1)
            key[at] = slot.toByte()
            level[slot]++
        }
        for (i in level.indices) {
            runs[i + 1] = runs[i] + level[i] * 4
            level[i] = runs[i]
        }
        for (at in 0 until total) {
            val slot = key[at].toInt()
            if (slot < 0) continue
            val to = level[slot]
            lines[to] = g.px[at]
            lines[to + 1] = g.py[at]
            lines[to + 2] = g.px[at + 1]
            lines[to + 3] = g.py[at + 1]
            level[slot] = to + 4
        }
    }

    private companion object {
        const val WHITE = 0xFFFFFF
        const val LEVELS = 10
        const val HOT_GROUP = FibreState.BUNDLES
        /** Four bundles, then the white-hot packets of all of them. */
        const val GROUPS = FibreState.BUNDLES + 1
        const val NONE: Byte = -1
    }
}
