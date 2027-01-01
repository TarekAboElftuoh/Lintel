package online.ta13.lintel.bridge

import org.junit.Assert.assertEquals
import org.junit.Test

/** A screenshot is far larger than any text: the text limit must not empty it. */
class ClipLimitTest {
    private fun arrives(kind: Int, size: Int): Int {
        val event = ByteArray(3 + size).also { it[0] = 1; it[1] = 12; it[2] = kind.toByte() }
        return (JniEvent.decode(event) as JniEvent.Clip).bytes.size
    }

    @Test
    fun aPictureLargerThanAnyTextArrivesWhole() = assertEquals(3 shl 20, arrives(2, 3 shl 20))

    @Test
    fun whatIsTooLargeForItsKindArrivesEmpty() {
        assertEquals(128 shl 10, arrives(1, 128 shl 10))
        assertEquals(0, arrives(1, (128 shl 10) + 1))
        assertEquals(0, arrives(2, (16 shl 20) + 1))
        assertEquals(0, arrives(9, 1))
    }
}
