package online.ta13.lintel.service

import android.accessibilityservice.AccessibilityService
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.graphics.PixelFormat
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.view.View
import android.view.WindowManager
import android.view.WindowManager.LayoutParams
import android.view.accessibility.AccessibilityEvent
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import online.ta13.lintel.bridge.EngineController

/**
 * What is copied in any app goes to the PC by itself, for whoever turns this on in the
 * system settings. Android tells nobody in the background of a copy and lets nobody there
 * read it, but it shows a card for each one (Android 13 on), and a "Copy" button can be
 * heard: [CopySigns]. At that, one unseen pixel takes the focus for a moment, the clipboard
 * is read, and the pixel is gone. What is on the screen cannot be read: the service does
 * not ask for it. Names of tapped buttons are compared, and never kept.
 */
class CopyWatch : AccessibilityService() {
    private val main = Handler(Looper.getMainLooper())
    private val giveUp = Runnable(::leave)
    /** A tap comes before the copy it causes, and the card, if there is one, soon after it. */
    private val late = Runnable(::look)
    private var pixel: View? = null

    /** The system starts this again after a restart or a crash, and Lintel with it. */
    override fun onServiceConnected() {
        on = true
        EngineController.get(this).activated()
    }

    override fun onUnbind(intent: Intent?): Boolean {
        on = false
        main.removeCallbacks(late)
        leave()
        return super.onUnbind(intent)
    }

    override fun onInterrupt() = Unit

    override fun onAccessibilityEvent(event: AccessibilityEvent?) {
        val tapped = event?.eventType == AccessibilityEvent.TYPE_VIEW_CLICKED
        val labels = if (tapped && event != null) event.text.map(CharSequence::toString) + event.contentDescription?.toString().orEmpty() else emptyList()
        val ours = listOf(getString(android.R.string.copy), getString(android.R.string.cut))
        val sign = CopySigns.of(event?.packageName?.toString(), tapped, labels, ours) ?: return
        main.removeCallbacks(late)
        if (sign == CopySign.BUTTON) main.postDelayed(late, TAP_MS) else look()
    }

    private fun look() {
        val engine = EngineController.get(this)
        if (pixel != null || !engine.clipboard.misses) return
        val view = object : View(this) {
            override fun onWindowFocusChanged(hasWindowFocus: Boolean) {
                super.onWindowFocusChanged(hasWindowFocus)
                if (!hasWindowFocus) return
                if (engine.clipboard.offer(justCopied = true)) main.post(giveUp) else main.postDelayed({ engine.clipboard.offer(justCopied = true); leave() }, AGAIN_MS)
            }
        }
        // The keyboard stays as it is: this window never talks to it.
        val flags = LayoutParams.FLAG_NOT_TOUCH_MODAL or LayoutParams.FLAG_NOT_TOUCHABLE or LayoutParams.FLAG_ALT_FOCUSABLE_IM
        val place = LayoutParams(1, 1, LayoutParams.TYPE_ACCESSIBILITY_OVERLAY, flags, PixelFormat.TRANSLUCENT)
        try {
            getSystemService(WindowManager::class.java).addView(view, place)
            pixel = view
            main.postDelayed(giveUp, GIVE_UP_MS)
        } catch (_: RuntimeException) {
            // The service is on its way out.
        }
    }

    private fun leave() {
        main.removeCallbacks(giveUp)
        val view = pixel ?: return
        pixel = null
        try {
            getSystemService(WindowManager::class.java).removeViewImmediate(view)
        } catch (_: RuntimeException) {
            // Gone already.
        }
    }

    companion object {
        const val supported = true
        /** Whether the user has turned it on. Main thread. */
        var on by mutableStateOf(false)
            private set
        private const val GIVE_UP_MS = 600L
        private const val TAP_MS = 350L
        private const val AGAIN_MS = 120L

        /** As the system has it: true also while the service is only starting. */
        fun isAllowed(context: Context): Boolean {
            val name = ComponentName(context, CopyWatch::class.java)
            return Settings.Secure.getString(context.contentResolver, Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES)
                .orEmpty().split(':').any { ComponentName.unflattenFromString(it) == name }
        }
    }
}
