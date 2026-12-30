package online.ta13.lintel.ui.fibre

import kotlin.math.ceil

/**
 * `fps = refresh / n`, the smallest whole n under a ceiling of 120, 90, 60 or 30 that load
 * and heat choose: as `fibre/clock.rs`.
 */
internal object FramePace {
    /** 2 % room for displays that run a little fast. */
    private const val ROOM = 1.02f
    const val MOST = 120f
    /** Without a GPU surface strands are built on the main thread, which must stay free. */
    const val MOST_CANVAS = 60f

    /** The smallest whole number of refreshes that gives at most [most] frames a second. */
    fun refreshesPerFrame(hz: Float, most: Float = MOST): Int = ceil(hz / (most * ROOM)).toInt().coerceAtLeast(1)

    /** The ceilings that make a difference on a display with [modes]: at 60 Hz only 120, which is 60 there, and 30. */
    fun ceilings(modes: List<Float>): List<Float> = CEILINGS.distinctBy { wish(modes, it) }

    private val CEILINGS = listOf(MOST, 90f, 60f, 30f)

    /**
     * The best even rate among the display's modes under [most]: 120 rather than half of 144,
     * and a real 90 from a display that has it, which no part of 120 is.
     */
    fun wish(modes: List<Float>, most: Float = MOST): Float = modes.maxOfOrNull { it / refreshesPerFrame(it, most) } ?: 0f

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
 * What gives way when the phone cannot keep up or gets hot: strands first, then frames,
 * from the display's own rate down to 30 a second. It comes back after a calm while.
 */
internal class FibreLoad {
    /** A phone that calls itself weak never goes above 60. */
    var weak = false
    private var level = 0
    private var strain = 0
    private var calmSince = 0L
    private var calm = CALM_NS
    private var climbed = false
    private var hot = 0
    private var modes = emptyList<Float>()
    private var rates = listOf(FramePace.MOST)

    val tier: Int get() = maxOf(level, if (hot >= SEVERE) TIERS - 1 else if (hot >= MODERATE) 1 else 0).coerceAtMost(TIERS - 1)

    /** Most frames a second now. */
    val ceiling: Float
        get() {
            val load = rates[(level - (TIERS - 1)).coerceIn(0, rates.size - 1)]
            val cool = if (hot >= SEVERE) 30f else if (hot >= MODERATE || weak) 60f else FramePace.MOST
            return minOf(load, cool)
        }

    /** The rates the display can run at, not the one of now: that changes with what it shows. */
    fun on(display: List<Float>) {
        if (display == modes) return
        modes = display
        rates = FramePace.ceilings(display)
        level = level.coerceAtMost(lowest)
    }

    private val lowest: Int get() = TIERS - 1 + rates.size - 1

    /** Thermal status of the system: MODERATE caps the rate at 60, SEVERE at 30. */
    fun heat(status: Int) {
        hot = status
    }

    /** One frame at [time]; [late] when it was dropped or took too long. */
    fun note(late: Boolean, time: Long) {
        strain = if (late) strain + LATE else (strain - 1).coerceAtLeast(0)
        if (strain >= LIMIT) {
            strain = 0
            calmSince = 0L
            if (level < lowest) {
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
