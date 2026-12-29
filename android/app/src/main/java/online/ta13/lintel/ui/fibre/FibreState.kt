package online.ta13.lintel.ui.fibre

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.setValue
import kotlin.math.abs
import kotlin.math.exp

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
    val targets = FibreTargets()
    var spec: StageSpec? = null
        private set

    /** Bumped when strands change shape; light alone moves over a cached shape. */
    var shapeVersion = 0
        private set

    /** Colour of strands that no device holds. */
    val loose = EasedInk(FibreInk.LOOSE)
    /** A transfer was on screen at the last look: Idle right after it means cancelled. */
    var wasLive = false
    private var cancelLeft = 0f

    // Adaptive strand budget per bundle.
    var qualityIndex: Int = 0
        private set
    private var slowFrames: Int = 0
    private var nodesMoving = false

    /** Incremented only when waking from stillness so LaunchedEffect starts the frame loop. */
    var wakeToken by mutableIntStateOf(0)
        private set

    /** One tick per drawn frame. */
    var frame by mutableLongStateOf(0L)

    /** Changes only while a device moves, so a drift alone never lays anything out. */
    var nodeFrame by mutableIntStateOf(0)
        private set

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
        val sameStage = spec?.let { it.rtl == next.rtl && it.width == next.width } == true
        spec = next
        targets.set(next)
        if (!sameStage || reducedMotion) jumpToTargets()
        shapeVersion++
        wake()
    }

    private fun jumpToTargets() {
        targets.x.copyInto(nodeX)
        targets.y.copyInto(nodeY)
        nodeFrame++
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

    /** Red with a small gap for a moment, then whole again. */
    fun cancelled() {
        cancelLeft = CANCEL_SECS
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
        // Still true on the frame that arrives, which must be placed too.
        if (busy || nodesMoving) nodeFrame++
        nodesMoving = busy
        for (b in bundles) tether.rush[b.kind.index] = b.rush
        // All of a bundle attached: one front of light says so.
        val moving = tether.step(nodeX, nodeY, spec?.density ?: 1f, dt, reducedMotion) { bundles[it].wave = 0f }
        busy = busy || moving
        cancelLeft = (cancelLeft - dt).coerceAtLeast(0f)
        val cancelled = cancelLeft > 0f
        busy = busy || cancelled
        loose.step { now, to -> go(now, to, INK_RATE, 1f) }
        if (!reducedMotion) tau = (tau + dt * TURN / DRIFT_ROUND_SECS) % TURN
        shapeVersion++

        for (b in bundles) {
            val flowing = b.flow > 0f && !b.severed && !reducedMotion
            b.opacity = go(b.opacity, b.targetOpacity, 5f)
            val gap = if (b.severed) SEVER_GAP else if (cancelled) CANCEL_GAP else 0f
            b.severGap = go(b.severGap, gap, if (gap > 0f) SEVER_RATE else 3f)
            // Mint to red leads through grey: a break takes the short way.
            val rate = if (cancelled || b.severed) BREAK_RATE else INK_RATE
            if (cancelled) {
                b.ink.step(FibreInk.SEVERED) { now, to -> go(now, to, rate, 1f) }
            } else {
                b.ink.step { now, to -> go(now, to, rate, 1f) }
            }
            b.hot = go(b.hot, if (flowing) 0.35f + 0.65f * b.flow else 0f, 4f)
            val pace = if (flowing) b.flow else 0f
            b.pace = go(b.pace, pace, if (pace > b.pace) FibrePace.FASTER else FibrePace.SLOWER)
            b.rush = FibrePace.rush(b.pace)
            if (b.pace > 0f) {
                b.phase = (b.phase + FibrePace.velocity(b.pace) * dt) % PHASE_WRAP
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
        val STRAND_TIERS = intArrayOf(32, 22, 14)
        const val SEGMENTS = 40
        const val SEVER_GAP = 0.5f
        const val SEVER_RATE = 5f
        const val CANCEL_SECS = 1.1f
        const val CANCEL_GAP = 0.4f
        const val INK_RATE = 5f
        const val BREAK_RATE = 11f
        const val WAVE_RATE = 1.35f
        const val WAVE_END = 1.6f
        const val END_RATE = 4f
        const val PHASE_WRAP = 4096f
        private const val TURN = 6.2831855f
        /** One round of the drift clock; every cycle is a whole fraction of it. */
        private const val DRIFT_ROUND_SECS = 600f
        const val OPACITY_FREE = 1f
        const val OPACITY_UNCHOSEN = 0.3f
        const val OPACITY_SPARE = 0.3f
        const val OPACITY_STILL = 0.7f
        const val OPACITY_DONE = 0.9f
        const val STEP_DOWN_FRAMES = 30
        const val STEP_DOWN_MS = 12f
    }
}
