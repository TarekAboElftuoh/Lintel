package online.ta13.lintel.bridge

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ClipGuardTest {
    private val text = "same words".toByteArray()

    @Test
    fun anEchoIsKnownButALaterCopyIsNew() {
        val guard = ClipGuard()
        assertFalse(guard.knows("pc", text, now = 1))
        guard.remember("pc", text, now = 1)
        assertTrue(guard.knows("pc", text, now = 4_000_000_000))
        assertFalse(guard.knows("other", text, now = 4_000_000_000))
        assertFalse(guard.knows("pc", text, now = 6_000_000_000))
    }

    @Test
    fun eachCopyGoesOnceAndOnlyAfterTheConsent() {
        val now = 1_000_000L
        assertTrue(ClipGuard.isNew(at = now - 10, consent = 1, sent = 0, now = now))
        assertFalse("sent already", ClipGuard.isNew(at = now - 10, consent = 1, sent = now - 10, now = now))
        assertTrue("the same words, copied again", ClipGuard.isNew(at = now, consent = 1, sent = now - 10, now = now))
        assertFalse("before the consent", ClipGuard.isNew(at = now - 10, consent = now, sent = 0, now = now))
        assertFalse("too old", ClipGuard.isNew(at = now - 300_000, consent = 1, sent = 0, now = now))
    }
}
