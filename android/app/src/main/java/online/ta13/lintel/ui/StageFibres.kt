package online.ta13.lintel.ui

import online.ta13.lintel.ui.fibre.BundleState
import online.ta13.lintel.ui.fibre.FibreState
import online.ta13.lintel.ui.fibre.FibreTether
import online.ta13.lintel.ui.fibre.RouteKind

/**
 * Projects [LintelUiState] onto draw-phase [FibreState] (blueprint §1.4). At
 * rest a bundle belongs to a place on the stage; in a transfer, to a route.
 * [litSlot] is the chosen or aimed-at place, -1 for none.
 */
internal fun syncFibreState(ui: LintelUiState, fibre: FibreState, litSlot: Int) {
    fibre.receiving = ui.receiving
    val visiblePeers = stagePeers(ui)
    val tether = fibre.tether
    // A fibre means a connection: a device that is only nearby holds none.
    for (slot in tether.tied.indices) {
        tether.tied[slot] = visiblePeers.getOrNull(slot)?.let { it.paired && it.online } == true
    }
    tether.together = ui.gathered
    tether.slackTarget = slackIn(ui)
    for (b in fibre.bundles) {
        val route = ui.routes.firstOrNull { it.kind == b.kind }
        val running = ui.live && ui.phase != TransferPhase.Waiting && ui.phase != TransferPhase.Verifying
        b.severed = ui.phase == TransferPhase.Failed || (running && route?.severed == true)
        val moving = (ui.phase == TransferPhase.Active || ui.phase == TransferPhase.Degraded) &&
            !ui.paused && !b.severed && route?.active == true
        b.flow = if (moving) {
            BundleState.flowFromMbps(route.speedMbps, route.sinceAckMs, b.kind == RouteKind.BLUETOOTH)
        } else {
            0f
        }
        b.targetOpacity = b.level(ui.phase, tether.holderOf(b.kind.index), litSlot, moving)
    }
    fibre.wake()
}

/** At rest a bundle hangs loose; moving bytes pull it taut. */
private fun slackIn(ui: LintelUiState): Float = when (ui.phase) {
    TransferPhase.Idle, TransferPhase.Held, TransferPhase.Pairing -> 1f
    TransferPhase.Waiting, TransferPhase.Verifying, TransferPhase.Done -> 0.6f
    else -> 0.3f
}

private fun BundleState.level(phase: TransferPhase, holder: Int, litSlot: Int, moving: Boolean): Float = when (phase) {
    TransferPhase.Idle, TransferPhase.Held, TransferPhase.Pairing -> when (holder) {
        FibreTether.NOBODY -> FibreState.OPACITY_FREE
        litSlot -> 1f
        else -> FibreState.OPACITY_UNCHOSEN
    }
    TransferPhase.Waiting, TransferPhase.Verifying -> FibreState.OPACITY_STILL
    TransferPhase.Done -> FibreState.OPACITY_DONE
    else -> if (severed || moving) 1f else FibreState.OPACITY_SPARE
}
