package online.ta13.lintel.ui.fibre

import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.floor
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min
import kotlin.math.sin

/**
 * Where every strand is, frame by frame: the vertex shader of `shader.rs` on
 * the CPU, with the same formulas. All shapes move all the time, so what depends
 * on the strand alone is worked out once in [StrandTables].
 */
class FibreWeave {
    private val points = StrandTables.POINTS
    private val capacity = FibreState.BUNDLES * FibreState.STRAND_TIERS[0] * points
    val px = FloatArray(capacity)
    val py = FloatArray(capacity)
    /** How near a strand is, 0..1, how much a device holds it, and how much text dims it. */
    val depth = FloatArray(capacity)
    val hold = FloatArray(capacity)
    val dim = FloatArray(capacity)

    internal var tables = StrandTables(0)
        private set
    private val zones = QuietZones()
    private val wave = FloatArray(points)
    // The strand at hand while it is loose.
    private val lx = FloatArray(points)
    private val ly = FloatArray(points)
    private val lz = FloatArray(points)

    // The wisp at hand: its three numbers, its place without strays, its heading.
    private var wi = 0f
    private var wj = 0f
    private var wk = 0f
    private var around = 0f
    private var far = 0f
    private var wander = 0f
    private var driftX = 0f
    private var driftY = 0f

    fun weave(state: FibreState, spec: StageSpec, strands: Int) {
        if (tables.strands != strands) tables = StrandTables(strands)
        zones.set(state.zones, spec)
        for (g in 0 until FibreState.BUNDLES) {
            for (m in 0 until StrandTables.WISPS) {
                settle(state.tau, g + 4f * m)
                for (s in m until strands step StrandTables.WISPS) strand(state, spec, g, s, strands)
            }
        }
    }

    /**
     * Where a wisp lives while it is loose. The four wisps of a bundle sit a
     * quarter turn apart around the stage, so any bundle reaches a device from
     * all sides, and every tip already looks inwards.
     */
    private fun settle(tau: Float, w: Float) {
        wi = hash(w + 901f)
        wj = hash(w + 947f)
        wk = hash(w + 983f)
        around = TURN * (w + 0.7f * wi) / 16f + 0.35f
        far = 0.56f + 0.4f * wj
        wander = (wk - 0.5f) * 2.2f + 0.3f * sin(beat(12f, 10f, wj, tau) + wk * TURN)
        driftX = 0.05f * sin(beat(14f, 12f, wi, tau) + wj * TURN)
        driftY = 0.07f * cos(beat(13f, 14f, wk, tau) + wi * TURN)
        val at = beat(22f, 14f, wi, tau) + wj * TURN
        val bend = 4f + 3f * wk
        for (k in wave.indices) wave[k] = 0.09f * sin((k / (points - 1f) - 0.5f) * bend + at)
    }

