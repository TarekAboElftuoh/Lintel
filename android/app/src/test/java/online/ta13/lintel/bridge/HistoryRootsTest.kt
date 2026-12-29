package online.ta13.lintel.bridge

import online.ta13.lintel.saf.SendFile
import org.junit.Assert.assertEquals
import org.junit.Test
import java.io.File

class HistoryRootsTest {
    private fun file(name: String, path: String?) = SendFile(name, 1, localFile = path?.let(::File))

    @Test
    fun whatWasPickedIsFoundAgain() {
        val sent = listOf(
            file("Trip/day 1/a.jpg", "/s/DCIM/Trip/day 1/a.jpg"),
            file("Trip/b.jpg", "/s/DCIM/Trip/b.jpg"),
            file("note.txt", "/s/note.txt"),
        )
        assertEquals(listOf("/s/DCIM/Trip", "/s/note.txt").map { File(it).path }, roots(sent))
        // A shared document has no path: this send cannot be repeated.
        assertEquals(emptyList<String>(), roots(sent + file("shared.pdf", null)))
    }
}
