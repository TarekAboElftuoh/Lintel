package online.ta13.lintel.bridge

import android.content.ActivityNotFoundException
import android.content.Intent
import android.net.Uri
import android.provider.DocumentsContract
import android.webkit.MimeTypeMap
import androidx.core.content.FileProvider
import online.ta13.lintel.saf.LocalTarget
import online.ta13.lintel.saf.ReceiveTarget
import online.ta13.lintel.saf.SendFile
import online.ta13.lintel.saf.StorageAccess
import online.ta13.lintel.store.HistoryEntry
import online.ta13.lintel.ui.ActiveSheet
import java.io.File

/** The files and folders the user picked, from the files they were expanded to. */
internal fun roots(files: List<SendFile>): List<String> {
    val roots = files.map { file ->
        var at: File? = file.localFile ?: return emptyList()
        // `Trip/day 1/a.jpg` was found two levels below the picked `Trip`.
        repeat(file.name.count { it == '/' }) { at = at?.parentFile }
        at?.path ?: return emptyList()
    }
    return roots.distinct()
}

internal fun EngineController.logSent(send: Outgoing) {
    val tops = send.files.map { it.name.substringBefore('/') }.distinct()
    log(tops.first(), tops.size - 1, received = false, paths = roots(send.files))
}

internal fun EngineController.logReceived(receive: Incoming) {
    val only = receive.saved.singleOrNull()?.path
    log(receive.title, 0, received = true, paths = listOfNotNull(only))
}

private fun EngineController.log(title: String, more: Int, received: Boolean, paths: List<String>) {
    val peer = paired?.peerId ?: return
    val name = store?.peer(peer)?.name.orEmpty()
    history.add(HistoryEntry(0, peer, name, title, more, ui.totalBytes, received, System.currentTimeMillis(), paths))
    publishHistory()
}

/** Also after a rename: an entry shows the name its device has now. */
internal fun EngineController.publishHistory() {
    val now = history.entries().map { it.copy(peerName = store?.peer(it.peerId)?.name ?: it.peerName) }
    if (now != ui.history) ui = ui.copy(history = now)
}

fun EngineController.clearHistory() {
    history.clear()
    publishHistory()
}

/** Opens a received file, or the Lintel folder when it was several or has moved. */
fun EngineController.openEntry(id: Long) {
    val entry = history.get(id)?.takeIf { it.received } ?: return
    val file = entry.paths.singleOrNull()?.let(::File)?.takeIf { it.isFile }
    if (file == null || !view(file)) viewFolder()
}

private fun EngineController.view(file: File): Boolean = try {
    val uri = FileProvider.getUriForFile(context, "${context.packageName}.fileprovider", file)
    val type = MimeTypeMap.getSingleton().getMimeTypeFromExtension(file.extension.lowercase())
    launch(uri, type ?: "application/octet-stream", Intent.FLAG_GRANT_READ_URI_PERMISSION)
} catch (_: IllegalArgumentException) {
    // Outside the Lintel folder, which is all the provider may serve.
    false
}

private fun EngineController.viewFolder() {
    val folder = "primary:${StorageAccess.FOLDER_NAME}"
    val uri = DocumentsContract.buildDocumentUri("com.android.externalstorage.documents", folder)
    // Not Lintel's to grant: asking for that would be refused.
    launch(uri, DocumentsContract.Document.MIME_TYPE_DIR, 0)
}

private fun EngineController.launch(uri: Uri, type: String, grant: Int): Boolean = try {
    val flags = Intent.FLAG_ACTIVITY_NEW_TASK or grant
    context.startActivity(Intent(Intent.ACTION_VIEW).setDataAndType(uri, type).addFlags(flags))
    true
} catch (_: ActivityNotFoundException) {
    false
} catch (_: SecurityException) {
    false
}

/** The same files to the same device, or into the tray while it is away. */
fun EngineController.sendAgain(id: Long) {
    val entry = history.get(id)?.takeIf { !it.received } ?: return
    val files = entry.paths.map(::File).filter { it.exists() }
    if (files.isEmpty()) return
    val here = ui.peers.any { it.id == entry.peerId && it.paired && it.online }
    sendLocalSelection(files, to = entry.peerId.takeIf { here })
    ui = ui.copy(sheet = ActiveSheet.None)
}

/** The path a finished file has, for History. */
internal fun Incoming.keep(target: ReceiveTarget) {
    if (saved.size < 2) (target as? LocalTarget)?.let { saved += it.finalFile }
}
