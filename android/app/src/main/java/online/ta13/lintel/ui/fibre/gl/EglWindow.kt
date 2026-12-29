package online.ta13.lintel.ui.fibre.gl

import android.opengl.EGL14
import android.opengl.EGLConfig
import android.opengl.EGLContext
import android.opengl.EGLDisplay
import android.opengl.EGLSurface
import android.view.Surface

/** An OpenGL ES 3 context and the one surface it draws on. One thread only. */
internal class EglWindow private constructor(
    private val display: EGLDisplay,
    private val config: EGLConfig,
    private val context: EGLContext,
) {
    private var window: EGLSurface = EGL14.EGL_NO_SURFACE

    val attached: Boolean get() = window != EGL14.EGL_NO_SURFACE

    fun attach(surface: Surface): Boolean {
        detach()
        // The surface can go at any time: that is no fault of the GPU.
        window = try {
            EGL14.eglCreateWindowSurface(display, config, surface, intArrayOf(EGL14.EGL_NONE), 0)
        } catch (_: IllegalArgumentException) {
            EGL14.EGL_NO_SURFACE
        } ?: EGL14.EGL_NO_SURFACE
        if (attached && EGL14.eglMakeCurrent(display, window, window, context)) return true
        detach()
        return false
    }

    /** The context and what is in it stay. */
    fun detach() {
        EGL14.eglMakeCurrent(display, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_CONTEXT)
        if (attached) EGL14.eglDestroySurface(display, window)
        window = EGL14.EGL_NO_SURFACE
    }

    enum class Swap { SHOWN, SURFACE_GONE, CONTEXT_LOST }

    fun swap(): Swap = when {
        EGL14.eglSwapBuffers(display, window) -> Swap.SHOWN
        EGL14.eglGetError() == EGL14.EGL_CONTEXT_LOST -> Swap.CONTEXT_LOST
        else -> Swap.SURFACE_GONE
    }

    /** Not `eglTerminate`: the rest of the app draws on the same display. */
    fun release() {
        detach()
        EGL14.eglDestroyContext(display, context)
        EGL14.eglReleaseThread()
    }

    companion object {
        private const val ES3_BIT = 0x40

        fun create(): EglWindow? {
            val display = EGL14.eglGetDisplay(EGL14.EGL_DEFAULT_DISPLAY)
            val version = IntArray(2)
            if (display == EGL14.EGL_NO_DISPLAY || !EGL14.eglInitialize(display, version, 0, version, 1)) return null
            val wanted = intArrayOf(
                EGL14.EGL_RENDERABLE_TYPE, ES3_BIT,
                EGL14.EGL_SURFACE_TYPE, EGL14.EGL_WINDOW_BIT,
                EGL14.EGL_RED_SIZE, 8, EGL14.EGL_GREEN_SIZE, 8, EGL14.EGL_BLUE_SIZE, 8,
                EGL14.EGL_NONE,
            )
            val configs = arrayOfNulls<EGLConfig>(1)
            val found = IntArray(1)
            if (!EGL14.eglChooseConfig(display, wanted, 0, configs, 0, 1, found, 0)) return null
            val config = configs[0]?.takeIf { found[0] > 0 } ?: return null
            val es3 = intArrayOf(EGL14.EGL_CONTEXT_CLIENT_VERSION, 3, EGL14.EGL_NONE)
            val context = EGL14.eglCreateContext(display, config, EGL14.EGL_NO_CONTEXT, es3, 0)
            if (context == null || context == EGL14.EGL_NO_CONTEXT) return null
            return EglWindow(display, config, context)
        }
    }
}
