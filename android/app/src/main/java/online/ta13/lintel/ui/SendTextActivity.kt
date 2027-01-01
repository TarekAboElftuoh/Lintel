package online.ta13.lintel.ui

import android.app.Activity
import android.content.Intent
import android.os.Bundle
import android.widget.Toast
import online.ta13.lintel.MainActivity
import online.ta13.lintel.R
import online.ta13.lintel.bridge.EngineController

/**
 * "Send to PC" in the menu over selected text, in any app. The app hands the text over
 * itself, so this works where Android keeps the clipboard from us. Never shown.
 */
class SendTextActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val text = intent?.takeIf { it.action == Intent.ACTION_PROCESS_TEXT }?.let {
            try {
                it.getCharSequenceExtra(Intent.EXTRA_PROCESS_TEXT)
            } catch (_: RuntimeException) {
                // Malformed or hostile extras.
                null
            }
        }
        val engine = EngineController.get(this)
        if (text != null && engine.clipboard.send(text)) {
            val said = if (engine.links.isNotEmpty()) R.string.clip_sent else R.string.clip_waits
            Toast.makeText(this, said, Toast.LENGTH_SHORT).show()
        } else {
            // Without consent or a paired device, Lintel opens and shows which of the two is missing.
            startActivity(Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        }
        finish()
    }
}
