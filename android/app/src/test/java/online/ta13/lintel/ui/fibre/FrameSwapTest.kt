package online.ta13.lintel.ui.fibre

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertSame
import org.junit.Test

class FrameSwapTest {
    private val swap = FrameSwap()
    private val state = FibreState().apply {
        place(StageSpec(0f, 100f, 1000f, 1400f, 1000f, 1200f, 3f, rtl = false, gathered = false, places = 1))
    }

    private fun write(phase: Float) {
        state.bundles[0].phase = phase
        swap.write(state)
    }

    private fun FibreInput.phase() = data[8]

    @Test
    fun theReaderGetsTheLatestFrameAndKeepsIt() {
        assertEquals("nothing to draw yet", 0, swap.read().strands)
        write(1f)
        write(2f)
        val seen = swap.read()
        assertEquals(2f, seen.phase(), 0f)
        assertSame("the same one until there is a newer", seen, swap.read())
        // The writer goes on, but never into the frame that is being drawn.
        for (i in 3..9) write(i.toFloat())
        assertEquals(2f, seen.phase(), 0f)
        assertNotSame(seen, swap.read())
        assertEquals(9f, swap.read().phase(), 0f)
    }

    @Test
    fun leftToRightMirrorsThePicture() {
        state.tether.endX[0] = 300f
        state.tether.endY[0] = 500f
        swap.write(state)
        val u = swap.read().data
        assertEquals(listOf(100f, 1500f, 3f), u.slice(0..2))
        assertEquals("flip", -1f, u[5], 0f)
        assertEquals(listOf(700f, 500f), u.slice(44..45))
    }
}
