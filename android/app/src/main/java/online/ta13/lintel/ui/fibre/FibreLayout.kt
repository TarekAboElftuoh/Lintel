package online.ta13.lintel.ui.fibre

/**
 * Where the stage is and what it shows, in canvas pixels. One centre axis on
 * every screen: devices in the middle of what the words leave free, and strands
 * around them on all sides.
 */
data class StageSpec(
    val left: Float,
    val top: Float,
    val width: Float,
    val height: Float,
    /** Whole canvas width: strands reach past a stage that shares it with a dock. */
    val screenWidth: Float,
    /** Top of the words, or of the speed above them. */
    val floor: Float,
    val density: Float,
    val rtl: Boolean,
    /** All bundles meet on one device. */
    val gathered: Boolean,
    /** Devices on the stage, none to three. */
    val places: Int,
)

/** Centres of the three circles. */
class FibreTargets {
    val x = FloatArray(FibreTether.PLACES)
    val y = FloatArray(FibreTether.PLACES)

    fun set(s: StageSpec) {
        // A circle and the two lines under it count as one thing.
        val least = LEAST * s.density
        val axis = s.top + maxOf((s.floor - s.top) * 0.5f - LABEL * s.density, least)
        for (slot in x.indices) {
            // An empty place waits where its device will come up, so nothing slides in.
            val places = maxOf(s.places, slot + 1)
            val off = (slot - (places - 1) / 2f) * if (s.rtl) -1f else 1f
            x[slot] = s.left + s.width / 2f + if (s.gathered) 0f else off * step(places, s.width, s.density)
            val stagger = if (slot == 1) STAGGER else -STAGGER
            y[slot] = axis + if (!s.gathered && places == FibreTether.PLACES) stagger * s.density else 0f
        }
    }

    companion object {
        private const val LABEL = 16f
        private const val LEAST = 34f
        private const val STAGGER = 18f

        /** Distance between neighbours. */
        fun step(places: Int, width: Float, density: Float): Float =
            if (places > 2) minOf(width * 0.31f, 300f * density) else minOf(width * 0.42f, 380f * density)
    }
}
