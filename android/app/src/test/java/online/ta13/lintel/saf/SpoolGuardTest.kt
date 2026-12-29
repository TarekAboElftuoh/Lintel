package online.ta13.lintel.saf

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.nio.file.Files

class SpoolGuardTest {
    @Test
    fun receiveWriterRejectsIncomingSpoolCaseInsensitively() {
        for (bad in listOf(".incoming/a.bin", ".INCOMING/a.bin", ".Incoming/sub/b.bin", ".incoming")) {
            assertThrows(IllegalArgumentException::class.java) {
                validateReceiveParts(bad)
            }
        }
        assertEquals(listOf("docs", "report.pdf"), validateReceiveParts("docs/report.pdf"))
        assertEquals(listOf("sub", ".incoming", "ok.txt"), validateReceiveParts("sub/.incoming/ok.txt"))
    }

    @Test
    fun localBrowserSkipsSpoolAtTopLevelAndNestedCaseInsensitively() {
        assertTrue(LocalBrowser.isSpoolName(".incoming"))
        assertTrue(LocalBrowser.isSpoolName(".INCOMING"))
        assertFalse(LocalBrowser.isSpoolName("incoming"))

        val root = Files.createTempDirectory("lintel-spool-guard").toFile()
        try {
            val topLower = File(root, ".incoming").apply { mkdirs() }
            File(topLower, "secret1.tmp").writeText("a")
            val topUpper = File(root, ".INCOMING").apply { mkdirs() }
            File(topUpper, "secret2.tmp").writeText("b")

            val folder = File(root, "Lintel").apply { mkdirs() }
            File(folder, "keep.txt").writeText("ok")
            val nestedLower = File(folder, ".incoming").apply { mkdirs() }
            File(nestedLower, "nested1.tmp").writeText("c")
            val nestedUpper = File(folder, ".INCOMING").apply { mkdirs() }
            File(nestedUpper, "nested2.tmp").writeText("d")

            val collected = LocalBrowser.collectFiltered(
                selected = listOf(topLower, topUpper, folder),
                limit = 100,
                skip = { false },
            )
            assertEquals(listOf("Lintel/keep.txt"), collected.map { it.name })
        } finally {
            root.deleteRecursively()
        }
    }
}
