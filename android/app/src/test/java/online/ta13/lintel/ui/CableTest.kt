package online.ta13.lintel.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import online.ta13.lintel.bridge.primaryFolder
import java.io.File

class CableTest {
    @Test
    fun theCableSaysWhatIsMissing() {
        assertEquals(Cable.None, cableOf(connected = false, adb = true, tethered = false))
        assertEquals(Cable.Idle, cableOf(connected = true, adb = false, tethered = false))
        assertEquals(Cable.Ready, cableOf(connected = true, adb = true, tethered = false))
        assertEquals(Cable.Ready, cableOf(connected = true, adb = false, tethered = true))
    }

    @Test
    fun onlyAPlainPathOnThePhonesOwnStorageIsWrittenDirectly() {
        val root = File("/storage/emulated/0")
        assertEquals(File(root, "Docs/In"), primaryFolder("primary:Docs/In", root))
        for (other in listOf("1A2B-3C4D:Docs", "primary:", "primary:../x", "primary:a//b", "home")) {
            assertNull(other, primaryFolder(other, root))
        }
    }
}
