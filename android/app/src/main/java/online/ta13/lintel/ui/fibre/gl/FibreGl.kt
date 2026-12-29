package online.ta13.lintel.ui.fibre.gl

import android.content.Context
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.os.Process
import android.view.Surface
import androidx.compose.foundation.AndroidExternalSurface
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import java.util.concurrent.atomic.AtomicBoolean
import kotlinx.coroutines.awaitCancellation
import online.ta13.lintel.ui.fibre.FibreState
import online.ta13.lintel.ui.fibre.FrameSwap

/** The place of the fibres on the screen: a surface of its own, behind the window. */
@Composable
internal fun FibreSurface(gl: FibreGl, modifier: Modifier) {
    AndroidExternalSurface(modifier = modifier, isOpaque = true) {
        onSurface { surface, width, height ->
            gl.attach(surface, width, height)
            surface.onChanged { w, h -> gl.resize(w, h) }
            surface.onDestroyed { gl.detach() }
            awaitCancellation()
        }
    }
}

/**
 * Draws the latest frame of [FibreState] on a thread of its own. The main thread only hands
 * frames over and never waits. It draws when told to and has no clock, so when the
 * main thread stops, so does the GPU. [onFailed] runs on the main thread, once.
 */
internal class FibreGl(context: Context, private val onFailed: () -> Unit) {
    private val resources = context.applicationContext.resources
    private val main = Handler(Looper.getMainLooper())
    private val thread = HandlerThread("lintel-fibre", Process.THREAD_PRIORITY_DISPLAY).apply { start() }
    private val handler = Handler(thread.looper)
    private val frames = FrameSwap()
    private val queued = AtomicBoolean()

    // Main thread only.
    private var surface: Surface? = null
    private var wish = 0f

    // GPU thread only.
    private var egl: EglWindow? = null
    private var painter: FibrePainter? = null
    private var target: Surface? = null
    private var width = 0
    private var height = 0
    private var failed = false
    private val release = Runnable { free() }
    private val draw = Runnable {
        queued.set(false)
        paint()
    }

    /** Hands over a frame. False when the one before was not even begun: the GPU is behind. */
    fun show(state: FibreState): Boolean {
        frames.write(state)
        if (queued.getAndSet(true)) return false
        handler.post(draw)
        return true
    }

    /** The rate this surface wants from the display, 0 for none. */
    fun ask(fps: Float) {
        if (wish == fps) return
        wish = fps
        vote()
    }

    private fun vote() {
        val surface = surface?.takeIf { it.isValid } ?: return
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            surface.setFrameRate(wish, Surface.FRAME_RATE_COMPATIBILITY_DEFAULT, Surface.CHANGE_FRAME_RATE_ONLY_IF_SEAMLESS)
        } else if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            surface.setFrameRate(wish, Surface.FRAME_RATE_COMPATIBILITY_DEFAULT)
        }
    }

    fun attach(surface: Surface, width: Int, height: Int) {
        this.surface = surface
        vote()
        handler.post {
            handler.removeCallbacks(release)
            target = surface
            this.width = width
            this.height = height
            open()
            painter?.prepare(width, height)
            // Also when nothing moves: the surface is empty until the first frame.
            paint()
        }
    }

    fun resize(width: Int, height: Int) {
        handler.post {
            this.width = width
            this.height = height
            if (egl?.attached == true) painter?.prepare(width, height)
            paint()
        }
    }

    fun detach() {
        surface = null
        handler.post {
            target = null
            egl?.detach()
            // Coming back soon is common, and compiling the shaders takes a while.
            handler.postDelayed(release, KEEP_MS)
        }
    }

    fun close() {
        surface = null
        handler.removeCallbacksAndMessages(null)
        handler.post(release)
        thread.quitSafely()
    }

    private fun open() {
        val surface = target ?: return
        if (failed) return
        val window = egl ?: EglWindow.create().also { egl = it }
        if (window == null) return fail()
        if (!window.attach(surface)) {
            // A surface that is gone already brings a new one later.
            if (surface.isValid) fail()
            return
        }
        if (painter == null) painter = FibrePainter.create(resources) ?: return fail()
    }

    private fun paint() {
        val window = egl?.takeIf { it.attached } ?: return
        val painter = painter ?: return
        painter.draw(frames.read())
        when (window.swap()) {
            EglWindow.Swap.SHOWN -> Unit
            EglWindow.Swap.SURFACE_GONE -> window.detach()
            EglWindow.Swap.CONTEXT_LOST -> {
                free()
                open()
                this.painter?.prepare(width, height)
            }
        }
    }

    private fun fail() {
        free()
        failed = true
        main.post(onFailed)
    }

    /** What the context holds goes with it. */
    private fun free() {
        painter = null
        egl?.release()
        egl = null
    }

    private companion object {
        const val KEEP_MS = 30_000L
    }
}
