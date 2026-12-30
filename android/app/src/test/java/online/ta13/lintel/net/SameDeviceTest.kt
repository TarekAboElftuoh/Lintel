package online.ta13.lintel.net

import org.junit.Assert.assertEquals
import org.junit.Test
import java.net.InetAddress

class SameDeviceTest {
    private fun heard(id: String, ip: String, port: Int, channel: Int = 1, since: Long = 0L) =
        Nearby("near-" + id.padEnd(32, '0'), InetAddress.getByName(ip), port, channel, since)

    /** The bug: "6-digit code" listed one PC once for each of its networks. */
    @Test
    fun aPcOnCableAndWifiIsOneRow() {
        val pc = listOf(heard("a1", "192.168.1.5", 5000), heard("b2", "192.168.1.9", 5000), heard("c3", "10.0.0.2", 5000))
        assertEquals(1, oneEach(pc).size)
    }

    @Test
    fun aRestartedDeviceIsOneRowAndTheNewOneIsDialed() {
        val twice = listOf(heard("a1", "192.168.1.5", 5000, since = 1), heard("b2", "192.168.1.5", 6000, since = 2))
        assertEquals(listOf(6000), oneEach(twice).map { it.port })
        assertEquals(listOf(6000), oneEach(twice.reversed()).map { it.port })
    }

    @Test
    fun onePhoneOnTwoNetworksSharesHalfItsId() {
        val family = "0123456789abcdef"
        val phone = listOf(heard(family + "11", "192.168.1.7", 4000, 1), heard(family + "22", "192.168.42.129", 4100, 2))
        assertEquals(listOf(1), oneEach(phone).map { it.channel })
    }

    @Test
    fun twoDevicesStayTwoAndKeepTheirOrder() {
        val two = listOf(heard("b", "192.168.1.8", 7000, since = 5), heard("a", "192.168.1.7", 4000, since = 9))
        assertEquals(listOf(7000, 4000), oneEach(two).map { it.port })
        assertEquals(listOf(7000, 4000), oneEach(two.reversed()).map { it.port })
        assertEquals(emptyList<Nearby>(), oneEach(emptyList()))
    }
}
