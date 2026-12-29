package online.ta13.lintel.store

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File

class HistoryStoreTest {
    @get:Rule val folder = TemporaryFolder()

    private fun entry(title: String) =
        HistoryEntry(0, "p-1", "مكتب", title, 2, 742_000_000, received = false, at = 5, paths = listOf("/a/$title"))

    @Test
    fun newestFirstAndStillThereNextTime() {
        val file = File(folder.root, "history.bin")
        HistoryStore(file).apply { add(entry("one")); add(entry("صور.zip")) }
        val again = HistoryStore(file)
        assertEquals(listOf("صور.zip", "one"), again.entries().map { it.title })
        assertEquals(entry("one").copy(id = 1), again.get(1))
        again.clear()
        assertFalse(file.exists())
        assertTrue(HistoryStore(file).entries().isEmpty())
    }

    @Test
    fun boundedAndDamageOnlyEmptiesIt() {
        val file = File(folder.root, "history.bin")
        val store = HistoryStore(file)
        repeat(HistoryStore.MAX + 5) { store.add(entry("$it")) }
        assertEquals(HistoryStore.MAX, HistoryStore(file).entries().size)
        assertEquals(HistoryStore.MAX, store.entries().map { it.id }.distinct().size)
        file.writeBytes(file.readBytes().copyOf(40))
        assertTrue(HistoryStore(file).entries().isEmpty())
    }
}
