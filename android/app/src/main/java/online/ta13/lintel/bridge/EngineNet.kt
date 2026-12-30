package online.ta13.lintel.bridge

import android.os.SystemClock
import online.ta13.lintel.net.Beacon
import online.ta13.lintel.net.LocalIface
import online.ta13.lintel.net.LocalNet
import online.ta13.lintel.net.Nearby
import online.ta13.lintel.qr.QrPayload
import java.net.Inet4Address
import java.net.InetAddress

internal const val MAX_LISTENERS = 4
/** At once: anyone on the network can fake beacons for addresses that are not theirs. */
private const val MAX_DIALS = 6
/** Fallback delay after encrypted `PATHS` arrives so PC (preferred dialer) goes first. */
private const val FALLBACK_DIAL_MS = 300L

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
    // The PC's adb server finds this name; the session keeps it for as long as it lives.
    if (!session.onCable) {
        val end = if (session.peerId == null) "pair" else "usb"
        session.onCable = session.command(JniCodec.listenUsb(nextRequest(), "${context.packageName}.$end"))
    }
    updateBeacons()
    publishPaths(session)
    bluetooth.listen()
}

internal fun EngineController.updateBeacons() {
    beacons = listOfNotNull(pairing ?: paired).flatMap { s ->
        s.ports.mapNotNull { (request, port) -> s.listeners[request]?.let { Beacon(it, port) } }
    }
}

/** Sends our current listening IP endpoints to a `CAP_PATHS` paired peer over Noise. */
internal fun EngineController.publishPaths(session: EngineSession) {
    if (session !== paired) return
    val paths = session.ports.mapNotNull { (request, port) ->
        val iface = session.listeners[request] ?: return@mapNotNull null
        if (port <= 0) return@mapNotNull null
        AdvertisedPath(iface.channel, iface.address.address, iface.prefix, port)
    }.take(8)
    session.command(JniCodec.setPaths(paths))
}

/**
 * OS hot-plug reaction (from [NetWatch] or safety-net scan): immediately drops links on
 * vanished interfaces, updates listeners incrementally, advertises new `PATHS`, and dials.
 */
internal fun EngineController.onNetworkChanged() {
    val now = LocalNet.interfaces(forceRefresh = true).take(MAX_LISTENERS)
    val liveIps = now.mapNotNull { it.address.hostAddress }.toSet()
    paired?.let { session ->
        links.linksOnGoneInterfaces(liveIps).forEach { id ->
            session.command(JniCodec.dropLink(id))
        }
    }
    val nowSet = now.toSet()
    val changed = listOfNotNull(pairing, paired).filter { it.listeners.values.toSet() != nowSet }
    changed.forEach(::listen)
    if (changed.isNotEmpty()) {
        dials.forget(links::knows)
        probe()
    }
    // Bluetooth may have been switched on since; while it listens this does nothing.
    if (paired != null || pairing != null) bluetooth.listen()
    dialLanes()
}

/** Handles encrypted `PATHS` from the paired peer (blueprint §1.4-1.5). */
internal fun EngineController.onPeerPaths(event: JniEvent.PeerPaths) {
    val faces = LocalNet.interfaces()
    val valid = event.paths.mapNotNull { p ->
        val addr = parseLocalIpv4(p.host) ?: return@mapNotNull null
        val iface = faces.firstOrNull { it.reaches(addr) }
        val ch = iface?.channel ?: p.channel
        Path(ch, p.host, "${p.host}:${p.port}", iface?.address?.hostAddress)
    }
    links.setPeerPaths(valid)
    dials.forget { host -> valid.any { it.host == host } }
    // PC is preferred dialer; phone dials as fallback after 300 ms if the lane is still missing.
    main.postDelayed({ if (paired != null) dialLanes() }, FALLBACK_DIAL_MS)
}

private fun parseLocalIpv4(host: String): Inet4Address? = try {
    (InetAddress.getByName(host) as? Inet4Address)?.takeIf(QrPayload::isLocal)
} catch (_: Exception) {
    null
}

private fun matchFace(faces: List<LocalIface>, host: String): LocalIface? {
    val addr = parseLocalIpv4(host) ?: return null
    return faces.firstOrNull { it.reaches(addr) }
}

/** IK to every lane that is missing or due: a device other than the paired one refuses it. */
internal fun EngineController.dialLanes() {
    val session = paired ?: return
    val faces = LocalNet.interfaces()
    val fromPaths = links.peerPaths().mapNotNull { p ->
        val iface = matchFace(faces, p.host) ?: return@mapNotNull null
        p.copy(channel = iface.channel, sourceIp = iface.address.hostAddress)
    }
    val fromBeacons = nearby.mapNotNull { peer ->
        val host = peer.address.hostAddress ?: return@mapNotNull null
        // Our own interface says which type a path is.
        faces.firstOrNull { it.reaches(peer.address) }?.let {
            Path(it.channel, host, "$host:${peer.port}", it.address.hostAddress)
        }
    }
    val seen = fromPaths + fromBeacons.filter { b -> fromPaths.none { it.host == b.host } }
    links.wanted(seen)
        // An address must still be local and on-link for one of our own interfaces.
        .mapNotNull { path ->
            val iface = matchFace(faces, path.host)?.takeIf { it.channel == path.channel }
                ?: return@mapNotNull null
            path.copy(sourceIp = iface.address.hostAddress) to iface
        }
        // No guess while a pairing screen is open: a refusal could delay that very pairing.
        .filter { (path, _) -> (pairing == null || links.knows(path.host)) && dials.due(path, links.who(path)) }
        .take((MAX_DIALS - links.dialsUnderWay).coerceAtLeast(0))
        .forEach { (path, iface) ->
            val request = nextRequest()
            links.dialing(request, path)
            val sourceIp = iface.address.hostAddress.orEmpty()
            val handle = netWatch.networkHandleFor(iface.name)
            val cmd = JniCodec.dialBound(request, path.channel, path.address, sourceIp, handle)
            if (!session.command(cmd)) links.failed(request)
        }
}

internal fun EngineController.onNearby(peers: List<Nearby>) {
    nearby = peers
    lookForPc()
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

    /**
     * Away and without a link: all the time after a change, then ten seconds of every
     * minute. The PC calls out every second, and listening keeps the Wi-Fi awake.
     */
    fun listens(links: LinkTable): Boolean {
        val now = SystemClock.elapsedRealtime()
        return links.hasIpLink() || now < until || now % ROUND_MS < SLICE_MS
    }

    companion object {
        private const val ROUND_MS = 60_000L
        private const val SLICE_MS = 10_000L

        /** The other device may first have to install a driver and get an address. */
        const val LASTS_MS = 60_000L
    }
}
