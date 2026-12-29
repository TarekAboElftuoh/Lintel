package online.ta13.lintel.ui.fibre

import kotlin.math.log10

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
    /** Measured speed, 0..1. What is drawn eases towards it as [pace]. */
    var flow: Float = 0f
    var pace: Float = 0f
    /** How much of a rush [pace] is: slow and fast transfers look different, not only quicker. */
    var rush: Float = 0f
    /** How white-hot the packets run; follows [flow]. */
    var hot: Float = 0f
    var phase: Float = 0.2f + kind.index * 0.5f
    var severed: Boolean = false
    var severGap: Float = 0f
    /** Colour of the part that a device holds. */
    val ink = EasedInk(FibreInk.LINKED)
    /** Light front along the strand, negative while there is none. */
    var wave: Float = -1f

    companion object {
        private const val FLOW_MIN = 0.12f
        private const val ACK_SILENCE_MS = 500L
        private const val ACK_SILENCE_BT_MS = 2000L

        /** Exact blueprint §1.3 throughput-to-flow curve. */
        fun flowFromMbps(mbps: Double, sinceAckMs: Long, isBluetooth: Boolean): Float {
            val silence = if (isBluetooth) ACK_SILENCE_BT_MS else ACK_SILENCE_MS
            if (sinceAckMs > silence || mbps <= 0.0) return 0f
            val norm = (log10(1.0 + mbps) / log10(121.0)).toFloat()
            return norm.coerceIn(FLOW_MIN, 1f)
        }
    }
}
