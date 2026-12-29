package online.ta13.lintel.ui

import online.ta13.lintel.ui.theme.LintelFormat
import online.ta13.lintel.ui.theme.LintelStrings

/** Phases that show the speed, the rail and the routes. */
internal val LintelUiState.live: Boolean
    get() = phase in setOf(
        TransferPhase.Waiting,
        TransferPhase.Active,
        TransferPhase.Degraded,
        TransferPhase.Stalled,
        TransferPhase.Verifying,
    )

internal val LintelUiState.ended: Boolean
    get() = phase == TransferPhase.Done || phase == TransferPhase.Failed

/** All bundles meet on one device. Once it is over, a device that left is let go at once. */
internal val LintelUiState.gathered: Boolean
    get() = live || (ended && stagePeers(this).isNotEmpty())

private val LintelUiState.peerName: String
    get() = LintelFormat.own(activePeerName ?: selectedPeer?.authenticatedName ?: "")

internal fun stageHeadline(ui: LintelUiState): String {
    val key = when {
        ui.declinedBy != null ->
            return LintelStrings.get(ui.lang, "state.declined", "name" to LintelFormat.own(ui.declinedBy))
        ui.paused -> "state.paused"
        else -> when (ui.phase) {
            TransferPhase.Idle -> "state.idle"
            TransferPhase.Held -> "state.held"
            TransferPhase.Pairing -> if (ui.pairingMode == PairingMode.Qr) "state.pairing.qr" else "state.pairing.sas"
            TransferPhase.Waiting -> "state.waiting"
            TransferPhase.Active -> if (ui.receiving) "state.active.receive" else "state.active.send"
            TransferPhase.Degraded -> "state.degraded"
            TransferPhase.Stalled -> "state.stalled"
            TransferPhase.Verifying -> "state.verifying"
            TransferPhase.Done -> "state.done"
            TransferPhase.Failed -> "state.failed"
        }
    }
    return LintelStrings.get(ui.lang, key, "name" to ui.peerName)
}

internal fun stageSubline(ui: LintelUiState): String {
    val lang = ui.lang
    val key = when {
        ui.paused -> "sub.paused"
        else -> when (ui.phase) {
            TransferPhase.Idle -> when {
                ui.declinedBy != null -> return ""
                stagePeers(ui).isNotEmpty() -> "sub.idle"
                // Later an unknown beacon is a known device waking up: no need to say so.
                ui.peers.none { it.paired } && ui.peers.isNotEmpty() -> "sub.nearby"
                else -> "sub.idle.none"
            }
            TransferPhase.Held -> "sub.held"
            TransferPhase.Waiting -> "sub.waiting"
            TransferPhase.Active, TransferPhase.Degraded -> {
                if (ui.totalBytes > 0) return LintelFormat.progress(lang, ui.ackedBytes, ui.totalBytes, ui.etaSeconds)
                "sub.active"
            }
            TransferPhase.Stalled -> "sub.stalled"
            TransferPhase.Verifying -> "sub.verifying"
            TransferPhase.Done -> when {
                ui.skippedCount > 0 ->
                    return LintelStrings.get(lang, "sub.done.skipped", "count" to ui.skippedCount.toString())
                ui.activePeerName == null && ui.selectedPeer?.authenticatedName == null -> return ""
                else -> if (ui.receiving) "sub.done.from" else "sub.done.to"
            }
            TransferPhase.Failed ->
                return ui.errorCode?.let { LintelStrings.errorMessage(lang, it, ui.errorOnLocalSide) } ?: ""
            TransferPhase.Pairing -> return ""
        }
    }
    return LintelStrings.get(lang, key, "name" to ui.peerName)
}