    private fun strand(state: FibreState, spec: StageSpec, g: Int, s: Int, strands: Int) {
        val n = g * strands + s
        val first = n * points
        val tau = state.tau
        val a = tables.a[n]
        val b = tables.b[n]
        val c = tables.c[n]
        val d = tables.d[n]
        val wide = spec.screenWidth
        val high = spec.height
        val small = min(wide, high)

        // Adrift. Some strands belong to no wisp.
        val stray = d >= 0.84f
        val id = g * 64f + s
        val angle = if (stray) TURN * hash(id + 19f) else around
        val out = 0.54f * if (stray) 0.25f + 0.75f * hash(id + 37f) else far
        val atX = out * cos(angle)
        val atY = out * sin(angle)
        val turn = atan2(-atY * high, -atX * wide) + wander + if (stray) (a - 0.5f) * 1.2f else 0f
        val headX = cos(turn)
        val headY = sin(turn)
        val homeX = (atX + driftX + 0.5f) * wide
        val homeY = spec.top + (atY + driftY + 0.5f) * high
        val length = max(wide, high) * (0.34f + 0.28f * wj)
        val girth = small * (0.05f + 0.1f * wk) * tables.girth[n]
        // Strands of a wisp turn around its axis, half of the wisps the other way.
        val roll = beat(14f, 18f, d, tau) * if (wk > 0.5f) 1f else -1f
        val rollCos = cos(roll)
        val rollSin = sin(roll)
        val shiverAt = beat(34f, 16f, wk, tau) + a * 2.5f
        val shiverSin = length * 0.035f * sin(shiverAt)
        val shiverCos = length * 0.035f * cos(shiverAt)
        val stretch = length * (0.75f + 0.5f * c)
        val shift = (d - 0.5f) * length * 0.35f
        for (k in 0 until points) {
            val at = first + k
            val x = (k / (points - 1f) - 0.5f) * stretch + shift
            val y = length * wave[k] + shiverSin * tables.shiverCos[k] + shiverCos * tables.shiverSin[k] +
                girth * tables.looseEnv[k] * (tables.looseCos[at] * rollCos - tables.looseSin[at] * rollSin)
            lx[k] = homeX + headX * x - headY * y
            ly[k] = homeY + headY * x + headX * y
            lz[k] = tables.looseSin[at] * rollCos + tables.looseCos[at] * rollSin
        }

        // Held: the tail stays where it floats, the tip is in the circle. Moving
        // bytes pull the same strand straight and its tail outwards.
        val slack = state.tether.slackOf(g)
        val tight = 1f - slack
        val ex = spec.flip(state.tether.endX[g])
        val ey = state.tether.endY[g]
        val reach = max(hypot(ex - lx[0], ey - ly[0]), 1f)
        val dirX = (ex - lx[0]) / reach
        val dirY = (ey - ly[0]) / reach
        val fx = lx[0] - dirX * reach * 0.3f * tight
        val fy = ly[0] - dirY * reach * 0.3f * tight
        val len = reach * (1f + 0.3f * tight)
        // One that floats right beside its device would curl into a hook: it goes dark.
        val cramped = 1f - smooth((reach / max(wide, high) - 0.08f) / 0.14f)
        // It comes in at its own angle, so a wisp opens like a fan.
        val bend = ((wi - 0.5f) * 1.5f + (a - 0.5f) * 0.7f) * (0.35f + 0.65f * slack)
        val follow = 0.75f * slack
        val p1x = fx + (dirX + (headX - dirX) * follow) * len * 0.36f
        val p1y = fy + (dirY + (headY - dirY) * follow) * len * 0.36f
        val p2x = ex - (dirX * cos(bend) - dirY * sin(bend)) * len * 0.4f
        val p2y = ey - (dirX * sin(bend) + dirY * cos(bend)) * len * 0.4f
        val radius = small * (0.03f + 0.07f * wk) * tables.girth[n] * (0.55f + 0.45f * slack)
        val bowAt = beat(38f, 9f, wj, tau) + wi * TURN
        val rippleAt = beat(58f, 30f, b, tau) + a * 9f
        val rippleSin = 0.016f * sin(rippleAt)
        val rippleCos = 0.016f * cos(rippleAt)

        // Caught one after another, each by its tip. Letting go starts everywhere at once.
        val leave = state.tether.leave[g]
        val late = tables.late[n] + (0.62f - 0.69f * tables.late[n]) * leave
        val caught = (1f - state.tether.free[g]) * 2.6f - late

        for (k in 0 until points) {
            val at = first + k
            val t = k / (points - 1f)
            val u = 1f - t
            var x = lx[k]
            var y = ly[k]
            var z = lz[k]
            val grip = ease(caught - 0.7f * (u + (t - u) * leave)) * (1f - slack * 0.3f * u * u)
            if (grip > 0f) {
                val wind = tables.windCos[at] * rollCos - tables.windSin[at] * rollSin
                val rise = tables.windSin[at] * rollCos + tables.windCos[at] * rollSin
                val sway = slack * len * tables.mid[k] * (0.05f * sin(bowAt + t * 2.4f) +
                    rippleSin * tables.rippleCos[k] + rippleCos * tables.rippleSin[k])
                val off = radius * tables.mid[k] * u * wind + sway
                val hx = u * u * u * fx + 3f * u * u * t * p1x + 3f * u * t * t * p2x + t * t * t * ex - dirY * off
                val hy = u * u * u * fy + 3f * u * u * t * p1y + 3f * u * t * t * p2y + t * t * t * ey + dirX * off
                x += (hx - x) * grip
                y += (hy - y) * grip
                z += (lz[0] + (rise - lz[0]) * t - z) * grip
            }
            px[at] = spec.flip(x)
            py[at] = y
            depth[at] = z * 0.5f + 0.5f
            hold[at] = grip
            // Loose ends fade out instead of being cut off.
            val looseness = if (grip < 0.75f) 1f else (1f - grip) * 4f
            // Hundreds of strands meet in the circle: each gives way to the others.
            dim[at] = zones.at(px[at], y) * (1f + looseness * (tables.endFade[k] - 1f)) *
                (1f - grip * tables.crowd[k]) * (1f - grip * cramped)
        }
    }

    companion object {
        internal const val TURN = 6.283f

        /** Shapes are computed right to left; left to right mirrors them. */
        internal fun StageSpec.flip(x: Float) = if (rtl) x else screenWidth - x

        /** Whole turns per clock round, so the clock can wrap without a jump. */
        private fun beat(low: Float, range: Float, h: Float, tau: Float) = floor(low + range * h) * tau

        internal fun smooth(v: Float): Float {
            if (v <= 0f) return 0f
            return if (v >= 1f) 1f else v * v * (3f - 2f * v)
        }

        private fun ease(v: Float): Float {
            if (v <= 0f) return 0f
            return if (v >= 1f) 1f else v * v * v * (v * (v * 6f - 15f) + 10f)
        }

        internal fun hash(n: Float): Float {
            val v = sin(n * 127.1 + 3.7) * 43758.5453
            return (v - floor(v)).toFloat()
        }
    }
}
