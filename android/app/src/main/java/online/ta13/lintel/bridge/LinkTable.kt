package online.ta13.lintel.bridge

import online.ta13.lintel.ui.RouteTelemetry
import online.ta13.lintel.ui.fibre.RouteKind

/** Live links of the paired session, fed by events 1, 3, 4 and 18. */
class LinkTable {
    private class Link(var channel: Int) {
        var bytesPerSec = 0L
        var share = 0
        var receiving = false
        var idle = true
    }

    private val links = HashMap<Int, Link>()
    private val severed = HashSet<Int>()
    /** Addresses dialed by request, then those behind a live link. */
    private val dialing = HashMap<Int, String>()
    private val hosts = HashMap<Int, String>()

    fun dialing(request: Int, host: String) {
        dialing[request] = host
    }

    /** The dial [request] became [link]: its beacon is no stranger's. */
    fun ready(request: Int, link: Int) {
        dialing.remove(request)?.let { hosts[link] = it }
    }

    fun failed(request: Int) {
        dialing.remove(request)
    }

    fun reaches(host: String?): Boolean = host != null && host in hosts.values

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
        severed.clear()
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
