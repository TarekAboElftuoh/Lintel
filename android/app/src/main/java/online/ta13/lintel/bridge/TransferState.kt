package online.ta13.lintel.bridge

import online.ta13.lintel.ui.ActiveSheet
import online.ta13.lintel.ui.TransferPhase

private const val CANCELLED = 1
private const val DECLINED = 2
private const val SKIPPED = 10

internal fun EngineController.onAccepted(transfer: Int) {
    if (outgoing?.transfer != transfer) return
    ui = ui.copy(phase = TransferPhase.Active)
    updateLivePhase()
    fibre.triggerWave()
}

internal fun EngineController.onProgress(e: JniEvent.Progress) {
    if (outgoing?.transfer != e.transfer && incoming?.transfer != e.transfer) return
    progress = e
}

/** A new transfer: no stale progress, and no route that was lost while idle. */
internal fun EngineController.startTelemetry() {
    progress = null
    lastProgressBytes = 0L
    links.forgetSevered()
}

/** On the tick, and before a transfer ends. Renews wake-lock only on actual byte progress. */
internal fun EngineController.flushProgress() {
    val latest = progress ?: return
    progress = null
    if (latest.done > lastProgressBytes) {
        lastProgressBytes = latest.done
        renewWakeLock()
    }
    ui = ui.copy(ackedBytes = latest.done, totalBytes = latest.total)
}

internal fun EngineController.onFileFailed(e: JniEvent.FileFailed) {
    if (outgoing?.transfer != e.transfer && incoming?.transfer != e.transfer) return
    if (e.code == SKIPPED) {
        ui = ui.copy(skippedCount = ui.skippedCount + 1)
    } else {
        incoming?.error = e.code
        ui = ui.copy(errorCode = e.code)
    }
}

internal fun EngineController.onComplete(transfer: Int) {
    flushProgress()
    incoming?.takeIf { it.transfer == transfer }?.let {
        it.complete = true
        return
    }
    val send = outgoing?.takeIf { it.transfer == transfer } ?: return
    outgoing = null
    send.trayIds.forEach(tray::remove)
    val error = ui.errorCode
    if (error == null) logSent(send)
    ui = ui.copy(
        phase = if (error == null) TransferPhase.Done else TransferPhase.Failed,
        tray = tray.items(),
    )
    activated()
}

internal fun EngineController.onTransferFailed(transfer: Int, code: Int) {
    flushProgress()
    incoming?.takeIf { it.transfer == transfer }?.let {
        // Files already committed still have to be saved.
        if (it.writer == null) {
            incoming = null
            ui = ui.copy(sheet = ActiveSheet.None)
            activated()
        } else if (code == CANCELLED) {
            it.cancelled = true
        } else {
            it.error = code
            it.complete = true
        }
        return
    }
    if (outgoing?.transfer == transfer) failTransfer(code)
}

/** Ends the send, or gives up on a receive whose session is gone. */
internal fun EngineController.failTransfer(code: Int) {
    outgoing = null
    incoming = null
    ui = ui.copy(
        phase = if (code == CANCELLED) TransferPhase.Idle else TransferPhase.Failed,
        declinedBy = ui.activePeerName.takeIf { code == DECLINED },
        errorCode = code.takeIf { it != CANCELLED },
        sheet = if (ui.sheet is ActiveSheet.Offer) ActiveSheet.None else ui.sheet,
    )
    activated()
}

internal fun EngineController.cancelCurrent() {
    cancelPairing()
    outgoing?.let { send ->
        val transfer = send.transfer
        when {
            transfer != null -> {
                paired?.command(JniCodec.abort(transfer))
                outgoing = null
            }
            // Offered or staging: cancelled when staging finishes or event 14 arrives.
            send.request != null -> send.cancelled = true
            else -> outgoing = null
        }
    }
    incoming?.let {
        paired?.command(JniCodec.abort(it.transfer))
        it.cancelled = true
    }
    ui = ui.copy(phase = TransferPhase.Idle, paused = false, declinedBy = null)
    activated()
}

internal fun EngineController.togglePaused() {
    val transfer = outgoing?.transfer ?: incoming?.transfer ?: return
    val pause = !ui.paused
    val command = if (pause) JniCodec.pause(transfer) else JniCodec.resume(transfer)
    if (paired?.command(command) == true) ui = ui.copy(paused = pause)
}
