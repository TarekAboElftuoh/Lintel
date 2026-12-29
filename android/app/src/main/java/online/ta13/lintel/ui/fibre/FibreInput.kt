package online.ta13.lintel.ui.fibre

import java.util.concurrent.atomic.AtomicReference
import kotlin.math.pow

/** One frame of [FibreState] for the GPU thread, in the layout of `fibre_vertex.glsl`. */
internal class FibreInput {
    /** The shader's `U`. */
    val data = FloatArray(VECTORS * 4)
    var strands = 0
        private set
    /** Written since the GPU thread last looked. */
    @Volatile var fresh = false

    fun fill(state: FibreState) {
        val spec = state.spec
        strands = if (spec == null) 0 else state.strandsPerBundle
        if (spec == null) return
        put(0, spec.top, spec.top + spec.height, spec.density, state.tau)
        // Shapes are computed right to left; left to right mirrors the picture.
        val flip = if (spec.rtl) 1f else -1f
        // Fewer strands than the prototype's 64, each a little brighter.
        put(1, if (state.receiving) 1f else 0f, flip, (64f / strands).pow(0.4f), strands.toFloat())
        val tether = state.tether
        for (g in 0 until FibreState.BUNDLES) {
            val b = state.bundles[g]
            data[8 + g] = b.phase
            data[12 + g] = b.severGap
            data[16 + g] = b.opacity
            data[20 + g] = b.hot
            data[24 + g] = b.wave
            data[28 + g] = tether.free[g]
            data[32 + g] = b.rush
            data[36 + g] = tether.slackOf(g)
            data[40 + g] = tether.leave[g]
            val x = tether.endX[g]
            put(11 + g, if (spec.rtl) x else spec.screenWidth - x, tether.endY[g], 0f, 0f)
            put(15 + g, b.ink.part(0), b.ink.part(1), b.ink.part(2), 0f)
        }
        put(19, state.loose.part(0), state.loose.part(1), state.loose.part(2), 0f)
        // Edges of each text on the stage, then how far around it strands dim.
        val zones = state.zones
        for (i in 0 until ZONES) {
            val at = i * QuietZones.SIZE
            put(20 + i, zones[at], zones[at + 1], zones[at + 2], zones[at + 3])
            data[25 * 4 + i] = zones[at + 4]
        }
    }

    private fun put(vector: Int, x: Float, y: Float, z: Float, w: Float) {
        val at = vector * 4
        data[at] = x
        data[at + 1] = y
        data[at + 2] = z
        data[at + 3] = w
    }

    companion object {
        const val VECTORS = 28
        private const val ZONES = 2 + FibreTether.PLACES
    }
}

/**
 * Hands frames from the main thread to the GPU thread: three buffers that change
 * hands, so neither waits for the other and nothing is allocated for a frame.
 */
internal class FrameSwap {
    private var back = FibreInput()
    private var front = FibreInput()
    private val middle = AtomicReference(FibreInput())

    /** Main thread. */
    fun write(state: FibreState) {
        back.fill(state)
        back.fresh = true
        back = middle.getAndSet(back)
    }

    /** GPU thread: the latest frame, the same one again when there is no newer. */
    fun read(): FibreInput {
        if (middle.get().fresh) {
            front.fresh = false
            front = middle.getAndSet(front)
        }
        return front
    }
}
