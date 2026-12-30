package online.ta13.lintel.ui

import android.net.Uri
import java.io.File
import online.ta13.lintel.bridge.EngineController
import online.ta13.lintel.bridge.accept
import online.ta13.lintel.bridge.answerPairAsk
import online.ta13.lintel.bridge.applyReceiveSettings
import online.ta13.lintel.bridge.cancelCurrent
import online.ta13.lintel.bridge.chooseFolder
import online.ta13.lintel.bridge.clearHistory
import online.ta13.lintel.bridge.decline
import online.ta13.lintel.bridge.declineStoragePrompt
import online.ta13.lintel.bridge.dismissSheet
import online.ta13.lintel.bridge.matchSas
import online.ta13.lintel.bridge.openEntry
import online.ta13.lintel.bridge.pairNearby
import online.ta13.lintel.bridge.rejectSas
import online.ta13.lintel.bridge.removeItem
import online.ta13.lintel.bridge.renamePeer
import online.ta13.lintel.bridge.reset
import online.ta13.lintel.bridge.select
import online.ta13.lintel.bridge.sendAgain
import online.ta13.lintel.bridge.sendLocalSelection
import online.ta13.lintel.bridge.sendShared
import online.ta13.lintel.bridge.sendTrayTo
import online.ta13.lintel.bridge.setLang
import online.ta13.lintel.bridge.show
import online.ta13.lintel.bridge.togglePaused
import online.ta13.lintel.saf.StorageAccess
import online.ta13.lintel.ui.theme.LintelLang

/** System pickers, which only a composition can launch. */
class Pickers(
    val files: () -> Unit,
    val folder: () -> Unit,
    val destination: () -> Unit,
    /** The folder for everything received from now on. */
    val keep: () -> Unit,
    val allFilesAccess: () -> Unit,
    val qrCamera: () -> Unit,
    val bluetooth: () -> Unit,
)

/** [LintelActions] over the engine. */
class ShellActions(
    private val engine: EngineController,
    private val pickers: Pickers,
    private val onSend: (String) -> List<Uri>,
    private val onDiscard: () -> Unit,
) : LintelActions {
    override fun setLang(lang: LintelLang) = engine.setLang(lang)
    override fun pickFolderForReceived() = pickers.keep()
    override fun resetFolder() = engine.chooseFolder(null)

    override fun openSheet(sheet: ActiveSheet) {
        engine.show(sheet)
        if (sheet is ActiveSheet.Connect) pickers.bluetooth()
    }

    override fun closeSheet() = engine.dismissSheet()
    override fun selectPeer(peerId: String) = engine.select(peerId)
    override fun startPairing(peerId: String) = engine.pairNearby(peerId)
    override fun pickFiles() = pickers.files()
    override fun pickFolder() = pickers.folder()
    override fun openUnifiedPicker() {
        if (StorageAccess.hasAllFilesAccess(engine.context)) {
            engine.show(ActiveSheet.UnifiedPicker)
        } else if (!StorageAccess.wasPrompted(engine.context)) {
            StorageAccess.markPrompted(engine.context)
            engine.pendingPicker = true
            engine.show(ActiveSheet.StorageAccess)
        } else {
            engine.show(ActiveSheet.UnifiedPicker)
        }
    }
    override fun sendLocalSelection(files: List<File>) = engine.sendLocalSelection(files)
    override fun requestAllFilesAccess() = pickers.allFilesAccess()
    override fun declineStoragePrompt() = engine.declineStoragePrompt(pickers.destination, pickers.files)
    override fun scanQr() = pickers.qrCamera()
    override fun pairAnswer(yes: Boolean) = engine.answerPairAsk(yes)
    override fun removeTrayItem(itemId: String) = engine.removeItem(itemId)
    override fun sendToPeer(peerId: String) = engine.sendTrayTo(peerId)

    override fun sendTray() {
        engine.ui.selectedPeer?.takeIf { it.paired }?.let { engine.sendTrayTo(it.id) }
    }

    override fun togglePause() = engine.togglePaused()
    override fun cancelTransfer() = engine.cancelCurrent()
    override fun resetToIdle() = engine.reset()
    override fun sasMatch() = engine.matchSas()
    override fun sasNoMatch() = engine.rejectSas()

    override fun offerAccept(policy: ConflictPolicy) {
        if (!engine.accept(policy)) pickers.destination()
    }

    override fun offerDecline() = engine.decline()

    override fun renamePeer(peerId: String, name: String) = engine.renamePeer(peerId, name)
    override fun unpairPeer(peerId: String) = engine.unpairSaved(peerId)
    override fun openHistory(id: Long) = engine.openEntry(id)
    override fun sendAgain(id: Long) = engine.sendAgain(id)
    override fun clearHistory() = engine.clearHistory()
    override fun updateReceiveSettings(settings: ReceiveSettings) = engine.applyReceiveSettings(settings)

    override fun shareSelectPeer(peerId: String) {
        val review = (engine.ui.sheet as? ActiveSheet.Share)?.review ?: return
        engine.ui = engine.ui.copy(sheet = ActiveSheet.Share(review.copy(selectedPeerId = peerId)))
    }

    override fun shareConfirm(peerId: String) {
        val uris = onSend(peerId)
        if (engine.sendShared(peerId, uris)) shareDiscard()
    }

    override fun shareDiscard() {
        onDiscard()
        engine.ui = engine.ui.copy(sheet = ActiveSheet.None)
    }

    override fun grantStorageAccess() = pickers.destination()
    override fun resetIdentity() = engine.resetIdentity()
}
