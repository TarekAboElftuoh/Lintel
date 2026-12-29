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
    /** Places in use: up to three devices and "new device". */
    val places: Int,
)

/** End points of the four bundles plus their shared source. */
class FibreTargets {
    val x = FloatArray(FibreState.BUNDLES)
    val y = FloatArray(FibreState.BUNDLES)
    var sourceX = 0f
    var sourceY = 0f
    var spread = 0f

    fun set(s: StageSpec) {
        val dp = s.density
        for (i in x.indices) {
            // A bundle with no device of its own runs to "new device".
            val slot = i.coerceAtMost(s.places - 1)
            if (s.tall) {
                val centre = (s.places - 1) / 2f
                val fan = if (s.places == 4) 0.86f - slot * 0.24f else 0.5f + (centre - slot) * 0.24f
                x[i] = if (s.live) s.width * 0.5f + (i - 1.5f) * 3f * dp else s.width * fan
                y[i] = s.top + NODE_LINE * dp + if (s.live) 0f else (slot % 2) * 38f * dp
            } else {
                val column = (s.width * 0.2f).coerceIn(150f * dp, 232f * dp)
                x[i] = if (s.live) column else column + s.width * COLUMN_SHIFT[slot]
                y[i] = if (s.live) {
                    s.top + s.height * 0.4f + (i - 1.5f) * 3f * dp
                } else {
                    s.top + s.height * (0.505f + (slot - (s.places - 1) / 2f) * 0.25f)
                }
            }
            x[i] = s.left + if (s.rtl) x[i] else s.width - x[i]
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

    private companion object {
        /** Lower edge of the circles, below the top of the stage. */
        const val NODE_LINE = 84f
        val COLUMN_SHIFT = floatArrayOf(0f, 0.05f, 0.03f, -0.02f)
    }
}
