package online.ta13.lintel.bridge

import online.ta13.lintel.ui.RouteTelemetry
import online.ta13.lintel.ui.fibre.RouteKind

/** Where a device listens: one possible lane. */
data class Path(
    val channel: Int,
    val host: String,
    val address: String,
    val sourceIp: String? = null,
)

/** What is known about who is at an address, as in `runtime/lanes.rs`. */
enum class Who { GUESS, KNOWN, LINKED }

/** Live links of the paired session, fed by events 1 to 4 and 18. */
class LinkTable {
    private class Link(var channel: Int) {
        var bytesPerSec = 0L
        var share = 0
        var receiving = false
        var idle = true
    }

    private val links = HashMap<Int, Link>()
    private val severed = HashSet<Int>()
    /** Dials under way, by request. */
    private val dialing = HashMap<Int, Path>()
    /** Addresses behind the live links, local interface IPs, and those this phone dialed. */
    private val hosts = HashMap<Int, String>()
    private val linkLocalIp = HashMap<Int, String>()
    private val dialed = HashMap<Int, Path>()
    private val renewing = HashMap<Int, Path>()
    /** Hosts where the paired device has answered, and where it listened last by channel. */
    private val answered = HashSet<String>()
    private val last = HashMap<Int, Path>()
    /** Latest authenticated endpoints advertised via encrypted `PATHS`. */
    private val advertised = ArrayList<Path>()
    var peerHasPaths: Boolean = false
        private set

    fun dialing(request: Int, path: Path) {
        dialing[request] = path
    }

    /** [request] became [link]: its beacon is no stranger's. Returns the path dialed, if any. */
    fun ready(request: Int, link: Int, host: String?, localIp: String? = null): Path? {
        val path = dialing.remove(request)
        host?.let {
            hosts[link] = it
            answered.add(it)
        }
        (localIp ?: path?.sourceIp)?.let { linkLocalIp[link] = it }
        if (path != null) {
            dialed[link] = path
            last[path.channel] = path
        }
        return path
    }

    /** Live links bound to a local IP that vanished on interface hot-unplug. */
    fun linksOnGoneInterfaces(liveIps: Set<String>): List<Int> =
        linkLocalIp.filterValues { it !in liveIps }.keys.toList()

    /** Replaces the peer's encrypted `PATHS` list (already authenticated by Noise). */
    fun setPeerPaths(paths: List<Path>) {
        peerHasPaths = true
        advertised.clear()
        advertised.addAll(paths)
        paths.forEach { answered.add(it.host) }
    }

    fun peerPaths(): List<Path> = advertised.toList()

    /** The path that [request] dialed, unless that was dealt with already. */
    fun failed(request: Int): Path? = dialing.remove(request)

    fun reaches(host: String?): Boolean = host != null && host in hosts.values

    fun knows(host: String): Boolean = host in answered

    fun who(path: Path): Who = when {
        !knows(path.host) -> Who.GUESS
        links.isNotEmpty() -> Who.LINKED
        else -> Who.KNOWN
    }

    fun has(channel: Int): Boolean = links.values.any { it.channel == channel }

    val dialsUnderWay: Int get() = dialing.size

    /** The keys of [link] run out in minutes. Only the side that dialed it dials again. */
    fun renew(link: Int) {
        dialed[link]?.let { renewing[link] = it }
    }

    /**
     * What to dial: one lane for every type that is missing, and those to renew. A
     * second address of a type that is up would only replace it, over and over.
     * [seen] are the beacons; a lane lost during a transfer is also tried where it was.
     */
    fun wanted(seen: List<Path>): List<Path> {
        // A pairing screen beacons another port; the address of a live lane stays.
        seen.filter { knows(it.host) && !has(it.channel) }.forEach { last[it.channel] = it }
        val old = if (links.isEmpty()) emptyList() else last.values.filter { path -> seen.none { it.host == path.host } }
        val missing = (seen + old).filter { !has(it.channel) }.groupBy { it.channel }.values.flatMap { paths ->
            paths.filter { knows(it.host) }.take(1).ifEmpty { paths }
        }
        // Known ones first: fakes must not use up the slots.
        return (renewing.values + missing.sortedBy { !knows(it.host) }).filter { path -> dialing.values.none { it.address == path.address } }
    }

    fun isNotEmpty() = links.isNotEmpty()

    /** Wi-Fi, USB or Wi-Fi Direct; a Bluetooth-only session still wants one. */
    fun hasIpLink() = links.values.any { it.channel != RouteKind.BLUETOOTH.ordinal + 1 }
    val degraded: Boolean get() = severed.isNotEmpty()

    fun up(id: Int, channel: Int) {
        links.getOrPut(id) { Link(channel) }.channel = channel
        severed.remove(channel)
    }

    fun down(id: Int, channel: Int) {
        links.remove(id)
        hosts.remove(id)
        linkLocalIp.remove(id)
        dialed.remove(id)
        renewing.remove(id)
        if (links.values.none { it.channel == channel }) severed.add(channel)
    }

    fun throughput(e: JniEvent.Throughput) {
        val link = links.getOrPut(e.link) { Link(e.channel) }
        // One event per direction: an idle one must not erase the busy one.
        if (e.idle && link.receiving != e.receiving && !link.idle) return
        link.receiving = e.receiving
        link.idle = e.idle
        link.bytesPerSec = if (e.idle) 0L else e.bytesPerSec
        link.share = e.sharePermille
    }

    fun forgetSevered() = severed.clear()

    fun clear() {
        links.clear()
        dialing.clear()
        hosts.clear()
        linkLocalIp.clear()
        dialed.clear()
        renewing.clear()
        severed.clear()
    }

    /** Another device is to be connected: nothing is known about where it is. */
    fun forgetDevice() {
        clear()
        answered.clear()
        last.clear()
        advertised.clear()
        peerHasPaths = false
    }

    /** MB/s across all links. */
    fun speed(): Double = links.values.sumOf { it.bytesPerSec } / 1e6

    fun routes(): List<RouteTelemetry> = RouteKind.entries.map { kind ->
        val mine = links.values.filter { it.channel == kind.index + 1 }
        val busy = mine.any { !it.idle }
        RouteTelemetry(
            kind = kind,
            active = mine.isNotEmpty() && busy,
            severed = (kind.index + 1) in severed,
            spare = mine.isNotEmpty() && !busy,
            sharePermille = mine.sumOf { it.share }.coerceAtMost(1000),
            speedMbps = mine.sumOf { it.bytesPerSec } / 1e6,
            sinceAckMs = if (busy) 0L else 10_000L,
        )
    }
}
