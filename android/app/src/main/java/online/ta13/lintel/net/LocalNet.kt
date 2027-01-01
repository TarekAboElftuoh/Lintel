package online.ta13.lintel.net

import online.ta13.lintel.qr.QrPayload
import java.net.Inet4Address
import java.net.InetAddress
import java.net.NetworkInterface
import java.net.SocketException

/** [channel]: 1 Wi-Fi, 2 USB, 3 Wi-Fi Direct (protocol order). */
data class LocalIface(
    val name: String,
    val address: Inet4Address,
    val broadcast: InetAddress?,
    val prefix: Int,
    val channel: Int,
) {
    /** On-link: inside this interface's subnet, not our own address, and not subnet broadcast. */
    fun reaches(other: InetAddress): Boolean {
        if (other !is Inet4Address || other == address || other == broadcast || prefix !in 1..32) return false
        val a = address.address
        val b = other.address
        val match = (0 until prefix).all { bit ->
            val mask = 0x80 ushr (bit % 8)
            (a[bit / 8].toInt() and mask) == (b[bit / 8].toInt() and mask)
        }
        if (!match) return false
        if (prefix < 31) {
            val hostMask = (-1) ushr prefix
            val addrInt = ((b[0].toInt() and 0xff) shl 24) or ((b[1].toInt() and 0xff) shl 16) or
                ((b[2].toInt() and 0xff) shl 8) or (b[3].toInt() and 0xff)
            val host = addrInt and hostMask
            if (host == hostMask || host == 0) return false
        }
        return true
    }

    val hostPort: (Int) -> String
        get() = { port -> "${address.hostAddress}:$port" }
}

/**
 * §10's on-link and VPN checks, which `lintel-core` leaves to the caller. Only known
 * LAN, tethering and P2P interface names are used: never a tunnel or mobile data.
 * Results are cached briefly to avoid netlink scans on every received UDP packet.
 */
object LocalNet {
    private const val CACHE_MS = 2_500L
    private val cacheLock = Any()
    @Volatile private var cached: List<LocalIface> = emptyList()
    @Volatile private var cachedAtMs: Long = Long.MIN_VALUE

    fun interfaces(forceRefresh: Boolean = false): List<LocalIface> {
        val now = System.nanoTime() / 1_000_000L
        if (!forceRefresh && cachedAtMs != Long.MIN_VALUE && now - cachedAtMs < CACHE_MS) {
            return cached
        }
        return synchronized(cacheLock) {
            val freshNow = System.nanoTime() / 1_000_000L
            if (!forceRefresh && cachedAtMs != Long.MIN_VALUE && freshNow - cachedAtMs < CACHE_MS) {
                return cached
            }
            val list = scan()
            cached = list
            cachedAtMs = freshNow
            list
        }
    }

    private fun scan(): List<LocalIface> = try {
        NetworkInterface.getNetworkInterfaces()?.toList().orEmpty()
            .filter { it.isUp && !it.isLoopback && !it.isPointToPoint }
            .mapNotNull(::describe)
            .sortedBy { it.channel }
    } catch (_: SocketException) {
        emptyList()
    }

    private fun describe(face: NetworkInterface): LocalIface? {
        val channel = classify(face.name) ?: return null
        for (entry in face.interfaceAddresses) {
            val address = entry.address as? Inet4Address ?: continue
            if (!QrPayload.isLocal(address)) continue
            val prefix = entry.networkPrefixLength.toInt()
            val broadcast = entry.broadcast ?: directedBroadcast(address, prefix)
            return LocalIface(face.name, address, broadcast, prefix, channel)
        }
        return null
    }

    /** Fallback directed IPv4 subnet broadcast when Android leaves `InterfaceAddress.broadcast` null. */
    internal fun directedBroadcast(address: Inet4Address, prefix: Int): InetAddress? {
        if (prefix !in 1..30) return null
        val raw = address.address
        val ip = ((raw[0].toInt() and 0xff) shl 24) or ((raw[1].toInt() and 0xff) shl 16) or
            ((raw[2].toInt() and 0xff) shl 8) or (raw[3].toInt() and 0xff)
        val bcast = ip or (-1 ushr prefix)
        val bytes = byteArrayOf(
            (bcast ushr 24).toByte(), (bcast ushr 16).toByte(), (bcast ushr 8).toByte(), bcast.toByte(),
        )
        return InetAddress.getByAddress(bytes)
    }

    private fun classify(name: String): Int? {
        val n = name.lowercase()
        return when {
            n.startsWith("p2p") -> 3
            listOf("rndis", "usb", "ncm").any(n::startsWith) -> 2
            listOf("wlan", "swlan", "softap", "ap", "eth").any(n::startsWith) -> 1
            else -> null
        }
    }
}
