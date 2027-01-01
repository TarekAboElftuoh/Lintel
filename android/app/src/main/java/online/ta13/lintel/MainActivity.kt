package online.ta13.lintel

import android.content.Intent
import android.graphics.Color
import android.net.Uri
import android.os.Bundle
import android.provider.OpenableColumns
import android.view.MotionEvent
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import online.ta13.lintel.bridge.EngineController
import online.ta13.lintel.bridge.linkOpened
import online.ta13.lintel.bridge.refreshStorageAccess
import online.ta13.lintel.service.CopyWatch
import online.ta13.lintel.share.ShareIntent
import online.ta13.lintel.share.ShareViewModel
import online.ta13.lintel.ui.LintelShell
import online.ta13.lintel.ui.theme.LintelStrings
import online.ta13.lintel.update.Updater

class MainActivity : ComponentActivity() {
    /** Accepted shared items. The read grant lives with this activity. */
    private val share: ShareViewModel by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val bars = SystemBarStyle.dark(Color.TRANSPARENT)
        enableEdgeToEdge(statusBarStyle = bars, navigationBarStyle = bars)
        // Another app must not be able to cover the Send confirmation and borrow the tap.
        window.decorView.filterTouchesWhenObscured = true
        // Created here rather than during composition.
        EngineController.get(this)
        Updater.get(this).tidy()
        // A recreation or a launch from Recents replays an old intent: never consume it.
        val replayed = savedInstanceState != null ||
            intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0
        if (replayed) clearShare(intent) else { consumeShare(intent); consumeLink(intent) }
        setContent {
            LintelShell(
                pendingCount = share.pending.size,
                pendingNames = share.previewNames,
                pendingBytes = share.totalBytes,
                confirmed = share.confirmed,
                onSend = { peerId ->
                    share.confirm(peerId)
                    share.pending
                },
                onDiscard = share::discard,
            )
        }
    }

    override fun onStart() {
        super.onStart()
        val engine = EngineController.get(this)
        engine.setForeground(true)
        engine.refreshStorageAccess(promptIfMissing = true)
        tellLostCopies(engine)
        Updater.get(this).returned()
    }

    /** Once, when the system has turned the automatic copy off: it says nothing itself. */
    private fun tellLostCopies(engine: EngineController) {
        if (!CopyWatch.supported) return
        val allowed = CopyWatch.isAllowed(this)
        if (engine.receivePrefs.copiesAlone && !allowed && engine.ui.receiveSettings.clipboard) {
            Toast.makeText(this, LintelStrings.get(engine.ui.lang, "clip.lost"), Toast.LENGTH_LONG).show()
        }
        engine.receivePrefs.copiesAlone = allowed
    }

    override fun onStop() {
        EngineController.get(this).setForeground(false)
        super.onStop()
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        EngineController.get(this).clipboard.focus(hasFocus)
    }

    override fun dispatchTouchEvent(event: MotionEvent): Boolean {
        EngineController.get(this).fibre.stirred = true
        return super.dispatchTouchEvent(event)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        consumeShare(intent)
        consumeLink(intent)
    }

    /** The PC's code, from a scanner. Used once: a recreation must not see it again. */
    private fun consumeLink(incoming: Intent) {
        val link = incoming.takeIf { it.action == Intent.ACTION_VIEW }?.dataString ?: return
        setIntent(Intent(this, MainActivity::class.java))
        EngineController.get(this).linkOpened(link)
    }

    /** A new share replaces the pending one; other intents leave it alone. */
    private fun consumeShare(incoming: Intent) {
        if (!ShareIntent.isShare(incoming)) return
        val uris = ShareIntent.acceptedUris(this, incoming)
        val (names, total) = inspectPreview(uris)
        share.offer(uris, names, total)
        clearShare(incoming)
    }

    private fun inspectPreview(uris: List<Uri>): Pair<List<String>, Long> {
        val names = mutableListOf<String>()
        var total = 0L
        val cols = arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE)
        for (uri in uris) {
            try {
                contentResolver.query(uri, cols, null, null, null)?.use { cursor ->
                    if (cursor.moveToFirst()) {
                        if (names.size < 3) {
                            val nameIdx = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                            if (nameIdx >= 0) cursor.getString(nameIdx)?.let(names::add)
                        }
                        val sizeIdx = cursor.getColumnIndex(OpenableColumns.SIZE)
                        if (sizeIdx >= 0 && !cursor.isNull(sizeIdx)) {
                            total += cursor.getLong(sizeIdx).coerceAtLeast(0L)
                        }
                    }
                }
            } catch (_: RuntimeException) {
                // Untrusted provider metadata failure is non-fatal.
            }
        }
        return names to total
    }

    private fun clearShare(processed: Intent) {
        if (!ShareIntent.isShare(processed)) return
        processed.removeExtra(Intent.EXTRA_STREAM)
        processed.clipData = null
        setIntent(Intent(this, MainActivity::class.java))
    }
}
