package online.ta13.lintel.bridge

import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.net.Uri
import android.os.Build
import android.os.PersistableBundle

/**
 * Opt-in clipboard sync with the paired session, the counterpart of
 * `runtime/clipboard.rs`: text and pictures, size-capped, never logged. While it
 * is off nothing is read, sent or written. Main thread only.
 */
internal class ClipboardSync(private val engine: EngineController) {
    private val manager = engine.context.getSystemService(ClipboardManager::class.java)
    private val guard = ClipGuard()
    private val pictures = ClipPicture(engine.context)
    private val listener = ClipboardManager.OnPrimaryClipChangedListener { offer(justCopied = true) }
    private val retryOffer = Runnable { if (focused) offer() }
    private var focused = false

    /** Wanted, but what is copied now happens behind our back. */
    val misses: Boolean get() = since != null && !focused

    /** When the user said yes, or null while it is off. */
    private var since: Long? = null

    /** The time of the last clip that was sent: coming back to Lintel does not send it again. */
    private var handled = 0L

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
        engine.main.removeCallbacks(retryOffer)
        if (now) {
            offer()
            // Android 13+ may grant clipboard read access a frame after focus arrives.
            engine.main.postDelayed(retryOffer, FOCUS_RETRY_MS)
        }
    }

    /**
     * Sends what was copied here (text or picture), if it is new and allowed. Returns
     * whether Android let it be read: if not, it is worth another try.
     */
    fun offer(justCopied: Boolean = false): Boolean {
        val from = since ?: return true
        // Before Android 8 a clip has no time: only one heard of right now is known
        // to be newer than the consent.
        if (!justCopied && (!focused || Build.VERSION.SDK_INT < Build.VERSION_CODES.O)) return true
        val clip = try {
            if (!isFresh(manager?.primaryClipDescription ?: return false, from)) return true
            manager.primaryClip?.takeIf { it.itemCount > 0 } ?: return false
        } catch (_: RuntimeException) {
            return false
        }
        val copied = copiedAt(clip.description)
        val item = clip.getItemAt(0)
        if (isText(clip.description)) {
            val text = try {
                item.text ?: item.coerceToText(engine.context)
            } catch (_: RuntimeException) {
                null
            } ?: return true
            if (send(text)) handled = copied
        } else {
            item.uri?.takeUnless(pictures::isOurs)?.let { offerPicture(it, copied) }
        }
        return true
    }

    /**
     * Text the user copied or chose to send. Returns whether it is on its way: the core
     * keeps it until a link has carried it, for five minutes.
     */
    fun send(text: CharSequence): Boolean {
        val session = engine.paired ?: return false
        val peer = session.peerId ?: return false
        if (since == null || text.length > ClipGuard.MAX_BYTES) return false
        val bytes = text.toString().toByteArray(Charsets.UTF_8)
        val known = guard.knows(peer, bytes)
        // `command` wipes its own copy.
        val sent = known || (ClipGuard.maySync(bytes) && session.command(JniCodec.clip(ClipGuard.TEXT, bytes)))
        if (sent && !known) guard.remember(peer, bytes)
        bytes.fill(0)
        return sent
    }

    private fun offerPicture(uri: Uri, copied: Long) {
        val session = engine.paired ?: return
        val peer = session.peerId ?: return
        // Bluetooth alone would be busy with it for half a minute.
        if (engine.links.isNotEmpty() && !engine.links.hasIpLink()) return
        // At once, as the retry comes before a large picture is read.
        handled = copied
        engine.io.execute {
            val png = pictures.read(uri)
            engine.main.post {
                val sent = png != null && since != null && engine.paired === session &&
                    (guard.knows(peer, png) || session.command(JniCodec.clip(ClipGuard.PNG, png)))
                if (sent && png != null) guard.remember(peer, png) else if (handled == copied) handled = 0L
                png?.fill(0)
            }
        }
    }

    /** Puts text or a PNG picture from the other device on this clipboard. [event] is wiped. */
    fun apply(session: EngineSession, event: JniEvent.Clip) {
        val bytes = event.bytes
        val peer = session.peerId
        if (since != null && peer != null && event.kind == ClipGuard.TEXT && ClipGuard.maySync(bytes)) {
            // Before the write: the listener may report it at once.
            guard.remember(peer, bytes)
            val clip = ClipData.newPlainText(LABEL, bytes.toString(Charsets.UTF_8))
            // Keeps it out of previews and keyboard histories; pasting still works.
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.N) {
                clip.description.extras = PersistableBundle().apply { putBoolean(SENSITIVE, true) }
            }
            if (!put(clip)) guard.forget()
        } else if (since != null && peer != null && event.kind == ClipGuard.PNG && ClipGuard.isPicture(bytes)) {
            val copy = bytes.copyOf()
            engine.io.execute {
                val clip = pictures.store(copy)
                copy.fill(0)
                if (clip != null) engine.main.post { if (since != null) put(clip) }
            }
        }
        bytes.fill(0)
    }

    private fun put(clip: ClipData): Boolean = try {
        manager?.setPrimaryClip(clip)
        manager != null
    } catch (_: RuntimeException) {
        false
    }

    private fun isText(about: ClipDescription): Boolean =
        about.hasMimeType(ClipDescription.MIMETYPE_TEXT_PLAIN) || about.hasMimeType(ClipDescription.MIMETYPE_TEXT_HTML)

    private fun copiedAt(about: ClipDescription): Long =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) about.timestamp else 0L

    /** Copied after consent and lately, not sent yet, and not marked as a secret. */
    private fun isFresh(about: ClipDescription, from: Long): Boolean {
        if (!isText(about) && !about.hasMimeType("image/*")) return false
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.N && about.extras?.getBoolean(SENSITIVE) == true) return false
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return true
        return ClipGuard.isNew(about.timestamp, from, handled, System.currentTimeMillis())
    }

    companion object {
        const val LABEL = "Lintel"
        /** `ClipDescription.EXTRA_IS_SENSITIVE`, which older versions carry but do not name. */
        private const val SENSITIVE = "android.content.extra.IS_SENSITIVE"
        private const val FOCUS_RETRY_MS = 250L
    }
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
    listen(next)
    updateBeacons()
    dialLanes()
    publishRoutes()
    refreshPeers()
    activated()
}
