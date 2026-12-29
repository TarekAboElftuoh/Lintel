package online.ta13.lintel.ui.fibre

import kotlin.math.abs
import kotlin.math.exp
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.sqrt

/**
 * The prototype's fibre shader on the CPU: [FibreWeave] places the strands, and
 * here each segment gets a brightness level. Nothing is allocated per frame,
 * and nothing here touches Android.
 */
class FibreGeometry {
    private val points = FibreState.SEGMENTS + 1
    private val capacity = FibreState.BUNDLES * FibreState.STRAND_TIERS[0] * points
    private val weave = FibreWeave()
    private val px = weave.px
    private val py = weave.py
    private val depth = weave.depth
    private val calm = weave.dim
    private val key = ByteArray(capacity)
    private val level = IntArray(GROUPS * LEVELS)

    /** `x0 y0 x1 y1` runs sorted by [group] and level, for `drawLines`. */
    val lines = FloatArray(capacity * 4)
    /** First float of each run; the next entry ends it. */
    val runs = IntArray(GROUPS * LEVELS + 1)

    private var builtShape = -1
    private var builtStrands = 0
    private var builtZones = FloatArray(0)

    fun update(state: FibreState) {
        val spec = state.spec ?: return
        val strands = state.strandsPerBundle
        if (builtShape != state.shapeVersion || builtStrands != strands || !builtZones.contentEquals(state.zones)) {
            builtShape = state.shapeVersion
            builtStrands = strands
            if (builtZones.size != state.zones.size) builtZones = FloatArray(state.zones.size)
            state.zones.copyInto(builtZones)
            weave.weave(state, spec, strands)
        }
        shade(state, strands)
    }

    private fun shade(state: FibreState, strands: Int) {
        level.fill(0)
        // Fewer strands than the prototype's 64, each a little brighter.
        val gain = (64f / strands).pow(0.4f)
        for (g in 0 until FibreState.BUNDLES) {
            val b = state.bundles[g]
            for (s in 0 until strands) {
                val id = g * 64f + s
                val h = FibreWeave.hash(id + 313f)
                val phase = b.phase * (0.55f + FibreWeave.hash(id + 71f) * 0.9f) + FibreWeave.hash(id) * 9f
                val first = (g * strands + s) * points
                for (k in 0 until points - 1) {
                    val at = first + k
                    val t = (k + 0.5f) / (points - 1f)
                    key[at] = NONE
                    if (abs(t - 0.5f) < b.severGap * 0.5f) continue
                    val tt = if (state.receiving) 1f - t else t
                    val x = tt * (1.1f + h * 1.7f) - phase
                    val f = x - floor(x)
                    val f4 = f * f * f * f
                    val run = f4 * f4 * f4 * f4
                    val d = depth[at]
                    var a = b.opacity * (0.07f + 0.33f * d * d) +
                        run * b.opacity * (0.35f + b.hot * 1.25f) * (0.35f + 0.65f * d)
                    var front = 0f
                    if (b.wave >= 0f && tt < b.wave) {
                        front = exp((tt - b.wave) * 7f)
                        a += front * (0.25f + 0.6f * d) * max(b.opacity, 0.35f)
                    }
                    a *= calm[at] * gain
                    if (a < 0.012f) continue
                    val white = b.danger < 0.5f && max(run * b.hot * 0.75f, front * 0.6f) > 0.33f
                    val group = if (white) WHITE else g
                    // Levels are spaced by square root: dim strands need finer steps.
                    val step = (sqrt(min(a, 1f)) * LEVELS).toInt().coerceIn(0, LEVELS - 1)
                    val slot = group * LEVELS + step
                    key[at] = slot.toByte()
                    level[slot]++
                }
                key[first + points - 1] = NONE
            }
        }
        runs[0] = 0
        for (i in level.indices) {
            runs[i + 1] = runs[i] + level[i] * 4
            level[i] = runs[i]
        }
        for (at in 0 until FibreState.BUNDLES * strands * points) {
            val slot = key[at].toInt()
            if (slot < 0) continue
            val to = level[slot]
            lines[to] = px[at]
            lines[to + 1] = py[at]
            lines[to + 2] = px[at + 1]
            lines[to + 3] = py[at + 1]
            level[slot] = to + 4
        }
    }

    companion object {
        const val LEVELS = 10
        /** Four bundles, then the white-hot packets of all of them. */
        const val GROUPS = FibreState.BUNDLES + 1
        const val WHITE = FibreState.BUNDLES
        private const val NONE: Byte = -1

        /** Middle brightness of a level. */
        fun alphaOf(level: Int): Float = ((level + 0.5f) / LEVELS).pow(2)
    }
}
