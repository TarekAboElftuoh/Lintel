package online.ta13.lintel.ui

import online.ta13.lintel.ui.fibre.BundleState
import online.ta13.lintel.ui.fibre.FibreInk
import online.ta13.lintel.ui.fibre.FibreState
import online.ta13.lintel.ui.fibre.FibreTether
import online.ta13.lintel.ui.fibre.RouteKind

/**
 * Projects [LintelUiState] onto draw-phase [FibreState] (blueprint §1.4). At rest
 * a bundle belongs to a place on the stage. In a transfer bundles take turns on the
 * routes that are there, so one route alone still lights them all. [litSlot] is the
 * chosen or aimed-at place, -1 for none.
 */
internal fun syncFibreState(ui: LintelUiState, fibre: FibreState, litSlot: Int) {
    fibre.receiving = ui.receiving
    val connected = stagePeers(ui).size
    val tether = fibre.tether
    for (slot in tether.tied.indices) tether.tied[slot] = slot < connected
    tether.together = ui.gathered
    // Declined is an answer, not a break.
    val broken = ui.phase == TransferPhase.Failed && ui.declinedBy == null
    val running = ui.phase in setOf(TransferPhase.Active, TransferPhase.Degraded, TransferPhase.Stalled)
    val present = ui.routes.filter { it.active || it.spare || it.severed }
    for ((i, b) in fibre.bundles.withIndex()) {
        val route = present.getOrNull(i % present.size.coerceAtLeast(1))
        val holder = tether.holderOf(i)
        b.severed = holder != FibreTether.NOBODY && (broken || running && route?.severed == true)
        tether.rest[i] = slackIn(ui, b.severed)
        val moving = running && ui.phase != TransferPhase.Stalled && !ui.paused && !b.severed && route?.active == true
        b.flow = if (moving && route != null) {
            BundleState.flowFromMbps(route.speedMbps, route.sinceAckMs, route.kind == RouteKind.BLUETOOTH)
        } else {
            0f
        }
        b.targetOpacity = b.level(ui, holder, litSlot, moving)
        b.ink.aim(if (b.severed) FibreInk.SEVERED else heldInk(ui, moving))
    }
    fibre.loose.aim(if (ui.phase == TransferPhase.Pairing) FibreInk.WAITING else FibreInk.LOOSE)
    if (fibre.wasLive && ui.phase == TransferPhase.Idle && ui.declinedBy == null) fibre.cancelled()
    fibre.wasLive = ui.live
    fibre.wake()
}

private fun heldInk(ui: LintelUiState, moving: Boolean): FibreInk = when (ui.phase) {
    TransferPhase.Pairing, TransferPhase.Waiting, TransferPhase.Stalled -> FibreInk.WAITING
    TransferPhase.Active, TransferPhase.Degraded ->
        // A spare route carries nothing: linked, but not moving.
        if (ui.paused) FibreInk.WAITING else if (moving) FibreInk.MOVING else FibreInk.LINKED
    TransferPhase.Done -> FibreInk.ARRIVED
    else -> FibreInk.LINKED
}

/** At rest a bundle hangs loose, in a transfer less so, and a cut one goes limp. Speed does the rest. */
private fun slackIn(ui: LintelUiState, severed: Boolean): Float = when {
    ui.phase in setOf(TransferPhase.Idle, TransferPhase.Held, TransferPhase.Pairing) -> 1f
    severed -> 0.9f
    ui.phase == TransferPhase.Active || ui.phase == TransferPhase.Degraded -> if (ui.paused) 0.6f else 0.34f
    else -> 0.6f
}

private fun BundleState.level(ui: LintelUiState, holder: Int, litSlot: Int, moving: Boolean): Float = when {
    holder == FibreTether.NOBODY -> FibreState.OPACITY_FREE
    !ui.gathered -> if (holder == litSlot) 1f else FibreState.OPACITY_UNCHOSEN
    ui.phase == TransferPhase.Waiting || ui.phase == TransferPhase.Verifying -> FibreState.OPACITY_STILL
    ui.phase == TransferPhase.Done -> FibreState.OPACITY_DONE
    severed || moving || ui.paused -> 1f
    else -> FibreState.OPACITY_SPARE
}
