package online.ta13.lintel.ui.fibre

/**
 * One frame of [FibreState] for the GPU thread: copied on the main thread, never
 * changed after. Names of the arrays are those of the shader's uniforms.
 */
internal class FibreInput(state: FibreState) {
    val strands = state.strandsPerBundle
    val width: Float
    val density: Float
    val stage: FloatArray
    /** Shapes are computed right to left; left to right mirrors the picture. */
    val flip: Float
    val ends: FloatArray
    val tau = state.tau
    val rev = if (state.receiving) 1f else 0f
    val phase = each(state) { it.phase }
    val cut = each(state) { it.severGap }
    val lit = each(state) { it.opacity }
    val hot = each(state) { it.hot }
    val wave = each(state) { it.wave }
    val rush = each(state) { it.rush }
    val slack = FloatArray(FibreState.BUNDLES) { state.tether.slackOf(it) }
    val free = state.tether.free.copyOf()
    val leave = state.tether.leave.copyOf()
    val ink = FloatArray(FibreState.BUNDLES * 3) { state.bundles[it / 3].ink.part(it % 3) }
    val loose = FloatArray(3) { state.loose.part(it) }
    /** Edges of each text on the stage, and how far around it strands dim. */
    val zones: FloatArray
    val margins: FloatArray

    init {
        val spec = state.spec
        width = spec?.screenWidth ?: 0f
        density = spec?.density ?: 1f
        stage = floatArrayOf(spec?.top ?: 0f, (spec?.top ?: 0f) + (spec?.height ?: 0f))
        val rtl = spec?.rtl != false
        flip = if (rtl) 1f else -1f
        ends = FloatArray(FibreState.BUNDLES * 2) {
            val x = state.tether.endX[it / 2]
            if (it % 2 == 1) state.tether.endY[it / 2] else if (rtl) x else width - x
        }
        val count = state.zones.size / QuietZones.SIZE
        zones = FloatArray(count * 4) { state.zones[it / 4 * QuietZones.SIZE + it % 4] }
        margins = FloatArray(count) { state.zones[it * QuietZones.SIZE + 4] }
    }

    /** Nothing has a place yet: only the background is drawn. */
    val empty: Boolean get() = width <= 1f

    private inline fun each(state: FibreState, f: (BundleState) -> Float) =
        FloatArray(FibreState.BUNDLES) { f(state.bundles[it]) }
}
