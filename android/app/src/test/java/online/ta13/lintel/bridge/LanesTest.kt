package online.ta13.lintel.bridge

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Channel ids: 1 Wi-Fi, 2 USB, 3 Wi-Fi Direct, 4 Bluetooth. */
class LanesTest {
    private val wifi = Path(1, "10.0.0.2", "10.0.0.2:9")
    private val cable = Path(1, "10.0.0.3", "10.0.0.3:9")
    private val usb = Path(2, "192.168.42.10", "192.168.42.10:9")

    @Test
    fun usbIsDialedBesideWifiButNeverASecondWifi() {
        val links = LinkTable()
        assertEquals(listOf(wifi), links.wanted(listOf(wifi)))
        links.dialing(1, wifi)
        assertTrue("under way", links.wanted(listOf(wifi)).isEmpty())
        links.up(7, 1)
        links.ready(1, 7, wifi.host)
        assertEquals(listOf(usb), links.wanted(listOf(wifi, cable, usb)))
        links.up(8, 2)
        assertTrue(links.wanted(listOf(wifi, cable, usb)).isEmpty())
    }

    @Test
    fun aLostLaneIsTriedWhereItWasWhileAnotherLives() {
        val links = LinkTable()
        links.dialing(1, wifi)
        links.up(7, 1)
        links.ready(1, 7, wifi.host)
        links.up(8, 2)
        links.down(7, 1)
        assertEquals("no beacon needed", listOf(wifi), links.wanted(emptyList()))
        assertEquals("the known one, not a stranger", listOf(wifi), links.wanted(listOf(cable)))
        links.down(8, 2)
        assertTrue("alone, only beacons say who is here", links.wanted(emptyList()).isEmpty())
    }

    @Test
    fun onlyALaneDialedHereIsRenewed() {
        val links = LinkTable()
        links.up(7, 1)
        links.ready(3, 7, wifi.host)
        assertTrue("an accepted link is no stranger either", links.reaches(wifi.host))
        links.renew(7)
        assertTrue(links.wanted(emptyList()).isEmpty())
        links.dialing(4, usb)
        links.up(8, 2)
        links.ready(4, 8, usb.host)
        links.renew(8)
        assertEquals(listOf(usb), links.wanted(emptyList()))
        links.up(9, 2)
        links.down(8, 2)
        assertTrue("swapped", links.wanted(emptyList()).isEmpty())
    }

    private var now = 0L

    /** Seconds of the first hour at which [path] is dialed, each ending in [end]. */
    private fun dials(pacer: DialPacer, who: Who, path: (Int) -> Path = { wifi }, end: (Path) -> Unit) =
        (0 until 3600).filter { second ->
            now = second * 1000L
            path(second).let { p -> pacer.due(p, who).also { if (it) end(p) } }
        }

    @Test
    fun refusalsAreFewWhateverPortAndHoweverOftenTheAppIsReopened() {
        val moving = { second: Int -> wifi.copy(address = "${wifi.host}:${1000 + second}") }
        val stranger = DialPacer { now }
        assertEquals(12, dials(stranger, Who.GUESS, moving) { stranger.refused(it, Who.GUESS, silent = false) }.size)
        // Silence may have been counted there as well.
        val mute = DialPacer { now }
        assertEquals(12, dials(mute, Who.GUESS) { mute.refused(it, Who.GUESS, silent = true) }.size)
        // As after the PC has unpaired this phone.
        val former = DialPacer { now }
        assertEquals(12, dials(former, Who.KNOWN) { former.refused(it, Who.KNOWN, silent = false) }.size)
    }

    @Test
    fun aSendAddsOneTryAndNotThree() {
        now = 0L
        val pacer = DialPacer { now }
        repeat(3) { pacer.refused(wifi, Who.GUESS, silent = false) }
        assertFalse(pacer.due(wifi, Who.GUESS))
        pacer.nudge()
        assertTrue(pacer.due(wifi, Who.GUESS))
        pacer.refused(wifi, Who.GUESS, silent = false)
        now += 60_000L
        assertFalse("resting again", pacer.due(wifi, Who.GUESS))
    }

    @Test
    fun aShakyRadioOrALinkedDeviceNeverCausesALongRest() {
        val shaky = DialPacer { now }
        val at = dials(shaky, Who.KNOWN) { shaky.refused(it, Who.KNOWN, silent = true) }
        assertEquals(listOf(0, 1, 3, 7, 15, 23, 31), at.take(7))
        assertTrue(at.zipWithNext().all { (a, b) -> b - a <= 8 })
        val linked = DialPacer { now }
        val steady = dials(linked, Who.LINKED) { linked.refused(it, Who.LINKED, silent = false) }
        assertTrue(steady.zipWithNext().all { (a, b) -> b - a == 8 })
        shaky.answered(wifi)
        assertTrue(shaky.due(wifi, Who.KNOWN))
    }

    @Test
    fun theSameDeviceStaysKnownAfterItsSessionWasClosed() {
        val links = LinkTable()
        links.dialing(1, wifi)
        links.up(7, 1)
        links.ready(1, 7, wifi.host)
        assertEquals(Who.LINKED, links.who(wifi))
        links.clear()
        assertEquals(Who.KNOWN, links.who(wifi))
        assertEquals("known before strangers", listOf(usb, cable), links.also { it.ready(2, 9, usb.host) }.wanted(listOf(cable, usb)))
        links.forgetDevice()
        assertEquals(Who.GUESS, links.who(wifi))
    }

    @Test
    fun theBridgeSaysWhoIsBehindALinkAndWhoRefused() {
        val ready = byteArrayOf(1, 18, 0, 0, 0, 5, 0, 0, 0, 9, 0, 8) + "10.0.0.2".toByteArray()
        assertEquals(JniEvent.LinkReady(5, 9, "10.0.0.2"), JniEvent.decode(ready))
        val bluetooth = byteArrayOf(1, 18, 0, 0, 0, 5, 0, 0, 0, 9, 0, 0)
        assertEquals(JniEvent.LinkReady(5, 9, null), JniEvent.decode(bluetooth))
        assertEquals(JniEvent.Refused(5, true), JniEvent.decode(byteArrayOf(1, 22, 0, 0, 0, 5, 1)))
    }
}
