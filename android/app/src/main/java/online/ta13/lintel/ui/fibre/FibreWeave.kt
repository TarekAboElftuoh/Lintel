package online.ta13.lintel.ui.fibre

import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.floor
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.sin

/**
 * Where every strand is, frame by frame: the vertex shader of `shader.rs` on
 * the CPU. All shapes move all the time, so what depends on the strand alone is
 * worked out once in [StrandTables]; a frame costs a few sums for each point.
 */
class FibreWeave {
    private val points = StrandTables.POINTS
    private val capacity = FibreState.BUNDLES * FibreState.STRAND_TIERS[0] * points
    val px = FloatArray(capacity)
    val py = FloatArray(capacity)
    /** How near a strand is, 0..1, and how much text and loose ends dim it. */
    val depth = FloatArray(capacity)
    val dim = FloatArray(capacity)

    internal var tables = StrandTables(0)
        private set
    private val zones = QuietZones()
    // One bundle's axis and one wisp's slow wave.
    private val cx = FloatArray(points)
    private val cy = FloatArray(points)
    private val nx = FloatArray(points)
    private val ny = FloatArray(points)
    private val waves = Array(StrandTables.WISPS) { FloatArray(points) }

    fun weave(state: FibreState, spec: StageSpec, strands: Int) {
        if (tables.strands != strands) tables = StrandTables(strands)
        zones.set(state.zones, spec)
        for (g in 0 until FibreState.BUNDLES) {
            axis(state, spec, g)
            for (w in 0 until StrandTables.WISPS) wave(state.tau, g * StrandTables.WISPS + w, waves[w])
            for (s in 0 until strands) strand(state, spec, g, s, strands)
        }
    }

    /** The middle line of a held bundle, bowing slowly while it hangs loose. */
    private fun axis(state: FibreState, spec: StageSpec, g: Int) {
        val ax = if (spec.tall) 0f else -1f
        val ay = if (spec.tall) -1f else 0f
        val sx = spec.flip(state.sourceX)
        val sy = state.sourceY
        val ex = spec.flip(state.tether.endX[g])
        val ey = state.tether.endY[g]
        val reach = abs((ex - sx) * ax + (ey - sy) * ay)
        val p1x = sx + ax * reach * 0.52f
        val p1y = sy + ay * reach * 0.52f
        val p2x = ex - ax * reach * 0.46f
        val p2y = ey - ay * reach * 0.46f
        val sway = state.tether.slack * state.targets.spread * 0.15f
        for (k in 0 until points) {
            val t = k / (points - 1f)
            val u = 1f - t
            val dx = u * u * (p1x - sx) + 2f * u * t * (p2x - p1x) + t * t * (ex - p2x)
            val dy = u * u * (p1y - sy) + 2f * u * t * (p2y - p1y) + t * t * (ey - p2y)
            val len = max(hypot(dx, dy), 1e-4f)
            nx[k] = -dy / len
            ny[k] = dx / len
            val bow = sway * tables.mid[k] * sin(38f * state.tau + g * 1.7f + t * 2.4f)
            cx[k] = u * u * u * sx + 3f * u * u * t * p1x + 3f * u * t * t * p2x + t * t * t * ex + nx[k] * bow
            cy[k] = u * u * u * sy + 3f * u * u * t * p1y + 3f * u * t * t * p2y + t * t * t * ey + ny[k] * bow
        }
    }

    private fun wave(tau: Float, wisp: Int, out: FloatArray) {
        val i = hash(wisp + 901f)
        val at = beat(22f, 14f, i, tau) + hash(wisp + 947f) * TURN
        val bend = 4f + 3f * hash(wisp + 983f)
        for (k in out.indices) out[k] = 0.09f * sin((k / (points - 1f) - 0.5f) * bend + at)
    }

