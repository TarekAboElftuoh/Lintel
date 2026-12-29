package online.ta13.lintel.ui

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ArmGuardTest {
    private var now = 10_000L
    private val guard = ArmGuard { now }

    private fun tapAfter(ms: Long): Boolean {
        now += ms
        return guard.tap()
    }

    @Test
    fun oneTapOrADoubleTapNeverConfirms() {
        assertFalse(tapAfter(0))
        assertFalse(tapAfter(120))
        assertFalse(tapAfter(120))
        assertTrue("a second, separate tap does", tapAfter(300))
        assertFalse("and the next one starts over", tapAfter(500))
    }

    @Test
    fun anOldTapIsForgotten() {
        assertFalse(tapAfter(0))
        assertFalse(tapAfter(3_000))
        guard.disarm()
        assertFalse(tapAfter(1_000))
    }
}
