package online.ta13.lintel.ui

import android.app.Activity
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import online.ta13.lintel.bridge.EngineController

/**
 * "Send copied text" in Quick Settings. Android lets an app read the clipboard only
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
        EngineController.get(this).clipboard.focus(true)
        // Stays for the second look, should the first have come too early.
        main.postDelayed(::finish, LOOK_MS)
    }

    override fun onPause() {
        EngineController.get(this).clipboard.focus(false)
        super.onPause()
    }

    override fun onDestroy() {
        main.removeCallbacksAndMessages(null)
        super.onDestroy()
    }

    private companion object {
        const val GIVE_UP_MS = 1_500L
        const val LOOK_MS = 350L
    }
}
