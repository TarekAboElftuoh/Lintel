package online.ta13.lintel.ui.fibre

import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.sin
import kotlin.math.sqrt
import online.ta13.lintel.ui.fibre.FibreWeave.Companion.TURN
import online.ta13.lintel.ui.fibre.FibreWeave.Companion.hash
import online.ta13.lintel.ui.fibre.FibreWeave.Companion.smooth

/** Everything about a strand that never changes, for one strand budget. */
internal class StrandTables(val strands: Int) {
    private val count = FibreState.BUNDLES * strands
    private fun id(n: Int) = (n / strands) * 64f + n % strands

    val a = FloatArray(count) { hash(id(it)) }
    val b = FloatArray(count) { hash(id(it) + 71f) }
    val c = FloatArray(count) { hash(id(it) + 313f) }
    val d = FloatArray(count) { hash(id(it) + 517f) }
    /** Distance from the wisp's axis, and when a strand is caught. */
    val girth = FloatArray(count) { 0.2f + 0.8f * sqrt(b[it]) }
    val late = FloatArray(count) {
        val wisp = (it / strands) + 4f * (it % strands % WISPS)
        0.55f * hash(hash(wisp + 901f) * 61f + d[it]) + 0.35f * a[it]
    }
    /** One in eight is a glass fibre: a sheath around its core. */
    val glass = BooleanArray(count) { part(c[it] * 7.31f) >= 0.875f }
    /** Which strands carry packets first, and how far each one is torn by a cut. */
    val turn = FloatArray(count) { part(c[it] * 3.77f) }
    val tear = FloatArray(count) { 0.88f + 0.26f * part(c[it] * 5.13f) }

    // Per point along any strand.
    val mid = line { max(sin(PI.toFloat() * it), 0f) }
    /** Strands taper towards both ends, and give way where they all meet. */
    val taper = line { 0.6f + 0.4f * max(sin(PI.toFloat() * it), 0f) }
    val crowd = line { 0.7f - 0.7f * smooth((1f - it) / 0.16f) }
    val looseEnv = line { 0.35f + 0.65f * sin(PI.toFloat() * it) }
    val endFade = line { smooth(it / 0.16f) * smooth((1f - it) / 0.16f) }
    val rippleSin = line { sin(it * 6f) }
    val rippleCos = line { cos(it * 6f) }
    val shiverSin = line { sin((it - 0.5f) * 11f) }
    val shiverCos = line { cos((it - 0.5f) * 11f) }

    // Per point of each strand: the winding, held and adrift.
    private fun wind(n: Int, t: Float) = a[n] * TURN + t * (2.2f + b[n] * 2.6f)
    private fun coil(n: Int, t: Float) = a[n] * TURN + t * (2f + b[n] * 2.2f)
    val windSin = grid { n, t -> sin(wind(n, t)) }
    val windCos = grid { n, t -> cos(wind(n, t)) }
    val looseSin = grid { n, t -> sin(coil(n, t)) }
    val looseCos = grid { n, t -> cos(coil(n, t)) }

    private inline fun line(f: (Float) -> Float) = FloatArray(POINTS) { f(it / (POINTS - 1f)) }
    private inline fun grid(f: (Int, Float) -> Float) =
        FloatArray(count * POINTS) { f(it / POINTS, (it % POINTS) / (POINTS - 1f)) }

    private fun part(v: Float) = v - floor(v)

    companion object {
        const val POINTS = FibreState.SEGMENTS + 1
        /** Groups that a bundle falls into, a quarter turn apart around the stage. */
        const val WISPS = 4
    }
}

/** Where strands dim so that text never fights the light. */
internal class QuietZones {
    private var zones = FloatArray(0)
    private var top = 0f
    private var bottom = 0f
    private var density = 1f

    fun set(from: FloatArray, spec: StageSpec) {
        zones = from
        top = spec.top
        bottom = spec.top + spec.height
        density = spec.density
    }

    fun at(x: Float, y: Float): Float {
        var light = 1f
        var z = 0
        while (z < zones.size) {
            val margin = zones[z + 4]
            if (zones[z + 2] > zones[z]) {
                // Plain comparisons: this runs for every point of every frame.
                val dx = if (x < zones[z]) zones[z] - x else if (x > zones[z + 2]) x - zones[z + 2] else 0f
                val dy = if (y < zones[z + 1]) zones[z + 1] - y else if (y > zones[z + 3]) y - zones[z + 3] else 0f
                if (dx < margin && dy < margin) light *= FLOOR + (1f - FLOOR) * smooth(sqrt(dx * dx + dy * dy) / margin)
            }
            z += SIZE
        }
        // Bars above and below the stage hold text: the light ends there.
        val out = if (top - y > y - bottom) top - y else y - bottom
        if (out > -28f * density) light *= 1f - 0.9f * smooth((out / density + 28f) / 66f)
        return light
    }

    companion object {
        /** Left, top, right, bottom, margin. */
        const val SIZE = 5
        private const val FLOOR = 0.05f
    }
}
