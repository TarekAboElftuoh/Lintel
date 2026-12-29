package online.ta13.lintel.bridge

import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.os.Build
import android.os.PersistableBundle
import online.ta13.lintel.ui.ReceiveSettings

/**
 * Opt-in clipboard sync with the paired session, the counterpart of
 * `runtime/clipboard.rs`: text only, size-capped, never logged or stored. While it
 * is off nothing is read, sent or written. Main thread only.
 */
internal class ClipboardSync(private val engine: EngineController) {
    private val manager = engine.context.getSystemService(ClipboardManager::class.java)
    private val guard = ClipGuard()
    private val listener = ClipboardManager.OnPrimaryClipChangedListener { offer(justCopied = true) }
    private var focused = false

    /** When the user said yes, or null while it is off. */
    private var since: Long? = null

    fun setEnabled(at: Long?) {
        if ((at != null) != (since != null)) {
            if (at != null) manager?.addPrimaryClipChangedListener(listener) else manager?.removePrimaryClipChangedListener(listener)
        }
        since = at
        if (at == null) guard.forget()
    }

    /** From Android 10 on, only the app on screen may read what was copied. */
    fun focus(now: Boolean) {
        focused = now
        if (now) offer()
    }

    /** Sends what was copied here, if it is new, allowed, and a device is connected. */
    fun offer(justCopied: Boolean = false) {
        val from = since ?: return
        // Before Android 8 a clip has no time: only one heard of right now is known
        // to be newer than the consent.
        if (!justCopied && Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        val session = engine.paired ?: return
        val peer = session.peerId ?: return
        if (!focused || !engine.links.isNotEmpty()) return
        val bytes = try {
            // The description alone is checked first: most clips are never opened.
            manager?.primaryClipDescription?.takeIf { fresh(it, from) } ?: return
            val text = manager.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.text ?: return
            if (text.length > ClipGuard.MAX_BYTES) return
            text.toString().toByteArray(Charsets.UTF_8)
        } catch (_: RuntimeException) {
            // The clipboard service refused or its reply was too large.
            return
        }
        // `command` wipes its own copy.
        if (ClipGuard.maySync(bytes) && !guard.knows(peer, bytes) && session.command(JniCodec.clip(TEXT, bytes))) {
            guard.remember(peer, bytes)
        }
        bytes.fill(0)
    }

    /** Puts text from the other device on this clipboard. [event] is wiped. */
    fun apply(session: EngineSession, event: JniEvent.Clip) {
        val bytes = event.bytes
        val peer = session.peerId
        // Also text that came before: this clipboard may hold something else by now.
        // The PC never returns what it got from here, so this cannot go in circles.
        if (since != null && peer != null && event.kind == TEXT && ClipGuard.maySync(bytes)) {
            // Before the write: the listener may report it at once.
            guard.remember(peer, bytes)
            val clip = ClipData.newPlainText("Lintel", bytes.toString(Charsets.UTF_8))
            // Keeps it out of previews and keyboard histories; pasting still works.
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.N) {
                clip.description.extras = PersistableBundle().apply { putBoolean(SENSITIVE, true) }
            }
            try {
                manager?.setPrimaryClip(clip)
            } catch (_: RuntimeException) {
                guard.forget()
            }
        }
        bytes.fill(0)
    }

    /** Text, copied after consent and lately, and not marked as a secret. */
    private fun fresh(about: ClipDescription, from: Long): Boolean {
        val text = about.hasMimeType(ClipDescription.MIMETYPE_TEXT_PLAIN) || about.hasMimeType(ClipDescription.MIMETYPE_TEXT_HTML)
        if (!text) return false
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.N && about.extras?.getBoolean(SENSITIVE) == true) return false
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return true
        val age = System.currentTimeMillis() - about.timestamp
        return about.timestamp > from && age < RECENT_MS
    }

    private companion object {
        const val TEXT = 1
        /** `ClipDescription.EXTRA_IS_SENSITIVE`, which older versions carry but do not name. */
        const val SENSITIVE = "android.content.extra.IS_SENSITIVE"
        /** An old clip is not something the user just copied. */
        const val RECENT_MS = 5 * 60_000L
    }
}

/** The two switches that outlive the app: consent as the time it was given, never any text. */
internal class ReceivePrefs(context: Context) {
    private val prefs = context.getSharedPreferences("lintel_receive", Context.MODE_PRIVATE)

    var clipboardSince: Long?
        get() = prefs.getLong("clipboard_since", 0L).takeIf { it > 0L }
        set(value) = prefs.edit().putLong("clipboard_since", value ?: 0L).apply()

    var background: Boolean
        get() = prefs.getBoolean("background", false)
        set(value) = prefs.edit().putBoolean("background", value).apply()
}

/** At start: what the user allowed before, off for everything else. */
internal fun EngineController.loadReceiveSettings() {
    val since = receivePrefs.clipboardSince
    ui = ui.copy(receiveSettings = ui.receiveSettings.copy(clipboard = since != null, background = receivePrefs.background))
    clipboard.setEnabled(since)
}

internal fun EngineController.applyReceiveSettings(settings: ReceiveSettings) {
    if (settings.clipboard != ui.receiveSettings.clipboard) {
        val since = if (settings.clipboard) System.currentTimeMillis() else null
        receivePrefs.clipboardSince = since
        clipboard.setEnabled(since)
    }
    receivePrefs.background = settings.background
    ui = ui.copy(receiveSettings = settings)
    syncConsent()
    activated()
}

/**
 * Replaces a paired session whose core was started under the other clipboard
 * consent. Waits for a transfer, as [EngineSession.stop] would destroy it.
 */
internal fun EngineController.syncConsent() {
    val old = paired ?: return
    if (old.clipboard == ui.receiveSettings.clipboard || busy()) return
    // Without a new session, none is better than one with the wrong consent.
    val next = old.peerId?.let(::openSession) ?: return close(old)
    // Swapped directly: going through `close` would drop the foreground service.
    old.stop()
    paired = next
    links.clear()
    dials.reset()
    listen(next)
    updateBeacons()
    dialNearby()
    publishRoutes()
    refreshPeers()
    activated()
}
