package online.ta13.lintel.qr

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertNull
import org.junit.Test

class PairingLinkTest {
    @Test
    fun thePcsTextGivesItsBytesBack() {
        for ((text, raw) in listOf("MY" to "f", "MZXQ" to "fo", "MZXW6YQ" to "foob", "MZXW6YTBOI" to "foobar")) {
            assertArrayEquals(raw.toByteArray(), PairingLink.payload("lintel://$text"))
            assertArrayEquals("as a browser hands it on", raw.toByteArray(), PairingLink.payload("LINTEL://${text.lowercase()}/"))
        }
    }

    @Test
    fun anythingElseIsNoCode() {
        for (bad in listOf("", "lintel://", "lintel:MY", "https://MY", "lintel://M1", "lintel://M Y", "lintel://MZ", "lintel://M", "lintel://" + "A".repeat(2_000))) {
            assertNull(bad, PairingLink.payload(bad))
        }
    }
}
