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
import kotlin.math.sqrt

/**
 * The prototype's fibre shader on the CPU: strands that wind around their
 * bundle, then light running along them. Shapes are cached and only rebuilt
 * when something moves; per frame each segment just gets a brightness level.
 * Nothing is allocated per frame, and nothing here touches Android.
 */
class FibreGeometry {
    private val points = FibreState.SEGMENTS + 1
    private val capacity = FibreState.BUNDLES * FibreState.STRAND_TIERS[0] * points
    private val px = FloatArray(capacity)
    private val py = FloatArray(capacity)
    /** Brightness that depends on shape only: strand depth, and dimming around the words. */
    private val depth = FloatArray(capacity)
    private val calm = FloatArray(capacity)
    private val key = ByteArray(capacity)
    private val level = IntArray(GROUPS * LEVELS)

    /** `x0 y0 x1 y1` runs sorted by [group] and level, for `drawLines`. */
    val lines = FloatArray(capacity * 4)
    /** First float of each run; the next entry ends it. */
    val runs = IntArray(GROUPS * LEVELS + 1)

    private var builtShape = -1
    private var builtStrands = 0
    private var builtCalm = FloatArray(4)

    fun update(state: FibreState, calmRect: FloatArray) {
        val spec = state.spec ?: return
        val strands = state.strandsPerBundle
        if (builtShape != state.shapeVersion || builtStrands != strands || !builtCalm.contentEquals(calmRect)) {
            builtShape = state.shapeVersion
            builtStrands = strands
            calmRect.copyInto(builtCalm)
            build(state, spec, strands)
        }
        shade(state, strands)
    }

    private fun build(state: FibreState, spec: StageSpec, strands: Int) {
        // Computed right to left (or upwards); left-to-right mirrors the result.
        val mirror = !spec.rtl
        fun flip(x: Float) = if (mirror) spec.screenWidth - x else x
        val sx = flip(state.sourceX)
        val sy = state.sourceY
        val ax = if (spec.tall) 0f else -1f
        val ay = if (spec.tall) -1f else 0f
        val spread = state.targets.spread
        val pullX = flip(state.gatherX)
        val pull = state.gatherStrength
        val radius = min((150f + 130f * pull) * spec.density, spread * 0.8f)
        val margin = FibreState.CALM_MARGIN * spec.density

        for (g in 0 until FibreState.BUNDLES) {
            val ex = flip(state.endX[g])
            val ey = state.endY[g]
            val reach = abs((ex - sx) * ax + (ey - sy) * ay)
            val p1x = sx + ax * reach * 0.52f
            val p1y = sy + ay * reach * 0.52f
            val p2x = ex - ax * reach * 0.46f
            val p2y = ey - ay * reach * 0.46f
            for (s in 0 until strands) {
                val id = g * 64f + s
                val a = hash(id)
                val b = hash(id + 71f)
                for (k in 0 until points) {
                    val t = k / (points - 1f)
                    val u = 1f - t
                    var x = u * u * u * sx + 3f * u * u * t * p1x + 3f * u * t * t * p2x + t * t * t * ex
                    var y = u * u * u * sy + 3f * u * u * t * p1y + 3f * u * t * t * p2y + t * t * t * ey
                    val dx = u * u * (p1x - sx) + 2f * u * t * (p2x - p1x) + t * t * (ex - p2x)
                    val dy = u * u * (p1y - sy) + 2f * u * t * (p2y - p1y) + t * t * (ey - p2y)
                    val len = max(hypot(dx, dy), 1e-4f)
                    val turn = a * 6.283f + t * (2.2f + b * 2.6f) + REST_TWIST + g * 1.571f
                    val envelope = 0.012f + u.pow(1.35f) * 0.95f +
                        0.42f * max(sin(PI.toFloat() * t), 0f).pow(1.6f)
                    val r = spread * envelope * (0.12f + 0.88f * sqrt(b))
                    val z = sin(turn)
                    x += -dy / len * r * cos(turn) + ax * z * r * 0.18f
                    y += dx / len * r * cos(turn) + ay * z * r * 0.18f
                    if (pull > 0.005f) {
                        val tx = pullX - x
                        val ty = state.gatherY - y
                        val force = pull * exp(-(tx * tx + ty * ty) / (2f * radius * radius)) *
                            (1f - abs(2f * t - 1f).pow(8)) * (0.8f + 0.2f * b)
                        x += tx * force
                        y += ty * force
                    }
                    val at = (g * strands + s) * points + k
                    px[at] = flip(x)
                    py[at] = y
                    depth[at] = z * 0.5f + 0.5f
                    calm[at] = dimming(px[at], y, margin)
                }
            }
        }
    }

    private fun shade(state: FibreState, strands: Int) {
        level.fill(0)
        // Fewer strands than the prototype's 64, each a little brighter.
        val gain = (64f / strands).pow(0.4f)
        for (g in 0 until FibreState.BUNDLES) {
            val b = state.bundles[g]
            for (s in 0 until strands) {
                val id = g * 64f + s
                val h = hash(id + 313f)
                val phase = b.phase * (0.55f + hash(id + 71f) * 0.9f) + hash(id) * 9f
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

    /** 5% behind the words, back to full over the margin. */
    private fun dimming(x: Float, y: Float, margin: Float): Float {
        val dx = max(max(builtCalm[0] - x, x - builtCalm[2]), 0f)
        val dy = max(max(builtCalm[1] - y, y - builtCalm[3]), 0f)
        val k = min(hypot(dx, dy) / margin, 1f)
        return FibreState.CALM_OPACITY + (1f - FibreState.CALM_OPACITY) * k * k * (3f - 2f * k)
    }

    private fun hash(n: Float): Float {
        val v = sin(n * 127.1 + 3.7) * 43758.5453
        return (v - floor(v)).toFloat()
    }

    companion object {
        const val LEVELS = 10
        /** Four bundles, then the white-hot packets of all of them. */
        const val GROUPS = FibreState.BUNDLES + 1
        const val WHITE = FibreState.BUNDLES
        private const val NONE: Byte = -1
        private const val REST_TWIST = 0.4f

        /** Middle brightness of a level. */
        fun alphaOf(level: Int): Float = ((level + 0.5f) / LEVELS).pow(2)
    }
}
