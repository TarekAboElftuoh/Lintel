package online.ta13.lintel.ui

import online.ta13.lintel.ui.fibre.BundleState
import online.ta13.lintel.ui.fibre.FibreState
import online.ta13.lintel.ui.fibre.RouteKind

/**
 * Projects [LintelUiState] onto draw-phase [FibreState] (blueprint §1.4). At
 * rest a bundle belongs to a place on the stage; in a transfer, to a route.
 * [litSlot] is the chosen or aimed-at place, -1 for none.
 */
internal fun syncFibreState(ui: LintelUiState, fibre: FibreState, litSlot: Int) {
    fibre.receiving = ui.receiving
    val visiblePeers = stagePeers(ui)
    val hasActivePeers = visiblePeers.isNotEmpty() || ui.gathered
    val litOnline = visiblePeers.getOrNull(litSlot)?.online == true
    for (b in fibre.bundles) {
        val route = ui.routes.firstOrNull { it.kind == b.kind }
        val running = ui.live && ui.phase != TransferPhase.Waiting && ui.phase != TransferPhase.Verifying
        b.severed = ui.phase == TransferPhase.Failed || (running && route?.severed == true)
        val moving = (ui.phase == TransferPhase.Active || ui.phase == TransferPhase.Degraded) &&
            !ui.paused && !b.severed && route?.active == true
        b.flow = if (moving) {
            FibreState.flowFromMbps(route.speedMbps, route.sinceAckMs, b.kind == RouteKind.BLUETOOTH)
        } else {
            0f
        }
        b.targetOpacity = if (!hasActivePeers) 0f else b.level(ui.phase, litSlot, litOnline, moving, visiblePeers.size)
    }
    fibre.wake()
}

private fun BundleState.level(
    phase: TransferPhase,
    litSlot: Int,
    litOnline: Boolean,
    moving: Boolean,
    peerCount: Int,
): Float = when (phase) {
    TransferPhase.Idle, TransferPhase.Held -> when {
        kind.index >= peerCount -> 0f
        litSlot == kind.index && litOnline -> 1f
        else -> FibreState.OPACITY_UNCHOSEN
    }
    TransferPhase.Pairing, TransferPhase.Waiting, TransferPhase.Verifying -> FibreState.OPACITY_STILL
    TransferPhase.Done -> FibreState.OPACITY_DONE
    else -> if (severed || moving) 1f else FibreState.OPACITY_SPARE
}
