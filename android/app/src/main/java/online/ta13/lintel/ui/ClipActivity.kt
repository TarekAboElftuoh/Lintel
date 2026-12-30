package online.ta13.lintel.ui

import android.app.Activity
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import online.ta13.lintel.bridge.EngineController

/**
 * "Send copied text" of the notification. Android lets an app read the clipboard only
 * while it has the focus, so this takes it for a moment, unseen, and is gone.
 */
class ClipActivity : Activity() {
    private val main = Handler(Looper.getMainLooper())

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Should the focus never come.
        main.postDelayed(::finish, GIVE_UP_MS)
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (!hasFocus || isFinishing) return
        val clipboard = EngineController.get(this).clipboard
        clipboard.focus(true)
        clipboard.focus(false)
        finish()
    }

    override fun onDestroy() {
        main.removeCallbacksAndMessages(null)
        super.onDestroy()
    }

    private companion object {
        const val GIVE_UP_MS = 1_500L
    }
}
