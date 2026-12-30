package online.ta13.lintel.bridge

import org.junit.Assert.assertEquals
import org.junit.Test
import java.io.File

class InitOrderTest {
    /**
     * The controller's `init` opens the last device and starts to listen. Kotlin fills
     * properties from top to bottom: one below `init` is still null then, and the app
     * would end as it starts, for everyone who has paired a device.
     */
    @Test
    fun nothingIsFilledAfterInit() {
        val source = File("src/main/java/online/ta13/lintel/bridge/EngineController.kt").readText()
        val after = source.substringAfter("\n    init {").substringBefore("companion object")
        val filled = Regex("""(?m)^    (?:@\w+ )?(?:private |internal )?(?:val|var) .*=.*$""").findAll(after).map { it.value.trim() }.toList()
        assertEquals(emptyList<String>(), filled)
    }
}
