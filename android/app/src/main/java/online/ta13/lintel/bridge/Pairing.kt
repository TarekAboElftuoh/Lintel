package online.ta13.lintel.bridge

import android.content.Context
import android.os.Build
import android.provider.Settings
import online.ta13.lintel.net.LocalNet
import online.ta13.lintel.net.oneEach
import online.ta13.lintel.qr.QrPayload
import online.ta13.lintel.ui.ActiveSheet
import online.ta13.lintel.ui.PairingMode
import online.ta13.lintel.ui.SasSession
import online.ta13.lintel.ui.TransferPhase

internal data class QrTarget(val channel: Int, val address: String, val sourceIp: String, val ifaceName: String)

/** The one attempt on screen, and the QR addresses still to try. */
internal class PairState {
    var attempt: Int? = null
    var dial: Int? = null
    var paired: String? = null
    var qr: QrPayload? = null
    /** The PC is on its way into the network that this phone opened for it. */
    var awaitsPc = false
    val targets = ArrayDeque<QrTarget>()

    fun reset() {
        attempt = null
        dial = null
        awaitsPc = false
        qr?.wipe()
        qr = null
        targets.clear()
    }
}

/** The pairing screen: listening, so that the other device can dial this one. */
internal fun EngineController.openPairing(): Boolean {
    if (busy()) return false
    if (pairing != null) return true
    val session = openSession(null) ?: return false
    pairing = session
    pairState.reset()
    pairState.paired = null
    listen(session)
    activated()
    return true
}

internal fun EngineController.cancelPairing() {
    val session = pairing ?: return
    if (pairState.awaitsPc) ownNetwork.close()
    pairState.attempt?.let { session.command(JniCodec.sasNoMatch(it)) }
    pairState.reset()
    close(session)
    if (ui.phase == TransferPhase.Pairing) ui = ui.copy(phase = TransferPhase.Idle)
}

/** Dials a nearby, unpaired device for a six-digit comparison. */
internal fun EngineController.pairNearby(peerId: String) {
    // The "6-digit code" row names no device: only an unambiguous one is dialed.
    val only = oneEach(nearby).singleOrNull().takeIf { peerId == "nearby-sas" }
    val peer = nearby.firstOrNull { it.id == peerId } ?: only ?: return
    if (busy() || pairState.attempt != null) return
    val iface = LocalNet.interfaces().firstOrNull { it.reaches(peer.address) } ?: return
    if (pairState.dial != null) cancelPairing()
    if (!openPairing()) return
    val request = nextRequest()
    val address = "${peer.address.hostAddress}:${peer.port}"
    val cmd = JniCodec.dialBound(
        request, iface.channel, address, iface.address.hostAddress.orEmpty(), netWatch.networkHandleFor(iface.name),
    )
    if (pairing?.command(cmd) != true) return
    pairState.dial = request
    ui = ui.copy(phase = TransferPhase.Pairing, pairingMode = PairingMode.Sas, sheet = ActiveSheet.None)
}

/** [bytes] are the scanned Byte-Mode payload and are wiped here. */
internal fun EngineController.pairQr(bytes: ByteArray): Boolean {
    val payload = try {
        QrPayload.parse(bytes)
    } finally {
        bytes.fill(0)
    } ?: return false
    if (busy() || pairState.attempt != null || !openPairing()) {
        payload.wipe()
        return false
    }
    pairState.reset()
    pairState.qr = payload
    val faces = LocalNet.interfaces(forceRefresh = true)
    payload.addresses.forEach { (address, port) ->
        faces.firstOrNull { it.reaches(address) }?.let {
            pairState.targets.add(QrTarget(it.channel, "${address.hostAddress}:$port", it.address.hostAddress.orEmpty(), it.name))
        }
    }
    ui = ui.copy(phase = TransferPhase.Pairing, pairingMode = PairingMode.Qr, sheet = ActiveSheet.None)
    val own = payload.network
    if (own == null) nextQrTarget() else pairOnOwnNetwork(own.first, own.second) { nextQrTarget() }
    return true
}

/** One address at a time: three failures burn the PC's PSK. */
internal fun EngineController.nextQrTarget() {
    val payload = pairState.qr ?: return
    val target = pairState.targets.removeFirstOrNull()
    val request = nextRequest()
    val sent = target != null && pairing?.command(
        JniCodec.qrPairBound(
            request, target.channel, target.address, payload.pcStatic, payload.psk,
            target.sourceIp, netWatch.networkHandleFor(target.ifaceName),
        ),
    ) == true
    if (sent) {
        pairState.dial = request
    } else {
        ownNetwork.close()
        cancelPairing()
        ui = ui.copy(phase = TransferPhase.Failed, errorCode = 14)
    }
}

