package online.ta13.lintel.ui.fibre

/**
 * Where the stage is and what it shows, in canvas pixels. The rules are the
 * approved prototype's `layout()`: on a phone strands climb to devices at the
 * top; from 600 dp they cross to a column at the far side.
 */
data class StageSpec(
    val left: Float,
    val top: Float,
    val width: Float,
    val height: Float,
    /** Whole canvas width: the wide source sits just past its edge. */
    val screenWidth: Float,
    val density: Float,
    val tall: Boolean,
    val rtl: Boolean,
    val live: Boolean,
    /** Devices on the stage, none to three. */
    val places: Int,
)

/** Where the three places are, plus the shared source of the strands. */
class FibreTargets {
    val x = FloatArray(FibreTether.PLACES)
    val y = FloatArray(FibreTether.PLACES)
    var sourceX = 0f
    var sourceY = 0f
    var spread = 0f

    fun set(s: StageSpec) {
        val dp = s.density
        for (slot in x.indices) {
            // An empty place waits where its device will come up, so nothing slides in.
            val places = maxOf(s.places, slot + 1)
            val off = slot - (places - 1) / 2f
            if (s.tall) {
                x[slot] = s.width * if (s.live) 0.5f else 0.5f - off * fan(places)
                y[slot] = s.top + NODE_LINE * dp +
                    if (!s.live && places == FibreTether.PLACES) (slot % 2) * STAGGER * dp else 0f
            } else {
                val column = (s.width * 0.2f).coerceIn(150f * dp, 232f * dp)
                x[slot] = if (s.live) column else column + s.width * COLUMN_SHIFT[slot]
                y[slot] = s.top + s.height * if (s.live) 0.4f else 0.505f + off * 0.25f
            }
            x[slot] = s.left + if (s.rtl) x[slot] else s.width - x[slot]
        }
        if (s.tall) {
            sourceX = s.left + s.width * 0.5f
            sourceY = s.top + s.height * 0.82f
            spread = s.width * 0.42f
        } else {
            sourceX = if (s.rtl) s.screenWidth * 1.04f else s.screenWidth * -0.04f
            sourceY = s.top + s.height * if (s.live) 0.4f else 0.66f
            spread = minOf(s.height * 0.5f, s.width * 0.24f)
        }
    }

    companion object {
        /** Lower edge of the circles, below the top of the stage: two lines of text fit above. */
        private const val NODE_LINE = 106f
        private const val STAGGER = 38f
        private val COLUMN_SHIFT = floatArrayOf(0f, 0.05f, 0.03f)

        /** Distance between neighbours on a phone, as a share of the width. */
        fun fan(places: Int): Float = if (places <= 2) 0.42f else 0.3f
    }
}
