package online.ta13.lintel.bridge

import android.os.SystemClock
import online.ta13.lintel.net.Beacon
import online.ta13.lintel.net.LocalNet
import online.ta13.lintel.net.Nearby
import java.net.InetAddress

internal const val MAX_LISTENERS = 4
/** At once: anyone on the network can fake beacons for addresses that are not theirs. */
private const val MAX_DIALS = 6

/**
 * One listener per local interface, each bound to its own address. One that stays keeps
 * its port: the other device dials it there again when a lane is renewed or lost.
 */
internal fun EngineController.listen(session: EngineSession) {
    val now = LocalNet.interfaces(forceRefresh = true).take(MAX_LISTENERS)
    session.listeners.filterValues { it !in now }.keys.toList().forEach {
        session.command(JniCodec.stopListen(it))
        session.listeners.remove(it)
        session.ports.remove(it)
    }
    now.filter { it !in session.listeners.values }.forEach { iface ->
        val request = nextRequest()
        session.listeners[request] = iface
        session.command(JniCodec.listen(request, iface.channel, iface.hostPort(0)))
    }
    updateBeacons()
    bluetooth.listen()
}

internal fun EngineController.updateBeacons() {
    beacons = listOfNotNull(pairing ?: paired).flatMap { s ->
        s.ports.mapNotNull { (request, port) -> s.listeners[request]?.let { Beacon(it, port) } }
    }
}

/** IK to every lane that is missing or due: a device other than the paired one refuses it. */
internal fun EngineController.dialLanes() {
    val session = paired ?: return
    val faces = LocalNet.interfaces()
    val seen = nearby.mapNotNull { peer ->
        val host = peer.address.hostAddress ?: return@mapNotNull null
        // Our own interface says which type a path is.
        faces.firstOrNull { it.reaches(peer.address) }?.let { Path(it.channel, host, "$host:${peer.port}") }
    }
    links.wanted(seen)
        // An address from before must still be on one of our networks, of the same type.
        .filter { path -> faces.any { it.channel == path.channel && it.reaches(InetAddress.getByName(path.host)) } }
        // No guess while a pairing screen is open: a refusal could delay that very pairing.
        .filter { (pairing == null || links.knows(it.host)) && dials.due(it, links.who(it)) }
        .take((MAX_DIALS - links.dialsUnderWay).coerceAtLeast(0))
        .forEach { path ->
            val request = nextRequest()
            links.dialing(request, path)
            if (!session.command(JniCodec.dial(request, path.channel, path.address))) links.failed(request)
        }
}

internal fun EngineController.onNearby(peers: List<Nearby>) {
    nearby = peers
    refreshPeers()
    dialLanes()
}

/** After a change a missing lane is looked for a while, even beside a live one. */
internal class LaneProbe {
    private var until = 0L

    fun start() {
        until = SystemClock.elapsedRealtime() + LASTS_MS
    }

    fun looksFor(links: LinkTable): Boolean =
        SystemClock.elapsedRealtime() < until && LocalNet.interfaces().any { !links.has(it.channel) }

    companion object {
        /** The other device may first have to install a driver and get an address. */
        const val LASTS_MS = 60_000L
    }
}
