package online.ta13.lintel.bridge

import android.net.Uri
import online.ta13.lintel.NativeBridge
import online.ta13.lintel.saf.LintelFileWriter
import online.ta13.lintel.saf.ReceiveTarget
import online.ta13.lintel.saf.ReceiveWriter
import online.ta13.lintel.saf.SafWriter
import online.ta13.lintel.saf.StorageAccess
import online.ta13.lintel.ui.ActiveSheet
import online.ta13.lintel.ui.ConflictPolicy
import online.ta13.lintel.ui.IncomingOffer
import online.ta13.lintel.ui.TransferPhase
import java.io.File

/** A received transfer: done only when event 10 was seen and every file got event 21. */
internal class Incoming(val transfer: Int, val totalBytes: Long, val title: String) {
    /** The first two files that arrived whole: one alone can be opened from History. */
    val saved = ArrayList<File>(2)
    var writer: ReceiveWriter? = null
    val targets = HashMap<Int, ReceiveTarget>()
    val pending = HashSet<Int>()
    var complete = false
    @Volatile var cancelled = false
    var error: Int? = null
}

internal fun EngineController.onOffered(session: EngineSession, e: JniEvent.Offered) {
    if (busy() || pairState.attempt != null) {
        session.command(JniCodec.decline(e.transfer))
        return
    }
    incoming = Incoming(e.transfer, e.bytes, e.title)
    // The offer replaces the pairing screen, which then has to close.
    if (ui.sheet is ActiveSheet.Connect && pairState.dial == null) cancelPairing()
    val name = session.peerId?.let { store?.peer(it)?.name }.orEmpty()
    val offer = IncomingOffer(name, e.title, e.entries.toInt(), e.bytes, if (ui.receiveSettings.skipExisting) ConflictPolicy.Skip else ConflictPolicy.KeepBoth)
    ui = ui.copy(sheet = ActiveSheet.Offer(offer), activePeerName = name)
}

/** The stored destination, only while its write grant still holds. */
internal fun EngineController.destination(): Uri? {
    val tree = store?.tree?.let(Uri::parse) ?: return null
    val held = context.contentResolver.persistedUriPermissions.any { it.uri == tree && it.isWritePermission }
    return tree.takeIf { held }
}

/** True if we can write directly to `/storage/emulated/0/Lintel` or a persisted SAF tree. */
internal fun EngineController.hasReceiveDestination(): Boolean =
    StorageAccess.ensureLintelDir(context) != null || destination() != null

internal fun EngineController.acceptOffer(policy: ConflictPolicy) {
    val receive = incoming?.takeIf { it.writer == null } ?: return
    val session = paired ?: return
    val lintelDir = StorageAccess.ensureLintelDir(context)
    val writer: ReceiveWriter = if (lintelDir != null) {
        LintelFileWriter(context, lintelDir, policy)
    } else {
        val tree = destination() ?: return
        SafWriter(context, tree, policy)
    }
    receive.writer = writer
    startTelemetry()
    if (!session.command(JniCodec.acceptDocuments(receive.transfer))) {
        receive.writer = null
        return
    }
    activated()
    ui = ui.copy(
        sheet = ActiveSheet.None,
        phase = TransferPhase.Active,
        receiving = true,
        paused = false,
        ackedBytes = 0,
        totalBytes = receive.totalBytes,
        declinedBy = null,
        errorCode = null,
        skippedCount = 0,
    )
    fibre.triggerWave()
}

internal fun EngineController.declineOffer() {
    val receive = incoming?.takeIf { it.writer == null } ?: return
    paired?.command(JniCodec.decline(receive.transfer))
    incoming = null
    ui = ui.copy(sheet = ActiveSheet.None)
    activated()
}

internal fun EngineController.onFileReady(session: EngineSession, e: JniEvent.FileReady) {
    val receive = incoming?.takeIf { it.transfer == e.transfer } ?: return
    val writer = receive.writer ?: return
    if (receive.cancelled) {
        session.command(JniCodec.discardFile(e.transfer, e.file))
        return
    }
    if (!receive.pending.add(e.file)) return
    renewWakeLock()
    io.execute {
        var target: ReceiveTarget? = null
        var skipped = false
        var moved = false
        val descriptor = try {
            target = writer.create(e.path)
            skipped = target == null
            moved = target?.movePath?.let { session.command(JniCodec.moveFile(e.transfer, e.file, it)) } == true
            target?.takeUnless { moved }?.let(writer::open)
        } catch (_: Exception) {
            // Any provider failure: reported as a disk error below.
            null
        }
        main.post {
            val made = target
            if (moved && made != null) {
                // Saved already; `onFileSaved` deletes it if the transfer was cancelled.
                if (incoming === receive) {
                    receive.targets[e.file] = made
                    onFileSaved(JniEvent.FileSaved(e.transfer, e.file, true))
                } else {
                    io.execute { writer.finish(made, false) }
                }
                finishIncoming(session)
                return@post
            }
            if (descriptor != null && made != null && incoming === receive && !receive.cancelled) {
                receive.targets[e.file] = made
                val result = NativeBridge.openFd(session.native, e.transfer.toUInt(), e.file.toUInt(), descriptor, true)
                if (result != 0) {
                    session.command(JniCodec.discardFile(e.transfer, e.file))
                    onFileSaved(JniEvent.FileSaved(e.transfer, e.file, false))
                }
                return@post
            }
            runCatching { descriptor?.close() }
            made?.let { io.execute { writer.finish(it, false) } }
            session.command(JniCodec.discardFile(e.transfer, e.file))
            receive.pending.remove(e.file)
            if (!receive.cancelled) {
                if (skipped) ui = ui.copy(skippedCount = ui.skippedCount + 1) else receive.error = 7
            }
            finishIncoming(session)
        }
    }
}

internal fun EngineController.onFileSaved(e: JniEvent.FileSaved) {
    val receive = incoming?.takeIf { it.transfer == e.transfer } ?: return
    val writer = receive.writer ?: return
    val target = receive.targets.remove(e.file) ?: return
    io.execute { writer.finish(target, e.ok && !receive.cancelled) }
    receive.pending.remove(e.file)
    if (e.ok) receive.keep(target) else receive.error = 7
}

/** Called after an engine event or an idle poll: every event 20 is then in. */
internal fun EngineController.finishIncoming(session: EngineSession) {
    val receive = incoming ?: return
    if (session !== paired || !(receive.complete || receive.cancelled) || receive.pending.isNotEmpty()) return
    incoming = null
    val error = receive.error
    ui = ui.copy(
        phase = when {
            receive.cancelled -> TransferPhase.Idle
            error != null -> TransferPhase.Failed
            else -> TransferPhase.Done
        },
        errorCode = error,
        errorOnLocalSide = true,
    )
    if (!receive.cancelled && error == null) logReceived(receive)
    activated()
}

internal fun EngineController.onIdle(session: EngineSession) = finishIncoming(session)
