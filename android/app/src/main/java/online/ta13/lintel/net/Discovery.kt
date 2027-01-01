package online.ta13.lintel.net

import android.net.Network
import java.io.IOException
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.SocketTimeoutException
import java.security.SecureRandom
import java.util.concurrent.ConcurrentHashMap

/** [since]: when this id was first heard, in milliseconds of our own clock. */
data class Nearby(val id: String, val address: InetAddress, val port: Int, val channel: Int, val since: Long = 0L)

/** A listening TCP port to announce on one interface. */
data class Beacon(val iface: LocalIface, val port: Int)

/**
 * The beacon of `lintel-app/src/runtime/discovery.rs`: `"LNTL2" | ephemeral id [16] |
 * TCP port u16 | channel u8`. No names, keys or MACs.
 *
 * Linux delivers directed/limited UDP broadcasts only to a wildcard socket, so receive
 * binds `:48723` without `SO_REUSEADDR` (preventing local co-bind) and strictly filters
 * every packet through `LocalIface.reaches()` while trusting `LocalIface.channel`.
 */
class Discovery(
    private val beacons: () -> List<Beacon>,
    private val networkFor: (String) -> Network? = { null },
    private val onPeers: (List<Nearby>) -> Unit,
) {
    @Volatile private var running = false
    @Volatile private var thread: Thread? = null
    @Volatile private var activeSocket: DatagramSocket? = null
    private val random = SecureRandom()

    fun start() {
        if (thread?.isAlive == true && running) return
        running = true
        thread = Thread(::run, "lintel-discovery").apply { isDaemon = true; start() }
    }

    fun stop() {
        running = false
        thread = null
        val s = activeSocket
        activeSocket = null
        try {
            s?.close()
        } catch (_: IOException) {
            // Already closed.
        }
    }

    private fun run() {
        var retryMs = BIND_RETRY_MIN_MS
        while (running && thread === Thread.currentThread()) {
            val socket = try {
                DatagramSocket(null).apply {
                    reuseAddress = false
                    bind(InetSocketAddress(PORT))
                    soTimeout = 300
                }
            } catch (_: IOException) {
                // Retry on transient bind contention (e.g. rapid stop->start socket teardown).
                try {
                    Thread.sleep(retryMs)
                } catch (_: InterruptedException) {
                    return
                }
                retryMs = (retryMs * 2).coerceAtMost(BIND_RETRY_MAX_MS)
                continue
            }
            retryMs = BIND_RETRY_MIN_MS
            activeSocket = socket
            try {
                socket.use { loop(it) }
            } finally {
                if (activeSocket === socket) activeSocket = null
            }
        }
    }

    private fun loop(socket: DatagramSocket) {
        val ids = ConcurrentHashMap<String, ByteArray>()
        // The first half of every id, so that one phone in two networks shows up once.
        val family = ByteArray(8).also(random::nextBytes)
        val seen = LinkedHashMap<String, Pair<Nearby, Long>>(MAX_SEEN, 0.75f, true)
        val packet = DatagramPacket(ByteArray(64), 64)
        var rotated = now()
        var sent = 0L
        var lastPublish = 0L
        var published = emptyList<Nearby>()
        // A restart replaces the thread: the old one must not carry on beside it.
        while (running && thread === Thread.currentThread()) {
            val t = now()
            if (t - rotated >= ROTATE_MS) {
                ids.clear()
                random.nextBytes(family)
                rotated = t
            }
            if (t - sent >= INTERVAL_MS) {
                beacons().forEach { announce(it, ids, family) }
                sent = t
            }
            try {
                packet.length = 64
                socket.receive(packet)
                decode(packet, ids.values)?.let { peer ->
                    val t0 = seen[peer.id]?.first?.since ?: now()
                    seen[peer.id] = peer.copy(since = t0) to now()
                    while (seen.size > MAX_SEEN) {
                        val eldest = seen.entries.iterator()
                        if (eldest.hasNext()) {
                            eldest.next()
                            eldest.remove()
                        } else {
                            break
                        }
                    }
                }
            } catch (_: SocketTimeoutException) {
                // Time to announce or expire.
            } catch (_: IOException) {
                break
            }
            val after = now()
            seen.values.removeAll { after - it.second >= TTL_MS }
            if (after - lastPublish >= PUBLISH_MS) {
                val peers = seen.values.map { it.first }.sortedBy { it.id }
                if (peers != published) {
                    published = peers
                    onPeers(peers)
                }
                lastPublish = after
            }
        }
    }

    /** One id per listener, so that two beacons of one phone do not collide. */
    private fun announce(beacon: Beacon, ids: ConcurrentHashMap<String, ByteArray>, family: ByteArray) {
        val target = beacon.iface.broadcast ?: return
        val id = ids.getOrPut("${beacon.iface.name}:${beacon.port}") { ByteArray(16).also(random::nextBytes).also { family.copyInto(it) } }
        val data = ByteArray(LENGTH)
        MAGIC.copyInto(data)
        id.copyInto(data, 5)
        data[21] = (beacon.port ushr 8).toByte()
        data[22] = beacon.port.toByte()
        data[23] = beacon.iface.channel.toByte()
        try {
            DatagramSocket(InetSocketAddress(beacon.iface.address, 0)).use {
                networkFor(beacon.iface.name)?.bindSocket(it)
                it.broadcast = true
                it.send(DatagramPacket(data, data.size, target, PORT))
            }
        } catch (_: IOException) {
            // The interface went away.
        }
    }

    private fun decode(packet: DatagramPacket, own: Collection<ByteArray>): Nearby? {
        val d = packet.data
        if (packet.length != LENGTH || !d.copyOf(5).contentEquals(MAGIC)) return null
        val id = d.copyOfRange(5, 21)
        val port = ((d[21].toInt() and 0xff) shl 8) or (d[22].toInt() and 0xff)
        val claimedChannel = d[23].toInt()
        if (port == 0 || claimedChannel !in 1..3 || own.any { it.contentEquals(id) }) return null
        // Trust the local interface's channel, never the untrusted beacon byte.
        val iface = LocalNet.interfaces().firstOrNull { it.reaches(packet.address) } ?: return null
        val hex = id.joinToString("") { "%02x".format(it) }
        return Nearby("near-$hex", packet.address, port, iface.channel)
    }

    private fun now() = System.nanoTime() / 1_000_000

    private companion object {
        const val PORT = 48_723
        const val LENGTH = 24
        const val MAX_SEEN = 64
        const val PUBLISH_MS = 300L
        const val INTERVAL_MS = 1_000L
        /** Five beacons: one lost broadcast is not a device that left. */
        const val TTL_MS = 5_000L
        const val ROTATE_MS = 600_000L
        const val BIND_RETRY_MIN_MS = 150L
        const val BIND_RETRY_MAX_MS = 1_000L
        val MAGIC = "LNTL2".toByteArray(Charsets.US_ASCII)
    }
}
