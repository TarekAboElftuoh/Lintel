package online.ta13.lintel.bridge

import android.os.ParcelFileDescriptor
import online.ta13.lintel.NativeBridge
import online.ta13.lintel.saf.SafNames
import online.ta13.lintel.saf.SendFile
import online.ta13.lintel.share.ShareIntent
import online.ta13.lintel.ui.TransferPhase
import java.io.File
import java.io.IOException

/** A send the user asked for: it waits for a link, then hands over descriptors. */
internal class Outgoing(val files: List<SendFile>, val trayIds: List<String>) {
    var request: Int? = null
    var transfer: Int? = null
    @Volatile var cancelled = false
}

internal fun EngineController.startSend(peerId: String, files: List<SendFile>, trayIds: List<String>) {
    if (files.isEmpty() || busy()) return
    val peer = store?.peer(peerId) ?: return
    if (!openPaired(peerId)) return
    outgoing = Outgoing(files, trayIds)
    ui = ui.copy(
        selectedPeerId = peerId,
        activePeerName = peer.name,
        phase = TransferPhase.Waiting,
        receiving = false,
        paused = false,
        ackedBytes = 0,
        totalBytes = files.sumOf { it.size },
        declinedBy = null,
        errorCode = null,
        skippedCount = 0,
    )
    startTelemetry()
    activated()
    dials.reset()
    dialNearby()
    pump()
}

/** Offers the waiting send once a link is up. */
internal fun EngineController.pump() {
    val send = outgoing ?: return
    val session = paired ?: return
    if (send.request != null || !links.isNotEmpty()) return
    if (send.files.size > JniCodec.MAX_ROOTS) return failTransfer(13)
    val request = nextRequest()
    send.request = request
    io.execute { stageSend(session, send, request) }
}

private fun EngineController.stageSend(session: EngineSession, send: Outgoing, request: Int) {
    var staged = 0
    try {
        if (send.cancelled) {
            postSendAbort(session, send, request, staged = 0, error = null)
            return
        }
        val files = SafNames.unique(send.files)
        val title = files.first().name.substringBefore('/')
        if (!isValidRelPath(title) || files.any { !isValidRelPath(it.name) }) {
            postSendAbort(session, send, request, staged = 0, error = 13)
            return
        }
        for ((index, file) in files.withIndex()) {
            if (send.cancelled) {
                postSendAbort(session, send, request, staged, error = null)
                return
            }
            val descriptor = open(file)
            if (descriptor == null) {
                postSendAbort(session, send, request, staged, error = 7)
                return
            }
            if (send.cancelled) {
                runCatching { descriptor.close() }
                postSendAbort(session, send, request, staged, error = null)
                return
            }
            if (NativeBridge.openFd(session.native, request.toUInt(), index.toUInt(), descriptor, false) != 0) {
                postSendAbort(session, send, request, staged, error = 7)
                return
            }
            staged++
        }
        val command = JniCodec.sendDescriptors(request, title, files.map { it.name })
        main.post {
            if (send.cancelled || outgoing !== send) {
                command.fill(0)
                if (staged > 0) session.command(JniCodec.cancelStaged(request))
                if (outgoing === send) {
                    outgoing = null
                    activated()
                }
                return@post
            }
            if (!session.command(command)) {
                if (staged > 0) session.command(JniCodec.cancelStaged(request))
                failTransfer(6)
            }
        }
    } catch (_: Exception) {
        postSendAbort(session, send, request, staged, error = 7)
    }
}

private fun EngineController.postSendAbort(
    session: EngineSession,
    send: Outgoing,
    request: Int,
    staged: Int,
    error: Int?,
) {
    main.post {
        if (staged > 0) session.command(JniCodec.cancelStaged(request))
        if (outgoing !== send) return@post
        if (send.cancelled || error == null) {
            outgoing = null
            activated()
        } else {
            failTransfer(error)
        }
    }
}

internal fun isValidRelPath(path: String): Boolean {
    if (path.isEmpty() || path.startsWith('/') || path.endsWith('/')) return false
    if (path.indexOf('\\') >= 0 || path.indexOf('\u0000') >= 0) return false
    if (path.toByteArray(Charsets.UTF_8).size > JniCodec.MAX_PATH) return false
    return path.split('/').all { seg -> seg.isNotEmpty() && seg != "." && seg != ".." }
}

/** Shared and picked items are refused unless they are regular files outside private app storage. */
private fun EngineController.open(file: SendFile): ParcelFileDescriptor? {
    file.localFile?.let { return ShareIntent.openLocalFile(context, it) }
    file.uri?.let { return ShareIntent.open(context, it) }
    val text = file.text ?: return null
    return try {
        // A real file is required: written, opened and unlinked at once.
        val temp = File.createTempFile("text", null, context.cacheDir)
        try {
            temp.writeText(text)
            ParcelFileDescriptor.open(temp, ParcelFileDescriptor.MODE_READ_ONLY)
        } finally {
            temp.delete()
        }
    } catch (_: IOException) {
        null
    }
}

internal fun EngineController.onSendStarted(session: EngineSession, event: JniEvent.SendStarted) {
    val send = outgoing?.takeIf { it.request == event.request } ?: return
    send.transfer = event.transfer
    if (send.cancelled) {
        session.command(JniCodec.abort(event.transfer))
        outgoing = null
        activated()
    }
}
