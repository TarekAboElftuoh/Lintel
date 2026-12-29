package online.ta13.lintel.ui.fibre

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.setValue
import kotlin.math.abs
import kotlin.math.exp
import kotlin.math.log10

/**
 * Optical fibre simulation, step for step the approved prototype's `Light`.
 * [frame] is read in placement and draw only, so nothing recomposes.
 */
class FibreState {
    val bundles: Array<BundleState> = RouteKind.entries.map { BundleState(it) }.toTypedArray()

    var receiving: Boolean = false
    var reducedMotion: Boolean = false

    /** Current places of the devices: nodes and strands both follow them, so they never part. */
    val nodeX = FloatArray(FibreTether.PLACES)
    val nodeY = FloatArray(FibreTether.PLACES)
    val tether = FibreTether()

    /** Drift clock, an angle. */
    var tau = 0f
        private set

    /** Text to dim around: the words, the speed, then each device's name. */
    val zones = FloatArray((2 + FibreTether.PLACES) * QuietZones.SIZE)
    var sourceX = 0f
        private set
    var sourceY = 0f
        private set
    val targets = FibreTargets()
    var spec: StageSpec? = null
        private set

    /** Bumped when strands change shape; light alone moves over a cached shape. */
    var shapeVersion = 0
        private set

    // Drag convergence pointer (in canvas pixels).
    private var gatherActive: Boolean = false
    private var toX = 0f
    private var toY = 0f
    var gatherX: Float = 0f
        private set
    var gatherY: Float = 0f
        private set
    var gatherStrength: Float = 0f
        private set

    // Adaptive strand budget per bundle.
    var qualityIndex: Int = 0
        private set
    private var slowFrames: Int = 0

    /** Incremented only when waking from stillness so LaunchedEffect starts the frame loop. */
    var wakeToken by mutableIntStateOf(0)
        private set

    /** One tick per drawn frame. */
    var frame by mutableLongStateOf(0L)

    val strandsPerBundle: Int
        get() = STRAND_TIERS[qualityIndex]

    /** True until a [step] finds everything at rest. */
    var isBusy: Boolean = false
        private set

    /** True while strands only drift: a few frames a second are enough. */
    val isDrifting: Boolean
        get() = !reducedMotion && spec != null && bundles.any { it.opacity > 0f }

    /** Back on screen, perhaps with another motion setting. */
    fun resume(reduced: Boolean) {
        reducedMotion = reduced
        isBusy = true
    }

    fun quiet(zone: Int, left: Float, top: Float, right: Float, bottom: Float, margin: Float) {
        val at = zone * QuietZones.SIZE
        zones[at] = left
        zones[at + 1] = top
        zones[at + 2] = right
        zones[at + 3] = bottom
        zones[at + 4] = margin
    }

    fun wake() {
        isBusy = true
        wakeToken++
    }

    /** New stage geometry or arrangement. The first one is taken as is. */
    fun place(next: StageSpec) {
        if (next == spec || next.width <= 1f || next.height <= 1f) return
        val sameStage = spec?.let { it.tall == next.tall && it.rtl == next.rtl && it.width == next.width } == true
        spec = next
        targets.set(next)
        if (!sameStage || reducedMotion) jumpToTargets()
        shapeVersion++
        wake()
    }

    private fun jumpToTargets() {
        targets.x.copyInto(nodeX)
        targets.y.copyInto(nodeY)
        sourceX = targets.sourceX
        sourceY = targets.sourceY
    }

    /** Triggers a single non-looping light wave (740 ms front, about 1.2 s with its tail). */
    fun triggerWave(only: RouteKind? = null) {
        if (reducedMotion) return
        for (b in bundles) {
            // Light runs to a device; with none there is nowhere to run.
            if ((only == null || b.kind == only) && tether.free[b.kind.index] < 1f) b.wave = 0f
        }
        wake()
    }

    fun setGather(x: Float, y: Float, active: Boolean) {
        if (active) {
            toX = x
            toY = y
            if (gatherStrength < 0.01f) {
                gatherX = x
                gatherY = y
            }
        }
        gatherActive = active && !reducedMotion
        wake()
    }

    /** Records draw duration and steps down strand count after 30 slow frames (> 12 ms). */
    fun reportDrawMs(ms: Float) {
        if (ms > STEP_DOWN_MS && qualityIndex < STRAND_TIERS.lastIndex) {
            slowFrames++
            if (slowFrames >= STEP_DOWN_FRAMES) {
                qualityIndex++
                slowFrames = 0
            }
        } else {
            slowFrames = 0
        }
    }