    private fun strand(state: FibreState, spec: StageSpec, g: Int, s: Int, strands: Int) {
        val n = g * strands + s
        val tau = state.tau
        val id = g * 64f + s
        val a = tables.a[n]
        val b = tables.b[n]
        val c = tables.c[n]
        val d = tables.d[n]
        val slack = state.tether.slack
        val spread = state.targets.spread
        val ax = if (spec.tall) 0f else -1f
        val ay = if (spec.tall) -1f else 0f

        // Held: winding, plus a ripple while it hangs loose.
        val twist = slack * 0.55f * sin(beat(44f, 34f, d, tau) + a * TURN)
        val twistCos = cos(twist)
        val twistSin = sin(twist)
        val radius = spread * tables.reach[n]
        val ripple = slack * spread * 0.05f
        val rippleAt = beat(58f, 30f, b, tau) + a * 9f
        val rippleSin = ripple * sin(rippleAt)
        val rippleCos = ripple * cos(rippleAt)

        // Adrift: the wisp it belongs to, or its own way.
        val wisp = s % StrandTables.WISPS
        val w = (g * StrandTables.WISPS + wisp).toFloat()
        val i = hash(w + 901f)
        val j = hash(w + 947f)
        val h = hash(w + 983f)
        val stray = d >= 0.84f
        val lie = if (spec.tall) PI.toFloat() / 2f else 0f
        val turn = lie + (i - 0.5f) * 1.5f + 0.3f * sin(beat(12f, 10f, j, tau) + h * TURN) +
            if (stray) (a - 0.5f) * 1.6f else 0f
        val turnCos = cos(turn)
        val turnSin = sin(turn)
        val atX = (if (stray) hash(id + 19f) else fract(0.5f + (w + 1f) * 0.7548777f)) +
            0.06f * sin(beat(14f, 12f, i, tau) + j * TURN)
        val atY = (if (stray) hash(id + 37f) else fract(0.5f + (w + 1f) * 0.5698403f)) +
            0.09f * cos(beat(13f, 14f, h, tau) + i * TURN)
        val midX = atX * spec.screenWidth
        val midY = spec.top + atY * spec.height
        val along = max(spec.screenWidth, spec.height)
        val length = along * (0.36f + 0.3f * j)
        val girth = min(spec.screenWidth, spec.height) * (0.05f + 0.1f * h) * tables.girth[n]
        val loose = 0.8f * sin(beat(16f, 14f, a, tau) + b * TURN)
        val looseCos = cos(loose)
        val looseSin = sin(loose)
        val shiverAt = beat(34f, 16f, h, tau) + a * 2.5f
        val shiverSin = length * 0.035f * sin(shiverAt)
        val shiverCos = length * 0.035f * cos(shiverAt)
        val stretch = length * (0.75f + 0.5f * c)
        val shift = (d - 0.5f) * length * 0.35f

        val caught = (1f - state.tether.free[g]) * 1.85f - a * 0.4f
        val leave = state.tether.leave[g]
        val pullX = spec.flip(state.gatherX)
        val pull = state.gatherStrength
        val near = min((150f + 130f * pull) * spec.density, spread * 0.8f)

        for (k in 0 until points) {
            val at = n * points + k
            val t = k / (points - 1f)
            val u = 1f - t
            val grip = smooth(caught - (u + (t - u) * leave) * 0.45f) * (1f - slack * 0.2f * u * u)

            val free = tables.looseCos[at] * looseCos - tables.looseSin[at] * looseSin
            var z = tables.looseSin[at] * looseCos + tables.looseCos[at] * looseSin
            val fx = (t - 0.5f) * stretch + shift
            val fy = length * waves[wisp][k] + shiverSin * tables.shiverCos[k] + shiverCos * tables.shiverSin[k] +
                girth * tables.looseEnv[k] * free
            var x = midX + fx * turnCos - fy * turnSin
            var y = midY + fx * turnSin + fy * turnCos
            if (grip > 0f) {
                val wind = tables.windCos[at] * twistCos - tables.windSin[at] * twistSin
                val rise = tables.windSin[at] * twistCos + tables.windCos[at] * twistSin
                val r = radius * tables.env[k]
                val out = r * wind + tables.mid[k] * (rippleSin * tables.rippleCos[k] + rippleCos * tables.rippleSin[k])
                x += (cx[k] + nx[k] * out + ax * rise * r * 0.18f - x) * grip
                y += (cy[k] + ny[k] * out + ay * rise * r * 0.18f - y) * grip
                z += (rise - z) * grip
            }
            if (pull > 0.005f) {
                val tx = pullX - x
                val ty = state.gatherY - y
                val force = pull * exp(-(tx * tx + ty * ty) / (2f * near * near)) *
                    (1f - abs(2f * t - 1f).pow(8)) * (0.8f + 0.2f * b)
                x += tx * force
                y += ty * force
            }
            px[at] = spec.flip(x)
            py[at] = y
            depth[at] = z * 0.5f + 0.5f
            // Loose ends fade out instead of being cut off.
            val slackness = if (grip < 0.75f) 1f else (1f - grip) * 4f
            dim[at] = zones.at(px[at], y) * (1f + slackness * (tables.endFade[k] - 1f))
        }
    }

    companion object {
        internal const val TURN = 6.283f

        /** Shapes are computed right to left (or upwards); left to right mirrors them. */
        internal fun StageSpec.flip(x: Float) = if (rtl) x else screenWidth - x

        /** Whole turns per clock round, so the clock can wrap without a jump. */
        private fun beat(low: Float, range: Float, h: Float, tau: Float) = floor(low + range * h) * tau

        private fun fract(v: Float) = v - floor(v)

        internal fun smooth(v: Float): Float {
            if (v <= 0f) return 0f
            return if (v >= 1f) 1f else v * v * (3f - 2f * v)
        }

        internal fun hash(n: Float): Float {
            val v = sin(n * 127.1 + 3.7) * 43758.5453
            return (v - floor(v)).toFloat()
        }
    }
}
