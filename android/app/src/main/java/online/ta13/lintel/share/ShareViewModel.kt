package online.ta13.lintel.share

import android.net.Uri
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.ViewModel

/**
 * Shared items waiting for the user. Kept across rotation, deliberately not across
 * process death: a lost share is safer than one that comes back unasked.
 */
class ShareViewModel : ViewModel() {
    var pending by mutableStateOf<List<Uri>>(emptyList())
        private set

    var previewNames by mutableStateOf<List<String>>(emptyList())
        private set

    var totalBytes by mutableLongStateOf(0L)
        private set

    /** Set only by an explicit tap targeting a chosen peer. Never preselected or auto-sent. */
    var confirmedPeerId by mutableStateOf<String?>(null)
        private set

    val confirmed: Boolean
        get() = confirmedPeerId != null

    fun offer(uris: List<Uri>, names: List<String> = emptyList(), bytes: Long = 0L) {
        pending = uris
        previewNames = names.take(3)
        totalBytes = bytes.coerceAtLeast(0L)
        confirmedPeerId = null
    }

    /** Explicit user confirmation carrying the target peer ID (blueprint §3.3). */
    fun confirm(peerId: String) {
        if (pending.isNotEmpty() && peerId.isNotBlank()) {
            confirmedPeerId = peerId
        }
    }

    fun discard() = offer(emptyList())
}