    /** Advances simulation by [dtSec]; returns true while another frame is needed. */
    fun step(dtSec: Float): Boolean {
        val dt = dtSec.coerceIn(0.001f, 0.05f)
        var busy = false
        fun go(now: Float, to: Float, rate: Float, eps: Float = 0.004f): Float {
            if (reducedMotion || abs(to - now) < eps) return to
            busy = true
            return now + (to - now) * (1f - exp(-rate * dt))
        }

        for (i in nodeX.indices) {
            nodeX[i] = go(nodeX[i], targets.x[i], END_RATE, 0.3f)
            nodeY[i] = go(nodeY[i], targets.y[i], END_RATE, 0.3f)
        }
        // All of a bundle attached: one front of light says so.
        val moving = tether.step(nodeX, nodeY, spec?.density ?: 1f, dt, reducedMotion) { bundles[it].wave = 0f }
        busy = busy || moving
        sourceX = go(sourceX, targets.sourceX, END_RATE, 0.3f)
        sourceY = go(sourceY, targets.sourceY, END_RATE, 0.3f)
        if (gatherActive) {
            gatherX = go(gatherX, toX, GATHER_RATE, 0.3f)
            gatherY = go(gatherY, toY, GATHER_RATE, 0.3f)
        }
        gatherStrength = go(gatherStrength, if (gatherActive) 1f else 0f, RELEASE_RATE)
        if (!reducedMotion) tau = (tau + dt * TURN / DRIFT_ROUND_SECS) % TURN
        shapeVersion++

        for (b in bundles) {
            val flowing = b.flow > 0f && !b.severed && !reducedMotion
            b.opacity = go(b.opacity, b.targetOpacity, 5f)
            b.severGap = go(b.severGap, if (b.severed) SEVER_GAP else 0f, if (b.severed) SEVER_RATE else 3f)
            b.danger = go(b.danger, if (b.severed) 1f else 0f, 7f)
            b.hot = go(b.hot, if (flowing) 0.35f + 0.65f * b.flow else 0f, 4f)
            if (flowing) {
                b.phase = (b.phase + (FLOW_BASE + FLOW_GAIN * b.flow) * dt) % PHASE_WRAP
                busy = true
            }
            if (reducedMotion || b.severed) {
                b.wave = -1f
            } else if (b.wave >= 0f) {
                b.wave += dt * WAVE_RATE
                if (b.wave > WAVE_END) b.wave = -1f
                busy = true
            }
        }
        isBusy = busy
        return busy
    }

    companion object {
        const val BUNDLES = 4
        val STRAND_TIERS = intArrayOf(48, 28, 14)
        const val SEGMENTS = 64
        const val FLOW_BASE = 0.18f
        const val FLOW_GAIN = 0.75f
        const val FLOW_MIN = 0.12f
        const val ACK_SILENCE_MS = 500L
        const val ACK_SILENCE_BT_MS = 2000L
        const val SEVER_GAP = 0.8f
        const val SEVER_RATE = 5f
        const val WAVE_RATE = 1.35f
        const val WAVE_END = 1.6f
        const val END_RATE = 6f
        const val GATHER_RATE = 14f
        const val RELEASE_RATE = 8f
        const val PHASE_WRAP = 4096f
        private const val TURN = 6.2831855f
        /** One round of the drift clock; every cycle is a whole fraction of it. */
        private const val DRIFT_ROUND_SECS = 600f
        const val OPACITY_FREE = 0.62f
        const val OPACITY_UNCHOSEN = 0.24f
        const val OPACITY_SPARE = 0.16f
        const val OPACITY_STILL = 0.50f
        const val OPACITY_DONE = 0.85f
        const val STEP_DOWN_FRAMES = 30
        const val STEP_DOWN_MS = 12f

        /** Exact blueprint §1.3 throughput-to-flow curve. */
        fun flowFromMbps(mbps: Double, sinceAckMs: Long, isBluetooth: Boolean): Float {
            val silence = if (isBluetooth) ACK_SILENCE_BT_MS else ACK_SILENCE_MS
            if (sinceAckMs > silence || mbps <= 0.0) return 0f
            val norm = (log10(1.0 + mbps) / log10(121.0)).toFloat()
            return norm.coerceIn(FLOW_MIN, 1f)
        }
    }
}
