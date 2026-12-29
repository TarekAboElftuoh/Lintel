package online.ta13.lintel.ui.fibre

/** Four transport bundles in protocol order (blueprint §1.3). */
enum class RouteKind(val index: Int) {
    WIFI(0),
    USB(1),
    DIRECT(2),
    BLUETOOTH(3),
}

/** Per-bundle live draw state; mutated off-composition and read only in Canvas draw. */
class BundleState(val kind: RouteKind) {
    var targetOpacity: Float = 0f
    var opacity: Float = 0f
    var flow: Float = 0f
    /** How white-hot the packets run; follows [flow]. */
    var hot: Float = 0f
    var phase: Float = 0.2f + kind.index * 0.5f
    var severed: Boolean = false
    var severGap: Float = 0f
    var danger: Float = 0f
    /** Light front along the strand, negative while there is none. */
    var wave: Float = -1f
}
