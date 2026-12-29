package online.ta13.lintel.bridge

import android.content.Intent
import android.net.Uri
import online.ta13.lintel.saf.LocalBrowser
import online.ta13.lintel.saf.SafDocs
import online.ta13.lintel.saf.SendFile
import online.ta13.lintel.saf.StorageAccess
import online.ta13.lintel.ui.ActiveSheet
import online.ta13.lintel.ui.ConflictPolicy
import online.ta13.lintel.ui.TransferPhase
import java.io.File

/** What the user can ask for, beyond pairing and transfer control. */
fun EngineController.addDocuments(uris: List<Uri>) {
    io.execute {
        val files = uris.take(JniCodec.MAX_ROOTS).map { SafDocs.file(context, it) }
        main.post {
            files.forEach { tray.add(it.name, listOf(it)) }
            trayChanged()
        }
    }
}

fun EngineController.addFolder(tree: Uri) {
    io.execute {
        val folder = try {
            SafDocs.tree(context, tree, JniCodec.MAX_ROOTS)
        } catch (_: RuntimeException) {
            // The provider refused the listing.
            null
        }
        main.post {
            if (folder == null) return@post
            tray.add(folder.first, folder.second)
            trayChanged()
        }
    }
}

fun EngineController.addText(text: String) {
    val file = SendFile("text.txt", text.toByteArray().size.toLong(), text = text)
    tray.add(text.take(40), listOf(file))
    trayChanged()
}

fun EngineController.removeItem(id: String) {
    tray.remove(id)
    ui = ui.copy(tray = tray.items())
}

private fun EngineController.trayChanged() {
    ui = ui.copy(tray = tray.items())
    fibre.triggerWave()
}

fun EngineController.select(peerId: String) {
    openPaired(peerId)
    ui = ui.copy(selectedPeerId = peerId)
}

/** An explicit tap or drop: the tray goes to this paired peer. */
fun EngineController.sendTrayTo(peerId: String) = startSend(peerId, tray.files(), tray.ids())

/** Shared items, after the explicit confirmation. False keeps them pending. */
fun EngineController.sendShared(peerId: String, uris: List<Uri>): Boolean {
    if (busy() || uris.isEmpty() || !openPaired(peerId)) return false
    val files = uris.take(JniCodec.MAX_ROOTS + 1)
    io.execute {
        val described = files.map { SafDocs.file(context, it) }
        main.post { startSend(peerId, described, emptyList()) }
    }
    return true
}

/** Sends mixed local files+folders directly to the selected paired peer, or stages them in tray. */
fun EngineController.sendLocalSelection(selected: List<File>) {
    if (selected.isEmpty()) return
    io.execute {
        val collected = LocalBrowser.collect(context, selected, JniCodec.MAX_ROOTS)
        val label = if (selected.size == 1) selected.first().name else "${selected.first().name} +${selected.size - 1}"
        main.post {
            if (collected.isEmpty()) return@post
            val peer = ui.selectedPeer?.takeIf { it.paired }
            if (peer != null && !busy()) {
                startSend(peer.id, collected, emptyList())
            } else {
                tray.add(label, collected)
                trayChanged()
            }
        }
    }
}

/** Checks All Files Access on start/resume, creating `/storage/emulated/0/Lintel` when granted. */
fun EngineController.refreshStorageAccess(promptIfMissing: Boolean = false) {
    val granted = StorageAccess.hasAllFilesAccess(context)
    if (granted) io.execute { StorageAccess.ensureLintelDir(context) }
    var nextSheet = ui.sheet
    if (granted && nextSheet is ActiveSheet.StorageAccess) {
        nextSheet = ActiveSheet.None
    }
    if (ui.hasAllFilesAccess != granted || ui.sheet != nextSheet) {
        ui = ui.copy(hasAllFilesAccess = granted, sheet = nextSheet)
    }
    if (granted) {
        pendingPolicy?.let { policy ->
            pendingPolicy = null
            acceptOffer(policy)
        }
        if (pendingPicker) {
            pendingPicker = false
            ui = ui.copy(sheet = ActiveSheet.UnifiedPicker)
        }
        return
    }
    if (promptIfMissing && !StorageAccess.wasPrompted(context) && ui.sheet == ActiveSheet.None) {
        StorageAccess.markPrompted(context)
        ui = ui.copy(sheet = ActiveSheet.StorageAccess)
    }
}

/** True if the offer was accepted, false if a destination folder must be picked first. */
fun EngineController.accept(policy: ConflictPolicy): Boolean {
    if (!hasReceiveDestination()) {
        pendingPolicy = policy
        if (!StorageAccess.wasPrompted(context)) {
            StorageAccess.markPrompted(context)
            ui = ui.copy(sheet = ActiveSheet.StorageAccess)
            return true
        }
        return false
    }
    acceptOffer(policy)
    return true
}

/** User declined the one-time All Files Access prompt; fall back to SAF if needed. */
fun EngineController.declineStoragePrompt(launchSafDestination: () -> Unit, launchSafFiles: () -> Unit) {
    StorageAccess.markPrompted(context)
    ui = ui.copy(sheet = ActiveSheet.None)
    if (pendingPolicy != null) {
        launchSafDestination()
    } else if (pendingPicker) {
        pendingPicker = false
        launchSafFiles()
    }
}

fun EngineController.setDestination(tree: Uri?) {
    val policy = pendingPolicy
    pendingPolicy = null
    if (tree == null) return
    val flags = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
    try {
        context.contentResolver.takePersistableUriPermission(tree, flags)
    } catch (_: SecurityException) {
        return
    }
    store?.setTree(tree.toString())
    policy?.let(::acceptOffer)
}

fun EngineController.decline() = declineOffer()

/** Closing a sheet is a decision for the two that guard something. */
fun EngineController.dismissSheet() {
    when (val sheet = ui.sheet) {
        is ActiveSheet.Sas -> if (!sheet.session.mutualMatched) cancelPairing()
        is ActiveSheet.Offer -> declineOffer()
        is ActiveSheet.Connect -> if (pairState.attempt == null && pairState.dial == null) cancelPairing()
        else -> Unit
    }
    ui = ui.copy(sheet = ActiveSheet.None)
}

fun EngineController.show(sheet: ActiveSheet) {
    if (sheet is ActiveSheet.Connect) {
        if (busy()) return
        openPairing()
    }
    ui = ui.copy(sheet = sheet)
}

fun EngineController.reset() {
    ui = ui.copy(
        phase = TransferPhase.Idle,
        paused = false,
        declinedBy = null,
        errorCode = null,
        skippedCount = 0,
    )
}
