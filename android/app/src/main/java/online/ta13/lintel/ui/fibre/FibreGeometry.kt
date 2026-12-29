package online.ta13.lintel.ui.fibre

import online.ta13.lintel.ui.fibre.FibrePace.mix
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
    internal val depth = weave.depth
    internal val tables: StrandTables
        get() = weave.tables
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
        val tables = weave.tables
        val speed = 1.1f + tables.c[n] * 1.7f
        val phase = b.phase * (0.55f + tables.b[n] * 0.9f) + tables.a[n] * 9f
        val first = n * points
        // Read once: the loop below runs for every point of every frame.
        val opacity = b.opacity
        val wave = b.wave
        val rush = b.rush
        val lively = (b.hot * 3f).coerceAtMost(1f)
        val glass = opacity * (1f - 0.3f * lively)
        val cut = if (b.severGap > 0.001f) b.severGap * 0.5f * tables.tear[n] else -1f
        // The fade shrinks with the gap, so a healing strand closes without a jump.
        val fray = 0.05f * (b.severGap * 3f).coerceIn(0.001f, 1f)
        val leak = opacity * 0.3f * (b.severGap * 3f).coerceAtMost(1f)
        // Packets. Slow: short soft beads on some strands. Fast: long streaks on
        // nearly all of them. A head is never shorter than a segment, or it would blink.
        val carries = lively * (1f - smooth((tables.turn[n] - mix(0.36f, 1.12f, rush)) / 0.12f + 1f))
        val head = max(mix(0.07f, 0.018f, rush), 1.3f * speed / (points - 1f))
        val tail = max(mix(0.17f, 0.78f, rush), head * 2.4f)
        val strength = opacity * mix(1.05f, 0.85f, rush)
        val core = mix(0.75f, 0.95f, rush)
        for (k in 0 until points) {
            val at = first + k
            val t = k / (points - 1f)
            light[at] = 0f
            heat[at] = 0f
            val end = abs(t - 0.5f) - cut
            if (cut > 0f && end <= 0f) continue
            val tt = if (state.receiving) 1f - t else t
            val d = weave.depth[at]
            val near = d * d
            val n6 = near * near * near
            // Glass catches light where it turns towards you.
            val glint = n6 * n6
            var a = glass * (0.06f + 0.34f * near + 0.26f * glint)
            var run = 0f
            if (carries > 0f) {
                val x = tt * speed - phase
                val f = x - floor(x)
                if (f > 1f - tail) {
                    val q = ((f - 1f + tail) / (tail - head)).coerceAtMost(1f)
                    run = q * q * carries * (1f - smooth((f - 1f + head) / head))
                    a += run * strength * (0.3f + 0.7f * d)
                }
            }
            var front = 0f
            if (wave >= 0f && tt < wave) {
                front = exp((tt - wave) * 7f)
                a += front * (0.25f + 0.6f * d) * max(opacity, 0.35f)
            }
            // A cut leaves uneven, fading ends, and light leaks out of them.
            if (cut > 0f) a = a * smooth(end / fray) + if (end < 0.03f) leak * d else 0f
            a *= weave.dim[at] * gain
            if (a < DARK) continue
            light[at] = if (a < 1f) a else 1f
            // Only the heart of a packet, a front and a glint run towards white.
            heat[at] = max(max(run * run * core, front * 0.5f), glint * 0.22f)
        }
    }

    companion object {
        /** Below this nothing is worth drawing. */
        private const val DARK = 0.012f
    }
}
