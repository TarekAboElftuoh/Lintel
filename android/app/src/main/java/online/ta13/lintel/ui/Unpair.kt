package online.ta13.lintel.ui

import online.ta13.lintel.bridge.EngineController
import online.ta13.lintel.bridge.rejectSas
import online.ta13.lintel.bridge.select

/**
 * Whether [peer] can be let go now: not while a transfer runs with it. When that has
 * lost every link nobody is online, and it could be any of them.
 */
internal fun canUnpair(ui: LintelUiState, peer: PeerDevice): Boolean =
    peer.paired && !(ui.live && (peer.online || ui.peers.none { it.paired && it.online }))

/**
 * What is on screen after [peerId] is gone: the sheet the user was in, and the
 * chosen device unless it was that one. [after] is the state that unpairing left.
 */
internal fun keptAfterUnpair(before: LintelUiState, after: LintelUiState, peerId: String): LintelUiState =
    after.copy(sheet = before.sheet, selectedPeerId = before.selectedPeerId.takeIf { it != peerId })

/**
 * Unpairs any saved device, also one that is away. The engine has one way to do
 * it, the card shown after pairing: this takes the same way, for another device.
 * All of it happens between two frames.
 */
internal fun EngineController.unpairSaved(peerId: String) {
    val before = ui
    val peer = before.peers.firstOrNull { it.id == peerId } ?: return
    val linked = paired?.peerId == peerId
    if (!peer.paired || (linked && busy())) return
    val card = SasSession(peerId, code = "", transport = peer.transport, mutualMatched = true)
    ui = before.copy(sheet = ActiveSheet.Sas(card))
    rejectSas()
    ui = keptAfterUnpair(before, ui, peerId)
    // Its link is gone. As on the next start, the device paired last takes over.
    if (linked) ui.peers.firstOrNull { it.paired }?.let { select(it.id) }
}
