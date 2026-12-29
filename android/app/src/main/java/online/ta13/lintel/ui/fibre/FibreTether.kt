package online.ta13.lintel.ui.fibre

import kotlin.math.abs
import kotlin.math.exp

/**
 * Which device holds each bundle, and how a bundle gets there: caught from the
 * drift, handed from one device to another, or let go again. The same rules and
 * times as `fibre/tether.rs` on Windows.
 */
class FibreTether {
    /** 1 adrift, 0 attached. */
    val free = FloatArray(FibreState.BUNDLES) { 1f }
    /** 1 while a bundle is let go: its tip leaves first. */
    val leave = FloatArray(FibreState.BUNDLES)
    val endX = FloatArray(FibreState.BUNDLES)
    val endY = FloatArray(FibreState.BUNDLES)

    /** Places with a connected device; only a connection holds fibres. */
    val tied = BooleanArray(PLACES)
    /** In a transfer all bundles meet on its device. */
    var together = false

    /** How loosely each bundle hangs: 1 at rest. Its [rush] pulls it taut from [rest]. */
    private val slack = Array(FibreState.BUNDLES) { FibreSpring(1f) }
    val rest = FloatArray(FibreState.BUNDLES) { 1f }
    val rush = FloatArray(FibreState.BUNDLES)

    fun slackOf(bundle: Int): Float = slack[bundle].value

    private val holder = IntArray(FibreState.BUNDLES) { NOBODY }
    private val awayX = FloatArray(FibreState.BUNDLES)
    private val awayY = FloatArray(FibreState.BUNDLES)

    /** One device gets all four bundles, more devices take turns, none leaves them adrift. */
    fun holderOf(bundle: Int): Int {
        if (together) return 0
        val count = tied.count { it }
        if (count == 0) return NOBODY
        var left = bundle % count
        for (slot in tied.indices) if (tied[slot] && left-- == 0) return slot
        return NOBODY
    }

    /** True while a bundle is on its way. [caught] runs once a bundle is fully attached. */
    fun step(
        nodeX: FloatArray,
        nodeY: FloatArray,
        density: Float,
        dt: Float,
        snap: Boolean,
        caught: (Int) -> Unit,
    ): Boolean {
        var busy = false
        fun go(now: Float, to: Float, rate: Float, eps: Float): Float {
            if (snap || abs(to - now) < eps) return to
            busy = true
            return now + (to - now) * (1f - exp(-rate * dt))
        }
        for (i in free.indices) {
            val slot = holderOf(i)
            if (slot != NOBODY) {
                val x = nodeX[slot]
                val y = nodeY[slot]
                if (slot != holder[i]) {
                    // From where it ends now, unless it is adrift anyway.
                    val adrift = snap || free[i] >= 1f
                    awayX[i] = if (adrift) 0f else endX[i] - x
                    awayY[i] = if (adrift) 0f else endY[i] - y
                }
                // In a transfer they stay a hair apart.
                val gap = if (together) (i - 1.5f) * PEER_GAP * density else 0f
                awayX[i] = go(awayX[i], gap, HAND_OVER_RATE, 0.3f)
                awayY[i] = go(awayY[i], 0f, HAND_OVER_RATE, 0.3f)
                endX[i] = x + awayX[i]
                endY[i] = y + awayY[i]
            }
            holder[i] = slot

            val target = if (slot == NOBODY) 1f else 0f
            // At rest the order makes no difference; midway it turns smoothly.
            val resting = snap || free[i] == 0f || free[i] == 1f
            leave[i] = if (resting) target else leave[i] + (target - leave[i]) * (1f - exp(-HAND_OVER_RATE * dt))
            if (snap) {
                free[i] = target
            } else if (free[i] != target) {
                val move = if (slot == NOBODY) dt / RELEASE_SECS else -dt / CATCH_SECS
                free[i] = (free[i] + move).coerceIn(0f, 1f)
                busy = true
                if (free[i] == 0f) caught(i)
            }
        }
        for (i in slack.indices) if (slack[i].step(rest[i] - TAUT * rush[i], dt, snap)) busy = true
        return busy
    }

    companion object {
        /** Devices the stage can show at once. */
        const val PLACES = 3
        const val NOBODY = -1
        /** Each strand takes about a second of it. */
        const val CATCH_SECS = 2.8f
        const val RELEASE_SECS = 2.6f
        private const val HAND_OVER_RATE = 2.6f
        private const val TAUT = 0.29f
        private const val PEER_GAP = 3f
    }
}
