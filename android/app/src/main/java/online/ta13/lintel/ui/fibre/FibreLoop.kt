package online.ta13.lintel.ui.fibre

import android.view.Choreographer
import androidx.compose.runtime.snapshots.Snapshot
import online.ta13.lintel.ui.fibre.gl.FibreGl

/**
 * Moves the fibres, one display frame after another, on the main thread. It asks the
 * display itself: a frame through Compose's clock wakes the recomposer each time, 120
 * times a second for nothing. At rest no frame is asked for until [FibreState.onWake].
 */
internal class FibreLoop(
    private val state: FibreState,
    private val screen: Screen,
    private val gl: FibreGl?,
) : Choreographer.FrameCallback {
    private val display = Choreographer.getInstance()
    private val most = if (gl != null) FramePace.MOST else FramePace.MOST_CANVAS
    private var pending = false
    private var last = 0L
    private var read = 0L
    private var stirredAt = 0L

    fun start() {
        state.load.rest()
        state.onWake = ::wake
        wake()
    }

    fun stop() {
        state.onWake = null
        display.removeFrameCallback(this)
        pending = false
        ask(0f)
    }

    private fun wake() {
        if (pending) return
        // Out of rest: the time that passed does not count.
        last = 0L
        read = 0L
        state.resume(screen.isStill())
        next()
    }

    private fun next() {
        pending = true
        display.postFrameCallback(this)
    }

    override fun doFrame(now: Long) {
        pending = false
        if (!state.isBusy && !state.isDrifting) {
            // Names may have been placed after the last step: show that too, then rest.
            gl?.show(state)
            ask(0f)
            return
        }
        next()
        if (now - read >= READ_NS) {
            read = now
            screen.read()
            state.reducedMotion = screen.isStill()
            state.load.heat(screen.heat())
            state.load.on(screen.rates)
        }
        val refreshes = FramePace.refreshesPerFrame(screen.hz, minOf(most, state.load.ceiling))
        if (last != 0L && !FramePace.due(now, last, screen.hz, refreshes)) return
        val placed = state.nodeFrame
        val moves = state.step(if (last == 0L) FIRST_STEP else (now - last) / 1_000_000_000f)
        last = now
        if (moves || state.stirred) stirredAt = now
        state.stirred = false
        // A display that need not run at 120 for 60 frames saves more than the frames do.
        val quick = now - stirredAt < CALM_NS && state.load.ceiling > 60f
        if (gl != null) ask(if (quick) FramePace.wish(screen.rates, state.load.ceiling) else screen.calmWish)
        if (gl != null) state.load.note(late = !gl.show(state), now) else state.frame = now
        // Outside Compose's own frame: tell it now, so a moving device is placed in this one.
        if (gl == null || placed != state.nodeFrame) Snapshot.sendApplyNotifications()
    }

    private fun ask(fps: Float) {
        gl?.ask(fps)
        screen.ask(fps)
    }

    private companion object {
        const val FIRST_STEP = 0.016f
        /** How often the display, the heat and the motion setting are asked again. */
        const val READ_NS = 1_000_000_000L
        /** The display slows down only after a while, or it would go up and down all the time. */
        const val CALM_NS = 2_000_000_000L
    }
}
