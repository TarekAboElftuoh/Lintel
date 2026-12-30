package online.ta13.lintel.bridge

import android.content.ClipboardManager
import android.content.Intent
import android.net.Uri
import android.os.SystemClock
import online.ta13.lintel.qr.PairingLink
import online.ta13.lintel.qr.portalLink
import online.ta13.lintel.ui.ActiveSheet

/** A code that reached Lintel, by whichever scanner. Main thread only. */
internal class ScanDesk {
    /** Lintel opened a scanner: until then its code is what the user asked for. */
    private var expectedUntil = 0L
    /** The code of a link that nobody announced, until the user has said yes. */
    var asked: ByteArray? = null
        private set

    fun expect() {
        expectedUntil = SystemClock.elapsedRealtime() + PATIENCE_MS
    }

    fun expects(): Boolean = SystemClock.elapsedRealtime() < expectedUntil

    fun settle() {
        expectedUntil = 0L
    }

    fun ask(code: ByteArray?) {
        asked?.fill(0)
        asked = code
    }

    private companion object {
        /** As long as the PC shows one code. */
        const val PATIENCE_MS = 120_000L
    }
}

/** Pairs with what was scanned, or says that it was no use. [bytes] are wiped. */
internal fun EngineController.scanned(bytes: ByteArray): Boolean {
    try {
        portalLink(bytes)?.let { link ->
            val open = Intent(Intent.ACTION_VIEW, Uri.parse(link)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            if (runCatching { context.startActivity(open) }.isSuccess) return true
        }
        val code = PairingLink.payload(bytes.toString(Charsets.ISO_8859_1))
        if (pairQr(code ?: bytes)) return true
        scanUnread()
        return false
    } finally {
        bytes.fill(0)
    }
}

/**
 * A `lintel://` link was opened. After a scan from here it pairs at once. Otherwise anybody
 * could have made it, a web page too, and it would tie this phone to a stranger's PC: so
 * the user is asked.
 */
internal fun EngineController.linkOpened(link: String) {
    val code = PairingLink.payload(link) ?: return scanUnread()
    if (scans.expects()) {
        scans.settle()
        if (!pairQr(code)) scanUnread()
        return
    }
    if (busy() || ui.sheet.needsAnswer) return code.fill(0)
    scans.ask(code)
    ui = ui.copy(sheet = ActiveSheet.PairAsk)
}

/** The answer to that question. */
internal fun EngineController.answerPairAsk(yes: Boolean) {
    val code = scans.asked?.copyOf()
    scans.ask(null)
    ui = ui.copy(sheet = ActiveSheet.None)
    if (yes && code != null && !pairQr(code)) scanUnread()
}

/** Where the scanner only offers to copy: the copied code is taken, and gone from there. */
internal fun EngineController.scanCopied() {
    if (!scans.expects()) return
    val clipboard = context.getSystemService(ClipboardManager::class.java) ?: return
    val text = runCatching { clipboard.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.text }.getOrNull() ?: return
    if (!PairingLink.isOne(text)) return
    if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.P) runCatching { clipboard.clearPrimaryClip() }
    linkOpened(text.toString())
}
