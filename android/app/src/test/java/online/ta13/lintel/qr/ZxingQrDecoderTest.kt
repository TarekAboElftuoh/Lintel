package online.ta13.lintel.qr

import com.google.zxing.BarcodeFormat
import com.google.zxing.EncodeHintType
import com.google.zxing.qrcode.QRCodeWriter
import com.google.zxing.qrcode.decoder.ErrorCorrectionLevel
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.ByteArrayOutputStream
import java.io.File
import java.net.InetAddress
import java.nio.file.Files

/** Round-trip tests for protocol §3 raw Byte-Mode QR encoding/decoding via ZXing. */
class ZxingQrDecoderTest {
    @Test
    fun defaultDecoderIsZxing() {
        assertSame(ZxingQrDecoder, QrDecoders.current)
    }

    @Test
    fun roundTripsProtocolSection3BinaryPayload() {
        val pcStatic = ByteArray(32) { i -> (0x80 + i * 3).toByte() }
        val psk = ByteArray(32) { i ->
            when (i) {
                0 -> 0x00
                1 -> 0xfe.toByte()
                2 -> 0xff.toByte()
                3 -> 0xc0.toByte()
                4 -> 0xaf.toByte()
                else -> (0xf0 - i).toByte()
            }
        }
        val ipv4 = InetAddress.getByAddress(byteArrayOf(192.toByte(), 168.toByte(), 1, 42))
        val ula = InetAddress.getByAddress(
            byteArrayOf(
                0xfd.toByte(), 0x12, 0x34, 0x56, 0x78, 0x9a.toByte(), 0, 0,
                0, 0, 0, 0, 0, 0, 0, 1,
            ),
        )
        val raw = buildSection3Payload(
            pcStatic = pcStatic,
            psk = psk,
            addresses = listOf(ipv4 to 47471, ula to 47472),
            ssid = "Lintel-Direct",
            passphrase = "0123456789abcdef",
        )

        val (argb, size) = renderByteModeQr(raw, size = 320, inverted = false)
        val decoded = ZxingQrDecoder.decode(argb, size, size)
        assertNotNull("Expected Byte-Mode QR to decode", decoded)
        assertArrayEquals(raw, decoded)

        val parsed = QrPayload.parse(decoded!!)
        assertEquals("Lintel-Direct" to "0123456789abcdef", parsed!!.network)
        decoded.fill(0)
        assertNotNull("Expected valid protocol §3 payload", parsed)
        assertArrayEquals(pcStatic, parsed!!.pcStatic)
        assertArrayEquals(psk, parsed.psk)
        assertEquals(listOf(ipv4 to 47471, ula to 47472), parsed.addresses)

        parsed.wipe()
        assertTrue(parsed.pcStatic.all { it == 0.toByte() })
        assertTrue(parsed.psk.all { it == 0.toByte() })
    }

    /** A screen seen through a camera: a small code among noise, its pixels split by a dark grid. */
    @Test
    fun findsASmallCodeInAGrainyPhoto() {
        val raw = ByteArray(100) { (it * 7 + 1).toByte() }
        val (code, size) = renderByteModeQr(raw, size = 360, inverted = false)
        val (w, h) = 1600 to 1200
        val noise = java.util.Random(4)
        val photo = IntArray(w * h) { i ->
            val x = i % w - (w - size) / 2
            val y = i / w - (h - size) / 2
            val inside = x in 0 until size && y in 0 until size
            val light = if (inside) (if (code[y * size + x] and 0xff > 128) 190 else 40) - (if (x % 3 == 0 || y % 3 == 0) 45 else 0) else 90
            val grey = (light + noise.nextInt(61) - 30).coerceIn(0, 255)
            (0xff shl 24) or (grey shl 16) or (grey shl 8) or grey
        }
        assertArrayEquals(raw, ZxingQrDecoder.decode(photo, w, h))
    }

    @Test
    fun decodesInvertedLightOnDarkQr() {
        val pcStatic = ByteArray(32) { (it + 1).toByte() }
        val psk = ByteArray(32) { (0xa0 + it).toByte() }
        val ipv4 = InetAddress.getByAddress(byteArrayOf(10, 0, 0, 5))
        val raw = buildSection3Payload(pcStatic, psk, listOf(ipv4 to 55000))

        val (argb, size) = renderByteModeQr(raw, size = 320, inverted = true)
        val decoded = ZxingQrDecoder.decode(argb, size, size)
        assertNotNull("Expected inverted Byte-Mode QR to decode", decoded)
        assertArrayEquals(raw, decoded)
    }

