package online.ta13.lintel.ui.fibre

import online.ta13.lintel.ui.fibre.FibreWeave.Companion.smooth
import kotlin.math.abs
import kotlin.math.exp
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.pow

/**
 * The prototype's fibre shader on the CPU: [FibreWeave] places the strands, and
 * here each point gets its light. Nothing is allocated per frame, and nothing
 * here touches Android. [FibreMesh] or [FibreLines] turn the result into a drawing.
 */
class FibreGeometry {
    private val points = FibreState.SEGMENTS + 1
    private val weave = FibreWeave()
    val px = weave.px
    val py = weave.py
    /** How much of a point a device holds: that much of its colour is the bundle's. */
    val hold = weave.hold

    /** Brightness of each point, 0 where nothing shows, and how white-hot it is. */
    val light = FloatArray(px.size)
    val heat = FloatArray(px.size)
    var strands = 0
        private set

    private var builtShape = -1
    private var builtZones = FloatArray(0)

    fun update(state: FibreState) {
        val spec = state.spec ?: return
        val budget = state.strandsPerBundle
        if (builtShape != state.shapeVersion || strands != budget || !builtZones.contentEquals(state.zones)) {
            builtShape = state.shapeVersion
            strands = budget
            if (builtZones.size != state.zones.size) builtZones = FloatArray(state.zones.size)
            state.zones.copyInto(builtZones)
            weave.weave(state, spec, budget)
        }
        // Fewer strands than the prototype's 64, each a little brighter.
        val gain = (64f / strands).pow(0.4f)
        for (g in 0 until FibreState.BUNDLES) {
            for (s in 0 until strands) shade(state, g, s, gain)
        }
    }

    /** For drawing a bundle in one colour: whether most of it is held. */
    fun held(g: Int): Boolean = hold[(g * strands + strands / 2) * points + points / 2] > 0.5f

    private fun shade(state: FibreState, g: Int, s: Int, gain: Float) {
        val b = state.bundles[g]
        val n = g * strands + s
        val speed = 1.1f + weave.tables.c[n] * 1.7f
        val phase = b.phase * (0.55f + weave.tables.b[n] * 0.9f) + weave.tables.a[n] * 9f
        val first = n * points
        // Read once: the loop below runs for every point of every frame.
        val opacity = b.opacity
        val hot = b.hot
        val wave = b.wave
        val cut = if (b.severGap > 0f) b.severGap * 0.5f else -1f
        // Moving bytes turn the near strands white-hot.
        val near = (hot * 1.4f).coerceAtMost(1f)
        for (k in 0 until points) {
            val at = first + k
            val t = k / (points - 1f)
            light[at] = 0f
            if (cut > 0f && abs(t - 0.5f) < cut) continue
            val tt = if (state.receiving) 1f - t else t
            val x = tt * speed - phase
            val f = x - floor(x)
            val f4 = f * f * f * f
            val run = f4 * f4 * f4 * f4
            val d = weave.depth[at]
            var a = opacity * (0.07f + 0.33f * d * d) +
                run * opacity * (0.35f + hot * 1.25f) * (0.35f + 0.65f * d)
            var front = 0f
            if (wave >= 0f && tt < wave) {
                front = exp((tt - wave) * 7f)
                a += front * (0.25f + 0.6f * d) * max(opacity, 0.35f)
            }
            a *= weave.dim[at] * gain
            if (a < DARK) continue
            light[at] = if (a < 1f) a else 1f
            var white = max(run * hot * 0.9f, front * 0.5f)
            if (near > 0f && d > 0.35f) white = max(white, smooth((d - 0.35f) / 0.55f) * near * weave.hold[at])
            heat[at] = white
        }
    }

    companion object {
        /** Below this nothing is worth drawing. */
        private const val DARK = 0.012f
    }
}
