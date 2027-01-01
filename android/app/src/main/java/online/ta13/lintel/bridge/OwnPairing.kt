package online.ta13.lintel.bridge

import online.ta13.lintel.net.LocalNet
import online.ta13.lintel.ui.ActiveSheet

/** Wi-Fi Direct, as in `docs/protocol.md`. */
private const val DIRECT = 3
private const val LOOK_MS = 400L
/** The PC searches for up to four seconds at a time and then joins. */
private const val PATIENCE_MS = 45_000L

/**
 * The scanned code names a network: opens it and waits for the PC to appear there. [orElse]
 * runs if this phone cannot, with the addresses that the code has as well.
 */
internal fun EngineController.pairOnOwnNetwork(name: String, passphrase: String, orElse: () -> Unit) {
    val scan = pairState.qr ?: return
    pairState.awaitsPc = true
    ownNetwork.open(name, passphrase) { opened ->
        if (pairState.qr !== scan) return@open
        if (!opened) {
            pairState.awaitsPc = false
            return@open orElse()
        }
        listenOnceUp(scan, (PATIENCE_MS / LOOK_MS).toInt())
        main.postDelayed({ if (pairState.qr === scan && pairState.awaitsPc) giveUp() }, PATIENCE_MS)
    }
}

/** Says that a photo was no use, where the next one is taken from. */
internal fun EngineController.scanUnread() {
    val sheet = ui.sheet as? ActiveSheet.Connect ?: if (ui.sheet == ActiveSheet.None) ActiveSheet.Connect() else return
    ui = ui.copy(sheet = sheet.copy(unread = true))
}

/** The system reports no such network, so its interface is looked for. */
private fun EngineController.listenOnceUp(scan: Any, looks: Int) {
    if (pairState.qr !== scan || looks == 0) return
    if (LocalNet.interfaces(forceRefresh = true).any { it.channel == DIRECT }) return onNetworkChanged()
    main.postDelayed({ listenOnceUp(scan, looks - 1) }, LOOK_MS)
}

/** The PC announced itself: on this network it can only be the one that has the code. */
internal fun EngineController.lookForPc() {
    if (!pairState.awaitsPc || pairState.dial != null) return
    val faces = LocalNet.interfaces().filter { it.channel == DIRECT }
    val hit = nearby.firstNotNullOfOrNull { peer -> faces.firstOrNull { it.reaches(peer.address) }?.let { peer to it } } ?: return
    val (pc, face) = hit
    pairState.awaitsPc = false
    pairState.targets.clear()
    pairState.targets.add(QrTarget(DIRECT, "${pc.address.hostAddress}:${pc.port}", face.address.hostAddress.orEmpty(), face.name))
    nextQrTarget()
}

private fun EngineController.giveUp() {
    pairState.awaitsPc = false
    pairState.targets.clear()
    nextQrTarget()
}
