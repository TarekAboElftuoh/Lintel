package online.ta13.lintel.ui

import online.ta13.lintel.ui.fibre.RouteKind
import online.ta13.lintel.ui.theme.LintelMotion
import org.junit.Assert.assertEquals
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

    /** The line under an armed button runs out with the time it shows, never past its end. */
    @Test
    fun theLineRunsOutWithTheArmedTime() {
        val armed = LintelMotion.ARM_MS * 1_000_000
        assertEquals(1f, armLeft(0), 0f)
        assertEquals(0.5f, armLeft(armed / 2), 0.001f)
        assertEquals(0f, armLeft(armed), 0f)
        assertEquals(0f, armLeft(armed * 2), 0f)
    }

    /** The name waits for the last of six digits and the rest after it (sign-off M02). */
    @Test
    fun theNameComesAfterTheCodeHasLockedIn() = assertEquals(740, LOCK_TOTAL_MS)

    /** Before this side's answer the sheet offers the two answers and no way around them (D10). */
    @Test
    fun aCodeIsComparedOnlyUntilItIsAnswered() {
        val fresh = SasSession("", "482916", RouteKind.WIFI)
        assertEquals(true, fresh.comparing)
        assertEquals(false, fresh.copy(localMatched = true).comparing)
        assertEquals(false, fresh.copy(mutualMatched = true).comparing)
        assertEquals(false, fresh.copy(rejected = true).comparing)
    }
}
