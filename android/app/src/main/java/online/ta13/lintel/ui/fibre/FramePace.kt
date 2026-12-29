package online.ta13.lintel.ui.fibre

import kotlin.math.ceil

/** The display's own rate up to 120 frames a second, or an even part of it: as `fibre/clock.rs`. */
internal object FramePace {
    /** 2 % room for displays that run a little fast. */
    private const val ROOM = 1.02f
    const val MOST = 120f
    /** Without a GPU surface strands are built on the main thread, which must stay free. */
    const val MOST_CANVAS = 60f

    /** The smallest whole number of refreshes that gives at most [most] frames a second. */
    fun refreshesPerFrame(hz: Float, most: Float = MOST): Int = ceil(hz / (most * ROOM)).toInt().coerceAtLeast(1)

    /** The best even rate among the display's modes: 120 rather than half of 144. */
    fun wish(modes: List<Float>): Float = modes.maxOfOrNull { it / refreshesPerFrame(it) } ?: 0f

    /**
     * The rate while strands only drift: the display's slowest from about 60 up. The
     * display itself slows down; leaving out frames at 120 comes out uneven on a CPH2585.
     */
    fun calmWish(modes: List<Float>): Float = modes.filter { it >= 59f }.minOrNull()?.coerceAtMost(wish(modes)) ?: wish(modes)

    /** Whether a display frame at [now] is one to draw, [refreshes] after [last]. Half a refresh of slack. */
    fun due(now: Long, last: Long, hz: Float, refreshes: Int): Boolean =
        now - last >= (refreshes - 0.5) * 1e9 / hz
}

/**
 * What gives way when the phone cannot keep up or gets hot: strands first, then
 * every second frame. It comes back after a calm while.
 */
internal class FibreLoad {
    private var level = 0
    private var strain = 0
    private var calmSince = 0L
    private var calm = CALM_NS
    private var climbed = false
    private var floor = 0

    private val now: Int get() = maxOf(level, floor)
    val tier: Int get() = now.coerceAtMost(TIERS - 1)
    val every: Int get() = if (now < TIERS) 1 else 2

    /** Thermal status of the system: MODERATE costs strands, SEVERE half of the frames too. */
    fun heat(status: Int) {
        floor = if (status >= SEVERE) TIERS else if (status >= MODERATE) 1 else 0
    }

    /** One frame at [time]; [late] when it was dropped or took too long. */
    fun note(late: Boolean, time: Long) {
        strain = if (late) strain + LATE else (strain - 1).coerceAtLeast(0)
        if (strain >= LIMIT) {
            strain = 0
            calmSince = 0L
            if (level < TIERS) {
                level++
                // A step back up that failed is tried again later and later.
                if (climbed) calm = (calm * 2).coerceAtMost(CALM_NS * 16)
                climbed = false
            }
            return
        }
        if (late || level == 0 || calmSince == 0L) {
            calmSince = time
        } else if (time - calmSince >= calm) {
            level--
            climbed = true
            calmSince = time
        }
    }

    /** Frames stopped on purpose. */
    fun rest() {
        strain = 0
        calmSince = 0L
    }

    private companion object {
        val TIERS = FibreState.STRAND_TIERS.size
        /** One late frame weighs as much as three good ones: 30 in a row are too many. */
        const val LATE = 3
        const val LIMIT = 90
        const val CALM_NS = 20_000_000_000L
        const val MODERATE = 2
        const val SEVERE = 3
    }
}
