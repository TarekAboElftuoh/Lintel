package online.ta13.lintel.qr

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import java.nio.ByteBuffer
import java.nio.ByteOrder

class GoogleScannerTest {
    /** As `SafeParcelWriter` does: the size is not known before, so it follows `0xFFFF`. */
    private fun parcel(vararg fields: Pair<Int, ByteArray>): ByteArray {
        val size = fields.sumOf { it.second.size + 8 }
        return ByteBuffer.allocate(size + 8).order(ByteOrder.LITTLE_ENDIAN).apply {
            putInt((0xFFFF shl 16) or 20293).putInt(size)
            fields.forEach { (id, body) -> putInt((0xFFFF shl 16) or id).putInt(body.size).put(body) }
        }.array()
    }

    private fun counted(bytes: ByteArray): ByteArray = ByteBuffer.allocate(4 + (bytes.size + 3) / 4 * 4)
        .order(ByteOrder.LITTLE_ENDIAN).putInt(bytes.size).put(bytes).array()

    private val number = byteArrayOf(0, 1, 0, 0)

    @Test
    fun everyByteOfABinaryCodeComesThrough() {
        val code = ByteArray(131) { (it * 7).toByte() }
        assertArrayEquals(code, GoogleScanner.rawBytes(parcel(1 to number, 2 to counted(ByteArray(9)), 4 to counted(code), 6 to number)))
    }

    @Test
    fun aShortFieldCarriesItsSizeInItsHead() {
        val body = parcel(4 to counted(byteArrayOf(9, 8)))
        val short = ByteBuffer.allocate(16).order(ByteOrder.LITTLE_ENDIAN)
            .putInt((12 shl 16) or 20293).putInt((8 shl 16) or 4).put(body, 16, 8).array()
        assertArrayEquals(byteArrayOf(9, 8), GoogleScanner.rawBytes(short))
    }

    @Test
    fun anythingElseIsNoCode() {
        val whole = parcel(1 to number, 4 to counted(ByteArray(40) { 5 }))
        for (cut in 0 until whole.size) assertNull("cut at $cut", GoogleScanner.rawBytes(whole.copyOf(cut)))
        assertNull(GoogleScanner.rawBytes(parcel(1 to number)))
        assertNull(GoogleScanner.rawBytes(parcel(4 to byteArrayOf(-1, -1, -1, 127, 0, 0, 0, 0))))
        assertNull(GoogleScanner.rawBytes(parcel(4 to byteArrayOf(-1, -1, -1, -1, 0, 0, 0, 0))))
    }

    @Test
    fun onlyALocalPortalOpensInTheBrowser() {
        fun link(text: String) = portalLink(text.toByteArray())
        assertEquals("https://192.168.1.5:4443/#A7", link("https://192.168.1.5:4443/#A7"))
        for (bad in listOf("https://8.8.8.8:443/#a", "http://192.168.1.5:80/", "https://evil.example:443/#a",
            "https://192.168.1.5:4443/x", "https://192.168.1.5@evil.example:4443/", "https://300.1.1.1:1/", "hello")) assertNull(bad, link(bad))
    }
}
