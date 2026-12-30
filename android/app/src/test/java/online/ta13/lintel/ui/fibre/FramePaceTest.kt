package online.ta13.lintel.ui.fibre

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class FramePaceTest {
    /** Frames drawn in ten seconds of a display at [hz], whose clock jitters a little. */
    private fun fps(hz: Float, believed: Float = hz, most: Float = FramePace.MOST): Int {
        val refreshes = FramePace.refreshesPerFrame(believed, most)
        var last = 0L
        var drawn = 0
        for (i in 1..(hz * 10).toInt()) {
            val now = (i * 1e9 / hz).toLong() + if (i % 2 == 0) 400_000 else -400_000
            if (last != 0L && !FramePace.due(now, last, believed, refreshes)) continue
            last = now
            drawn++
        }
        return (drawn + 5) / 10
    }

    @Test
    fun aDisplayGetsItsOwnRateOrAWholePartOfIt() {
        val shown = listOf(60f, 90f, 120f, 144f, 165f, 240f).map { fps(it) }
        assertEquals(listOf(60, 90, 120, 72, 83, 120), shown)
        assertEquals("a 120 Hz display that runs a little fast", 1, FramePace.refreshesPerFrame(120.5f))
    }

    @Test
    fun aDisplayThatSlowsDownUnaskedLosesNoFrame() = assertEquals(60, fps(60f, believed = 120f))

    @Test
    fun aCalmDisplayGoesDownTo60AndNoLower() {
        assertEquals(60f, FramePace.calmWish(listOf(48f, 60f, 90f, 120f)), 0f)
        assertEquals("some call it 59.94", 59.94f, FramePace.calmWish(listOf(59.94f, 119.88f)), 0f)
        assertEquals(120f, FramePace.calmWish(listOf(120f)), 0f)
        assertEquals("never more than when it moves", 72f, FramePace.calmWish(listOf(144f)), 0f)
        assertEquals(0f, FramePace.calmWish(emptyList()), 0f)
    }

    @Test
    fun theCanvasStaysAt60() {
        assertEquals(listOf(60, 45, 60), listOf(60f, 90f, 120f).map { fps(it, most = FramePace.MOST_CANVAS) })
    }

    @Test
    fun aPhoneWithSeveralModesIsAskedForTheBestEvenOne() {
        assertEquals(120f, FramePace.wish(listOf(60f, 90f, 120f, 144f)), 0f)
        assertEquals(90f, FramePace.wish(listOf(60f, 90f)), 0f)
        assertEquals(72f, FramePace.wish(listOf(60f, 144f)), 0f)
        assertEquals(0f, FramePace.wish(emptyList()), 0f)
    }
}

class FibreLoadTest {
    private val load = FibreLoad().apply { on(listOf(60f, 120f)) }
    private var now = 1L

    private fun frames(count: Int, late: (Int) -> Boolean) = repeat(count) {
        now += 8_333_333L
        load.note(late(it), now)
    }

    @Test
    fun strandsGiveWayFirstThenTheRateAndBothComeBack() {
        frames(29) { true }
        assertEquals(0, load.tier)
        frames(1) { true }
        assertEquals(1, load.tier)
        frames(30) { true }
        assertEquals(2 to 120f, load.tier to load.ceiling)
        frames(30) { true }
        assertEquals("120 of a 120 Hz display is followed by 60", 2 to 60, load.tier to rate(120f))
        frames(60) { true }
        assertEquals("and no lower than 30", 2 to 30, load.tier to rate(120f))
        frames(4 * 2_410) { false }
        assertEquals(0 to 120f, load.tier to load.ceiling)
    }

    @Test
    fun aLateFrameNowAndThenChangesNothing() {
        frames(5_000) { it % 5 == 0 }
        assertEquals(0, load.tier)
        frames(500) { it % 2 == 0 }
        assertTrue("every other one does", load.tier > 0)
    }

    @Test
    fun aHotPhoneDrawsLessUntilItIsCool() {
        load.heat(2)
        assertEquals(1 to 60f, load.tier to load.ceiling)
        load.heat(4)
        assertEquals(2 to 30f, load.tier to load.ceiling)
        load.heat(0)
        assertEquals(0 to 120f, load.tier to load.ceiling)
    }

    @Test
    fun aWeakPhoneStaysAt60() {
        val weak = FibreLoad().apply { weak = true; on(listOf(120f)) }
        assertEquals(60f, weak.ceiling, 0f)
    }

    @Test
    fun everyDisplayStepsDownThroughItsOwnRates() {
        fun steps(vararg modes: Float) = modes.toList().let { all -> FramePace.ceilings(all).map { FramePace.wish(all, it).toInt() } }
        assertEquals("never 120 or 90 at 60 Hz", listOf(60, 30), steps(60f))
        assertEquals(listOf(90, 45, 30), steps(90f))
        assertEquals(listOf(120, 60, 30), steps(120f))
        assertEquals(listOf(72, 48, 28), steps(144f))
        assertEquals("a real 90 where the display has one", listOf(120, 90, 60, 30), steps(60f, 90f, 120f))
    }

    @Test
    fun aDisplayThatCalmsDownKeepsTheLoadLevel() {
        frames(120) { true }
        val before = load.ceiling
        load.on(listOf(60f, 120f))
        assertEquals(before, load.ceiling, 0f)
    }

    private fun rate(hz: Float) = (hz / FramePace.refreshesPerFrame(hz, load.ceiling)).toInt()
}
