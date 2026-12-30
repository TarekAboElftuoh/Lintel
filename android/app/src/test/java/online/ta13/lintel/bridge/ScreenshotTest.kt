package online.ta13.lintel.bridge

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ScreenshotTest {
    @Test
    fun onlyTheScreenshotsFolderCounts() {
        for (yes in listOf("Pictures/Screenshots/", "DCIM/Screenshots/", "/storage/emulated/0/Pictures/Screenshots/a.png", "DCIM/Screen Shots/")) {
            assertTrue(yes, ScreenshotSync.isScreenshot(yes))
        }
        for (no in listOf(null, "", "DCIM/Camera/", "Pictures/Lintel/", "/storage/emulated/0/Download/screenshot.png")) {
            assertFalse("$no", ScreenshotSync.isScreenshot(no))
        }
    }

    @Test
    fun aPngIsKnownByItsFirstBytes() {
        val head = byteArrayOf(0x89.toByte(), 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A)
        assertTrue(ScreenshotSync.isPng(head + 1))
        assertFalse(ScreenshotSync.isPng(head))
        assertFalse(ScreenshotSync.isPng(byteArrayOf(-1, -40, -1, 0, 0, 0, 0, 0, 0)))
    }

    @Test
    fun aPictureBehindItsPreviewIsKnownByItsLaterName() {
        val name = "Screenshot_2026-12-30_b7.jpg"
        assertTrue(ScreenshotFolders.isPicture(".pending-1799248407-$name") && ScreenshotFolders.isPicture(name))
        org.junit.Assert.assertEquals(name, ScreenshotFolders.finalName(".pending-1799248407-$name"))
        assertFalse(ScreenshotFolders.isPicture(".trashed-1799248407-$name"))
        assertFalse(ScreenshotFolders.isPicture("a.mp4"))
    }

    @Test
    fun aHalfWrittenPictureWaits() {
        val file = java.io.File.createTempFile("shot", ".jpg")
        try {
            file.writeBytes(ByteArray(50) + byteArrayOf(-1, 0xD9.toByte()))
            assertTrue(ScreenshotFolders.isWhole(file))
            file.writeBytes(ByteArray(50))
            assertFalse(ScreenshotFolders.isWhole(file))
            file.writeBytes(ByteArray(50) + "IEND".toByteArray() + ByteArray(4))
            assertTrue(ScreenshotFolders.isWhole(file))
        } finally {
            file.delete()
        }
    }
}
