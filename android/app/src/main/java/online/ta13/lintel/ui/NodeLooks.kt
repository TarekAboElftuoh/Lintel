package online.ta13.lintel.ui

import androidx.compose.ui.graphics.Color
import online.ta13.lintel.ui.fibre.FibreTether
import online.ta13.lintel.ui.theme.LintelColors
import online.ta13.lintel.ui.theme.LintelFormat
import online.ta13.lintel.ui.theme.LintelIcons
import online.ta13.lintel.ui.theme.LintelStrings

/** Paired and connected right now. Nothing else gets a place on the stage. */
internal fun stagePeers(ui: LintelUiState): List<PeerDevice> {
    val active = ui.peers.filter { it.paired && it.online }
    val chosen = active.indexOfFirst { it.id == ui.selectedPeerId }
    val first = active.take(MAX_VISIBLE_PEERS)
    return if (chosen >= MAX_VISIBLE_PEERS) first.dropLast(1) + active[chosen] else first
}

/** Everything one node shows. */
internal class NodeLook(
    val title: String,
    val hint: String,
    val icon: String,
    val chosen: Boolean,
    val aimed: Boolean = false,
    val visible: Boolean = true,
    val clickable: Boolean = true,
    val ink: Color = LintelColors.Main,
)

/** What each of the places shows right now. */
internal fun nodeLooks(ui: LintelUiState, aimed: PeerDevice?): List<NodeLook> {
    val peers = stagePeers(ui)
    val gathered = ui.gathered
    val peerSlot = peers.indexOfFirst { it.id == ui.selectedPeerId }
    // The transfer's device is not the chosen one: show its own name alone,
    // never another device's.
    val chosenName = ui.selectedPeer?.authenticatedName
    if (gathered && (peerSlot < 0 || (ui.activePeerName != null && ui.activePeerName != chosenName))) {
        val name = ui.activePeerName?.let(LintelFormat::own).orEmpty()
        return listOf(NodeLook(name, "", LintelIcons.Nearby, chosen = true, clickable = false, ink = stateInk(ui)))
    }
    return peers.mapIndexed { slot, peer ->
        val running = gathered && slot == peerSlot
        val name = ui.activePeerName?.takeIf { running }?.let(LintelFormat::own) ?: peer.displayName(ui.lang)
        NodeLook(
            title = name,
            hint = lanes(ui).let {
                if (ui.receiveSettings.clipboard && peer.id == ui.selectedPeerId) {
                    LintelStrings.get(ui.lang, "device.clip", "hint" to it)
                } else {
                    it
                }
            },
            icon = LintelIcons.device(peer.paired),
            chosen = running || (!gathered && peer.online && peer.id == ui.selectedPeerId),
            aimed = peer.id == aimed?.id,
            visible = !gathered || running,
            clickable = !gathered,
            ink = if (running) stateInk(ui) else LintelColors.Main,
        )
    }
}

/** The lanes that are up. One session at a time, so they are the shown device's. */
private fun lanes(ui: LintelUiState): String =
    ui.routes.filter { it.active || it.spare }.joinToString(" · ") { LintelStrings.routeName(ui.lang, it.kind) }

/** The colour of the transfer's state. Lost routes show red in their own fibres. */
internal fun stateInk(ui: LintelUiState): Color = when {
    ui.phase == TransferPhase.Failed -> LintelColors.Danger
    ui.phase == TransferPhase.Done -> LintelColors.Ok
    ui.paused || ui.phase == TransferPhase.Waiting || ui.phase == TransferPhase.Stalled -> LintelColors.Warn
    else -> LintelColors.Main
}

/** Devices in reach that the stage has no place for. */
internal fun morePeers(ui: LintelUiState): Int = ui.peers.count { it.paired && it.online } - stagePeers(ui).size

/** Lintel devices on this network that are not paired yet. */
internal fun unpairedPeers(ui: LintelUiState): List<PeerDevice> = ui.peers.filter { !it.paired }

private const val MAX_VISIBLE_PEERS = FibreTether.PLACES
