package online.ta13.lintel.bridge

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.net.InetAddress

class HotPlugTest {
    @Test
    fun setPathsAndDialBoundEncodeExpectedWireLayout() {
        val ip = InetAddress.getByName("192.168.42.5").address
        val p = AdvertisedPath(channel = 2, ipBytes = ip, prefix = 24, port = 49152)
        assertFalse("toString must never leak IP", p.toString().contains("192.168"))
        val bytes = JniCodec.setPaths(listOf(p))
        assertEquals(1, bytes[0].toInt())
        assertEquals(21, bytes[1].toInt())
        assertEquals(1, bytes[2].toInt())
        assertEquals(2, bytes[3].toInt())
        assertEquals(4, bytes[4].toInt())
        assertEquals(24, bytes[9].toInt())
        assertEquals(0xC0, bytes[10].toInt() and 0xff)
        assertEquals(0x00, bytes[11].toInt() and 0xff)

        val dial = JniCodec.dialBound(7, 1, "192.168.1.10:49152", "192.168.1.2", 0x1122334455667788L)
        assertEquals(1, dial[0].toInt())
        assertEquals(22, dial[1].toInt())
        assertEquals(0x88, dial.last().toInt() and 0xff)
    }

    @Test
    fun peerPathsEventDecodesValidAndRejectsMalformed() {
        val payload = byteArrayOf(
            1, 23, 1, // version, tag 23, count=1
            2, 4, 192.toByte(), 168.toByte(), 42, 9, 24, 0xC0.toByte(), 0x01,
        )
        val decoded = JniEvent.decode(payload) as JniEvent.PeerPaths
        assertEquals(1, decoded.paths.size)
        val entry = decoded.paths[0]
        assertEquals(PeerPath(2, "192.168.42.9", 24, 49153), entry)
        assertFalse("PeerPath.toString must omit host", entry.toString().contains("192.168"))

        // Empty list valid.
        assertEquals(JniEvent.PeerPaths(emptyList()), JniEvent.decode(byteArrayOf(1, 23, 0)))

        // Bad count (>8), Bluetooth channel (4), bad family (5), prefix 0, port 0, trailing byte.
        assertNull(JniEvent.decode(byteArrayOf(1, 23, 9)))
        assertNull(JniEvent.decode(byteArrayOf(1, 23, 1, 4, 4, 10, 0, 0, 1, 24, 0, 80)))
        assertNull(JniEvent.decode(byteArrayOf(1, 23, 1, 1, 5, 10, 0, 0, 1, 24, 0, 80)))
        assertNull(JniEvent.decode(byteArrayOf(1, 23, 1, 1, 4, 10, 0, 0, 1, 0, 0, 80)))
        assertNull(JniEvent.decode(byteArrayOf(1, 23, 1, 1, 4, 10, 0, 0, 1, 24, 0, 0)))
        assertNull(JniEvent.decode(byteArrayOf(1, 23, 0, 0)))
    }

    @Test
    fun linkTableTracksLocalInterfaceForImmediateDropAndEncryptedPaths() {
        val links = LinkTable()
        val usbPath = Path(2, "192.168.42.20", "192.168.42.20:49152", sourceIp = "192.168.42.1")
        // Accepted Wi-Fi link on local 192.168.1.5.
        links.up(10, 1)
        links.ready(1, 10, "192.168.1.20", localIp = "192.168.1.5")

        // Authenticated PATHS marks host as KNOWN/LINKED, never GUESS.
        assertFalse(links.peerHasPaths)
        links.setPeerPaths(listOf(usbPath))
        assertTrue(links.peerHasPaths)
        assertEquals(Who.LINKED, links.who(usbPath))

        // Dialed USB link binds to local 192.168.42.1.
        links.dialing(2, usbPath)
        links.up(11, 2)
        links.ready(2, 11, usbPath.host)

        // When USB vanishes, only link 11 is flagged for immediate dropLink.
        assertEquals(listOf(11), links.linksOnGoneInterfaces(setOf("192.168.1.5")))
        links.down(11, 2)
        assertTrue(links.linksOnGoneInterfaces(setOf("192.168.1.5")).isEmpty())

        links.forgetDevice()
        assertFalse(links.peerHasPaths)
        assertTrue(links.peerPaths().isEmpty())
    }

    @Test
    fun qrPairBoundEncodesExpectedWireLayout() {
        val bytes = JniCodec.qrPairBound(
            request = 9,
            channel = 1,
            addr = "192.168.100.2:14970",
            pcStatic = ByteArray(32) { 0x11 },
            psk = ByteArray(32) { 0x22 },
            sourceIp = "192.168.100.5",
            netHandle = 0x0102030405060708L,
        )
        assertEquals(1, bytes[0].toInt())
        assertEquals(25, bytes[1].toInt())
        assertEquals(0x08, bytes.last().toInt() and 0xff)
    }

    @Test
    fun localNetDirectedBroadcastFallbackComputesSubnetBroadcast() {
        val ip = InetAddress.getByName("192.168.100.5") as java.net.Inet4Address
        assertEquals("192.168.100.255", online.ta13.lintel.net.LocalNet.directedBroadcast(ip, 24)?.hostAddress)
        val ip20 = InetAddress.getByName("172.26.144.1") as java.net.Inet4Address
        assertEquals("172.26.159.255", online.ta13.lintel.net.LocalNet.directedBroadcast(ip20, 20)?.hostAddress)
        assertNull(online.ta13.lintel.net.LocalNet.directedBroadcast(ip, 31))
        assertNull(online.ta13.lintel.net.LocalNet.directedBroadcast(ip, 32))
    }

    @Test
    fun discoverySurvivesRapidStopStartCycles() {
        val discovery = online.ta13.lintel.net.Discovery(beacons = { emptyList() }, onPeers = {})
        try {
            repeat(5) {
                discovery.start()
                Thread.sleep(40)
                discovery.stop()
            }
            discovery.start()
            Thread.sleep(80)
        } finally {
            discovery.stop()
        }
    }
}
