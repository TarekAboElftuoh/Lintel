package online.ta13.lintel.ui.fibre

import kotlin.math.abs
import online.ta13.lintel.ui.fibre.FibreWeave.Companion.smooth

/**
 * How speed looks, with the numbers of `fibre/pace.rs`. The measured speed arrives
 * in steps; bundles speed up and coast like something with weight. Slow: a few short,
 * soft packets on loose strands. Fast: long streaks on nearly every strand, pulled taut.
 */
internal object FibrePace {
    const val FASTER = 2.2f
    const val SLOWER = 3f
    private const val FLOW_BASE = 0.1f
    private const val FLOW_GAIN = 1.15f

    /** 0 up to about 5 MB/s, 1 from 120. */
    fun rush(flow: Float): Float = smooth((flow - 0.38f) / 0.62f)

    /** Strand lengths per second; continuous down to a standstill, so packets coast to rest. */
    fun velocity(flow: Float): Float = FLOW_BASE * (flow / 0.12f).coerceAtMost(1f) + FLOW_GAIN * flow * flow

    fun mix(slow: Float, fast: Float, rush: Float): Float = slow + (fast - slow) * rush
}

/** Tension of one bundle: a spring that swings past its rest once, softly. */
internal class FibreSpring(var value: Float) {
    private var speed = 0f

    /** True until it rests on [target]. */
    fun step(target: Float, dt: Float, snap: Boolean): Boolean {
        speed += ((target - value) * STIFF - speed * DAMP) * dt
        value += speed * dt
        if (!snap && (abs(target - value) >= REST || abs(speed) >= REST * 4f)) return true
        value = target
        speed = 0f
        return false
    }

    private companion object {
        const val STIFF = 22f
        const val DAMP = 5.6f
        const val REST = 0.004f
    }
}
