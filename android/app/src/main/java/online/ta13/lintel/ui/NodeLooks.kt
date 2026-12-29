package online.ta13.lintel.ui

import online.ta13.lintel.ui.fibre.FibreTether
import online.ta13.lintel.ui.theme.LintelFormat
import online.ta13.lintel.ui.theme.LintelIcons
import online.ta13.lintel.ui.theme.LintelStrings

/** Devices actively connected or discovered right now; offline stored peers stay off the stage. */
internal fun stagePeers(ui: LintelUiState): List<PeerDevice> {
    val active = ui.peers.filter { it.online || !it.paired }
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
    val held: Boolean = false,
    val visible: Boolean = true,
    val clickable: Boolean = true,
)

/** What each of the places shows right now. */
internal fun nodeLooks(ui: LintelUiState, aimed: PeerDevice?, held: Boolean): List<NodeLook> {
    val peers = stagePeers(ui)
    val gathered = ui.gathered
    val peerSlot = peers.indexOfFirst { it.id == ui.selectedPeerId }
    // The transfer's device is not the chosen one: show its own name alone,
    // never another device's.
    val chosenName = ui.selectedPeer?.authenticatedName
    if (gathered && (peerSlot < 0 || (ui.activePeerName != null && ui.activePeerName != chosenName))) {
        val name = ui.activePeerName?.let(LintelFormat::own).orEmpty()
        return listOf(NodeLook(name, "", LintelIcons.Nearby, chosen = true, clickable = false))
    }
    return peers.mapIndexed { slot, peer ->
        val route = "route" to LintelStrings.routeName(ui.lang, peer.transport)
        val running = gathered && slot == peerSlot
        val name = ui.activePeerName?.takeIf { running }?.let(LintelFormat::own) ?: peer.displayName(ui.lang)
        NodeLook(
            title = name,
            hint = LintelStrings.get(ui.lang, if (peer.paired) "device.trusted" else "device.first", route),
            icon = LintelIcons.device(peer.paired),
            chosen = running || (!gathered && peer.online && peer.id == ui.selectedPeerId),
            aimed = peer.id == aimed?.id,
            held = held,
            visible = !gathered || running,
            clickable = !gathered,
        )
    }
}

/** Devices in reach that the stage has no place for. */
internal fun morePeers(ui: LintelUiState): Int = ui.peers.count { it.online || !it.paired } - stagePeers(ui).size

private const val MAX_VISIBLE_PEERS = FibreTether.PLACES
