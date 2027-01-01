package online.ta13.lintel.service

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class CopySignsTest {
    private fun tap(label: String, ours: List<String> = emptyList()) = CopySigns.of("com.any.app", true, listOf(label), ours)

    @Test
    fun theCardCountsFromTheSystemAlone() {
        assertEquals(CopySign.CARD, CopySigns.of("com.android.systemui", false, emptyList()))
        assertNull(CopySigns.of("com.any.app", false, listOf("Copy")))
        assertNull(CopySigns.of(null, false, emptyList()))
    }

    @Test
    fun aCopyButtonCountsInAnyApp() {
        for (label in listOf("Copy", "COPY", " Copy link ", "Copy image", "Cut", "نسخ", "نسخ الرابط", "قص", "انسخ")) {
            assertEquals(label, CopySign.BUTTON, tap(label))
        }
        assertEquals("by the phone's own word", CopySign.BUTTON, tap("Kopieren", listOf("Kopieren")))
    }

    @Test
    fun otherButtonsDoNot() {
        for (label in listOf("", "Copyright", "Paste", "Cute cats", "قصة", "Send", "Copy that, see you tomorrow at the station then")) {
            assertNull(label, tap(label))
        }
        assertNull("a word the phone lacks", tap("Send", listOf("")))
    }
}
