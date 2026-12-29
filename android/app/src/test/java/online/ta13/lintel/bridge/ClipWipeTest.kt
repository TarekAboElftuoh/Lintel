package online.ta13.lintel.bridge

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Test

class ClipWipeTest {
    private fun clip() = JniEvent.Clip(1, byteArrayOf(1, 2, 3))

    @Test
    fun handledClipIsReadThenWiped() {
        val event = clip()
        var seen = 0
        deliver(event, true) { seen = event.bytes.sum() }
        assertEquals(6, seen)
        assertArrayEquals(ByteArray(3), event.bytes)
    }

    @Test
    fun stoppedSessionWipesWithoutHandling() {
        val event = clip()
        var handled = false
        deliver(event, false) { handled = true }
        assertEquals(false, handled)
        assertArrayEquals(ByteArray(3), event.bytes)
    }

    @Test
    fun throwingHandlerStillWipes() {
        val event = clip()
        runCatching { deliver(event, true) { error("boom") } }
        assertArrayEquals(ByteArray(3), event.bytes)
    }
}
