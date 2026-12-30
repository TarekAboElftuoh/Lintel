package online.ta13.lintel.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class UnpairTest {
    private val near = PeerDevice("a", paired = true, authenticatedName = "Desk", online = true)
    private val away = PeerDevice("b", paired = true, authenticatedName = "Old laptop", online = false)
    private val stranger = PeerDevice("c", paired = false)
    private val ui = LintelUiState(
        peers = listOf(near, away, stranger),
        selectedPeerId = "a",
        sheet = ActiveSheet.Settings,
    )

    @Test
    fun anySavedDeviceCanBeLetGoAlsoOneThatIsAway() {
        assertTrue(canUnpair(ui, near) && canUnpair(ui, away))
        assertFalse("there is nothing to undo", canUnpair(ui, stranger))
    }

    @Test
    fun theDeviceOfARunningTransferStaysTheOthersDoNot() {
        val busy = ui.copy(phase = TransferPhase.Active)
        assertFalse(canUnpair(busy, near))
        assertTrue(canUnpair(busy, away))
        assertTrue("once it is over", canUnpair(ui.copy(phase = TransferPhase.Done), near))
    }

    @Test
    fun aTransferThatLostEveryLinkKeepsItsDeviceToo() {
        val lost = ui.copy(phase = TransferPhase.Stalled, peers = listOf(near.copy(online = false), away))
        assertFalse(lost.peers.any { canUnpair(lost, it) })
    }

    @Test
    fun theSheetStaysOpenAndOnlyItsOwnChoiceIsLost() {
        // What the engine leaves behind: no sheet, no choice, one device fewer.
        val left = ui.copy(sheet = ActiveSheet.None, selectedPeerId = null, peers = listOf(near, stranger))
        val other = keptAfterUnpair(ui, left, "b")
        assertEquals("a", other.selectedPeerId)
        assertEquals(ActiveSheet.Settings, other.sheet)
        assertEquals(listOf(near, stranger), other.peers)
        assertNull(keptAfterUnpair(ui, left, "a").selectedPeerId)
    }
}
