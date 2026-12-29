package online.ta13.lintel.bridge

import java.nio.ByteBuffer
import java.nio.charset.CharacterCodingException
import java.security.MessageDigest
import java.security.SecureRandom

/**
 * Remembers which text both devices hold, as a keyed hash and never as text:
 * whatever arrived is not sent back, and whatever was sent is not applied.
 */
internal class ClipGuard {
    private val key = ByteArray(16).also(SecureRandom()::nextBytes)
    private var shared: ByteArray? = null

    fun knows(peer: String, text: ByteArray): Boolean = shared?.contentEquals(digest(peer, text)) == true

    fun remember(peer: String, text: ByteArray) {
        shared = digest(peer, text)
    }

    fun forget() {
        shared = null
    }

    private fun digest(peer: String, text: ByteArray): ByteArray = MessageDigest.getInstance("SHA-256").run {
        update(key)
        update(peer.toByteArray(Charsets.UTF_8))
        update(0)
        digest(text)
    }

    companion object {
        /** UTF-8 bytes, as on Windows. A longer text may not fit through Binder. */
        const val MAX_BYTES = 128 * 1024

        /** Bounded, valid UTF-8 without a NUL, which would cut the text short on Windows. */
        fun maySync(text: ByteArray): Boolean {
            if (text.isEmpty() || text.size > MAX_BYTES || text.any { it == 0.toByte() }) return false
            return try {
                Charsets.UTF_8.newDecoder().decode(ByteBuffer.wrap(text)).apply { array().fill('\u0000') }
                true
            } catch (_: CharacterCodingException) {
                false
            }
        }
    }
}