internal fun EngineController.onPairingFailed(request: Int) {
    if (request != pairState.dial) return
    pairState.dial = null
    if (pairState.qr != null) {
        nextQrTarget()
    } else if (pairState.attempt == null && ui.sheet !is ActiveSheet.Connect) {
        // No pairing screen is left, so pairing mode must not stay open.
        cancelPairing()
        ui = ui.copy(phase = TransferPhase.Failed, errorCode = 14)
    }
}

internal fun EngineController.onSas(session: EngineSession, e: JniEvent.Sas) {
    if (session !== pairing) return
    val code = e.code
    if (code != null) {
        // The code on screen is never swapped for another attempt's.
        if (pairState.attempt != null) {
            session.command(JniCodec.sasNoMatch(e.attempt))
            return
        }
        pairState.attempt = e.attempt
        pairState.dial = null
        val sas = SasSession(peerId = "", code = code, transport = routeKind(e.channel))
        ui = ui.copy(phase = TransferPhase.Pairing, pairingMode = PairingMode.Sas, sheet = ActiveSheet.Sas(sas))
    } else if (e.attempt == pairState.attempt) {
        pairState.attempt = null
        val sas = (ui.sheet as? ActiveSheet.Sas)?.session ?: return
        ui = ui.copy(phase = TransferPhase.Idle, sheet = ActiveSheet.Sas(sas.copy(rejected = true)))
    }
}

/** Stores the peer and moves to its session. Held files are not sent (U3). */
internal fun EngineController.onPaired(session: EngineSession, e: JniEvent.Paired) {
    if (session !== pairing) return
    val peer = store?.add(e.peer, e.name) ?: return
    e.peer.fill(0)
    val previous = (ui.sheet as? ActiveSheet.Sas)?.session
        ?: SasSession(peerId = peer.id, code = "", transport = routeKind(1))
    pairState.reset()
    pairState.paired = peer.id
    close(session)
    // Authenticated pairing clears any pre-pairing rest so reconnect starts immediately.
    dials.reset()
    links.forgetDevice()
    val done = previous.copy(peerId = peer.id, mutualMatched = true, authenticatedName = peer.name)
    ui = ui.copy(phase = TransferPhase.Idle, sheet = ActiveSheet.Sas(done))
    if (openPaired(peer.id)) ui = ui.copy(selectedPeerId = peer.id)
    refreshPeers()
}

internal fun EngineController.matchSas() {
    val sas = (ui.sheet as? ActiveSheet.Sas)?.session ?: return
    val attempt = pairState.attempt ?: return
    if (pairing?.command(JniCodec.sasMatch(attempt)) == true) {
        ui = ui.copy(sheet = ActiveSheet.Sas(sas.copy(localMatched = true)))
    }
}

/** "Doesn't match" before pairing; "Unpair" on the card that follows it. */
internal fun EngineController.rejectSas() {
    val sas = (ui.sheet as? ActiveSheet.Sas)?.session ?: return
    if (sas.mutualMatched) {
        unpair(sas.peerId)
        return
    }
    pairState.attempt?.let { pairing?.command(JniCodec.sasNoMatch(it)) }
    pairState.attempt = null
    ui = ui.copy(phase = TransferPhase.Idle, sheet = ActiveSheet.Sas(sas.copy(rejected = true)))
}

/** The user's own name for a paired device, shown everywhere from now on. */
internal fun EngineController.renamePeer(peerId: String, name: String) {
    val peer = store?.rename(peerId, name) ?: return
    val sas = (ui.sheet as? ActiveSheet.Sas)?.session?.takeIf { it.peerId == peerId }
    if (sas != null) ui = ui.copy(sheet = ActiveSheet.Sas(sas.copy(authenticatedName = peer.name)))
    if (paired?.peerId == peerId && ui.activePeerName != null) ui = ui.copy(activePeerName = peer.name)
    refreshPeers()
    publishHistory()
}

/** What this phone calls itself: the name its owner gave it, if any. */
internal fun deviceName(context: Context): String {
    val given = if (Build.VERSION.SDK_INT < Build.VERSION_CODES.N_MR1) null else {
        Settings.Global.getString(context.contentResolver, Settings.Global.DEVICE_NAME)
    }
    return (given?.trim()?.ifEmpty { null } ?: Build.MODEL).take(40)
}

private fun EngineController.unpair(peerId: String) {
    if (paired?.peerId == peerId) {
        if (busy()) return
        paired?.let(::close)
    }
    store?.remove(peerId)
    ui = ui.copy(sheet = ActiveSheet.None, selectedPeerId = null)
    refreshPeers()
    publishHistory()
}

internal fun EngineController.countDownSas() {
    val sas = (ui.sheet as? ActiveSheet.Sas)?.session ?: return
    if (sas.mutualMatched || sas.rejected || sas.secondsLeft <= 0) return
    ui = ui.copy(sheet = ActiveSheet.Sas(sas.copy(secondsLeft = sas.secondsLeft - 1)))
}
