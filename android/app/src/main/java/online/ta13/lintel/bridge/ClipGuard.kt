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
    private var at = 0L

    /** An echo comes back at once; the same text later on is a new copy, as on Windows. */
    fun knows(peer: String, text: ByteArray, now: Long = System.nanoTime()): Boolean =
        now - at < ECHO_NS && shared?.contentEquals(digest(peer, text)) == true

    fun remember(peer: String, text: ByteArray, now: Long = System.nanoTime()) {
        shared = digest(peer, text)
        at = now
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

        /** `MAX_PICTURE` of the core. */
        const val MAX_PICTURE = 16 shl 20
        const val TEXT = 1
        const val PNG = 2
        private const val ECHO_NS = 5_000_000_000L

        fun limit(kind: Int): Int = when (kind) {
            TEXT -> MAX_BYTES
            PNG -> MAX_PICTURE
            else -> 0
        }

        /** An old clip is not something the user just copied. */
        private const val RECENT_MS = 5 * 60_000L

        /** Copied [at] a time after the consent, lately, and not the one that was sent last. */
        fun isNew(at: Long, consent: Long, sent: Long, now: Long): Boolean =
            at > consent && at != sent && now - at < RECENT_MS

        fun isPicture(bytes: ByteArray): Boolean = bytes.size <= MAX_PICTURE && ScreenshotSync.isPng(bytes)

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
