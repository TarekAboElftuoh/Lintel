package online.ta13.lintel.bridge

import online.ta13.lintel.net.Beacon
import online.ta13.lintel.net.LocalNet
import online.ta13.lintel.net.Nearby

private const val MAX_LISTENERS = 4
private const val MAX_DIALS = 6

/** One listener per local interface, each bound to its own address. */
internal fun EngineController.listen(session: EngineSession) {
    LocalNet.interfaces(forceRefresh = true).take(MAX_LISTENERS).forEach { iface ->
        val request = nextRequest()
        session.listeners[request] = iface
        session.command(JniCodec.listen(request, iface.channel, iface.hostPort(0)))
    }
    bluetooth.listen()
}

internal fun EngineController.relisten(session: EngineSession) {
    session.listeners.keys.forEach { session.command(JniCodec.stopListen(it)) }
    session.listeners.clear()
    session.ports.clear()
    updateBeacons()
    listen(session)
}

internal fun EngineController.updateBeacons() {
    beacons = listOfNotNull(pairing ?: paired).flatMap { s ->
        s.ports.mapNotNull { (request, port) -> s.listeners[request]?.let { Beacon(it, port) } }
    }
}

/** IK to every beacon: a device other than the paired one refuses it. */
internal fun EngineController.dialNearby() {
    val session = paired ?: return
    if (links.hasIpLink()) return
    val faces = LocalNet.interfaces()
    nearby.mapNotNull { peer ->
        val iface = faces.firstOrNull { it.reaches(peer.address) } ?: return@mapNotNull null
        if (!dials.due(peer.id)) return@mapNotNull null
        peer to iface.channel
    }.take(MAX_DIALS).forEach { (peer, channel) ->
        val address = "${peer.address.hostAddress}:${peer.port}"
        val request = nextRequest()
        links.dialing(request, peer.address.hostAddress.orEmpty())
        session.command(JniCodec.dial(request, channel, address))
    }
}

internal fun EngineController.onNearby(peers: List<Nearby>) {
    nearby = peers
    refreshPeers()
    dialNearby()
}