    @Test
    fun rejectsNumericOnlyQrWithoutByteSegments() {
        val matrix = QRCodeWriter().encode(
            "12345678901234567890",
            BarcodeFormat.QR_CODE,
            240,
            240,
            mapOf(EncodeHintType.MARGIN to 4),
        )
        val argb = toArgb(matrix, inverted = false)
        assertNull(ZxingQrDecoder.decode(argb, matrix.width, matrix.height))
    }

    @Test
    fun rejectsInvalidDimensionsAndOversizedBuffersGracefully() {
        assertNull(ZxingQrDecoder.decode(IntArray(0), 0, 0))
        assertNull(ZxingQrDecoder.decode(IntArray(4), 10, 10))
        assertTrue(ZxingQrDecoder.isValidBitmapSize(2048, 2048))
        assertFalse(ZxingQrDecoder.isValidBitmapSize(2049, 2048))
        assertFalse(ZxingQrDecoder.isValidBitmapSize(0, 100))
        assertFalse(ZxingQrDecoder.isValidBitmapSize(100_000, 100_000))
    }

    @Test
    fun sweepCaptureCacheDeletesStaleFilesAndKeepsActive() {
        val root = Files.createTempDirectory("lintel-qr-test").toFile()
        try {
            val qrDir = File(root, "qr").apply { mkdirs() }
            val stale = File(qrDir, "capture_old.jpg").apply { writeBytes(byteArrayOf(1, 2)) }
            val keep = File(qrDir, "capture_active.jpg").apply { writeBytes(byteArrayOf(3, 4)) }

            ZxingQrDecoder.sweepCaptureCache(root, keepPath = keep.absolutePath)
            assertFalse(stale.exists())
            assertTrue(keep.exists())

            ZxingQrDecoder.sweepCaptureCache(root)
            assertFalse(keep.exists())
        } finally {
            root.deleteRecursively()
        }
    }

    private fun buildSection3Payload(
        pcStatic: ByteArray,
        psk: ByteArray,
        addresses: List<Pair<InetAddress, Int>>,
        ssid: String = "",
        passphrase: String = "",
    ): ByteArray {
        val out = ByteArrayOutputStream()
        out.write(1) // version
        out.write(pcStatic)
        out.write(psk)
        out.write(0) // flags
        out.write(addresses.size)
        for ((addr, port) in addresses) {
            val bytes = addr.address
            out.write(if (bytes.size == 4) 4 else 6)
            out.write(bytes)
            out.write((port ushr 8) and 0xff)
            out.write(port and 0xff)
        }
        val ssidBytes = ssid.toByteArray(Charsets.UTF_8)
        val passBytes = passphrase.toByteArray(Charsets.US_ASCII)
        out.write(ssidBytes.size)
        out.write(ssidBytes)
        out.write(passBytes.size)
        out.write(passBytes)
        return out.toByteArray()
    }

    private fun renderByteModeQr(payload: ByteArray, size: Int, inverted: Boolean): Pair<IntArray, Int> {
        val hints = mapOf(
            EncodeHintType.CHARACTER_SET to "ISO-8859-1",
            EncodeHintType.ERROR_CORRECTION to ErrorCorrectionLevel.M,
            EncodeHintType.MARGIN to 4,
        )
        val matrix = QRCodeWriter().encode(
            String(payload, Charsets.ISO_8859_1),
            BarcodeFormat.QR_CODE,
            size,
            size,
            hints,
        )
        return toArgb(matrix, inverted) to matrix.width
    }

    private fun toArgb(matrix: com.google.zxing.common.BitMatrix, inverted: Boolean): IntArray {
        val w = matrix.width
        val h = matrix.height
        val dark = if (inverted) 0xFFFFFFFF.toInt() else 0xFF000000.toInt()
        val light = if (inverted) 0xFF000000.toInt() else 0xFFFFFFFF.toInt()
        return IntArray(w * h) { idx ->
            val x = idx % w
            val y = idx / w
            if (matrix[x, y]) dark else light
        }
    }
}
