package online.ta13.lintel.bridge

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Channel ids: 1 Wi-Fi, 2 USB, 3 Wi-Fi Direct, 4 Bluetooth. */
class LinkTableTest {
    @Test
    fun noLinksOrBluetoothAloneIsNotIp() {
        val links = LinkTable()
        assertFalse(links.hasIpLink())
        links.up(1, 4)
        assertFalse(links.hasIpLink())
    }

    @Test
    fun everyIpChannelCounts() {
        for (channel in 1..3) {
            val links = LinkTable()
            links.up(1, channel)
            assertTrue("channel $channel", links.hasIpLink())
        }
    }

    @Test
    fun losingIpBesideBluetoothAsksForItAgain() {
        val links = LinkTable()
        links.up(1, 4)
        links.up(2, 1)
        assertTrue(links.hasIpLink())
        links.down(2, 1)
        assertFalse(links.hasIpLink())
        assertTrue(links.isNotEmpty())
    }
}
