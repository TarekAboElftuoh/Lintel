package online.ta13.lintel.store

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** Official RFC 7748 §5.2 and §6.1 X25519 test vectors + guard checks. */
class X25519Test {
    @Test
    fun rfc7748Section52Vector1() {
        val scalar = hex("a546e36bf0527c9d3b16154b82465edd62144c0ac1fc5a18506a2244ba449ac4")
        val uCoord = hex("e6db6867583030db3594c1a424b15f7c726624ec26b3353b10a903a6d0ab1c4c")
        val expected = hex("c3da55379de9c6908e94ea4df28d084f32eccf03491c71f754b4075577a28552")
        assertArrayEquals(expected, X25519.scalarMult(scalar, uCoord))
    }

    @Test
    fun rfc7748Section52Vector2() {
        val scalar = hex("4b66e9d4d1b4673c5ad22691957d6af5c11b6421e0ea01d42ca4169e7918ba0d")
        val uCoord = hex("e5210f12786811d3f4b7959d0538ae2c31dbe7106fc03c3efc4cd549c715a493")
        val expected = hex("95cbde9476e8907d7aade45cb4b873f88b595a68799fa152e6f8f7647aac7957")
        assertArrayEquals(expected, X25519.scalarMult(scalar, uCoord))
    }

    @Test
    fun rfc7748Section52Iterated() {
        var k = ByteArray(32).also { it[0] = 9 }
        var u = ByteArray(32).also { it[0] = 9 }
        val after1 = hex("422c8e7a6227d7bca1350b3e2bb7279f7897b87bb6854b783c60e80311ae3079")
        val after1000 = hex("684cf59ba83309552800ef566f2f4d3c1c3887c49360e3875f2eb94d99532c51")

        repeat(1000) { i ->
            val next = X25519.scalarMult(k, u)
            u = k
            k = next
            if (i == 0) assertArrayEquals(after1, k)
        }
        assertArrayEquals(after1000, k)
    }

    @Test
    fun rfc7748Section61DiffieHellman() {
        val alicePriv = hex("77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a")
        val alicePub = hex("8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a")
        val bobPriv = hex("5dab087e624a8a4b79e17f8b83800ee66f3bb1292618b6fd1c2f8b27ff88e0eb")
        val bobPub = hex("de9edb7d7b7dc1b4d35b61c2ece435373f8343c85b78674dadfc7e146f882b4f")
        val shared = hex("4a5d9d5ba4ce2de1728e3bf480350f25e07e21c947d19e3376f09b3c1e161742")

        assertArrayEquals(alicePub, X25519.publicKey(alicePriv))
        assertArrayEquals(bobPub, X25519.publicKey(bobPriv))
        assertArrayEquals(shared, X25519.scalarMult(alicePriv, bobPub))
        assertArrayEquals(shared, X25519.scalarMult(bobPriv, alicePub))
    }

    @Test(expected = IllegalArgumentException::class)
    fun rejectsAllZeroPrivateKey() {
        X25519.publicKey(ByteArray(32))
    }

    @Test
    fun lowOrderPointYieldsAllZero() {
        val scalar = hex("77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a")
        val zeroPoint = ByteArray(32)
        assertTrue(X25519.isAllZero(X25519.scalarMult(scalar, zeroPoint)))
    }

    private fun hex(s: String): ByteArray = ByteArray(s.length / 2) { i ->
        s.substring(i * 2, i * 2 + 2).toInt(16).toByte()
    }
}
