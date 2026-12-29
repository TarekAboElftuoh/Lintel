package online.ta13.lintel.bridge

import android.os.SystemClock

/**
 * Spaces out dials to each beacon. Every refused IK counts against this phone in the
 * other device's handshake backoff, which would also delay a later pairing.
 */
class DialPacer {
    private val tries = HashMap<String, Pair<Long, Int>>()

    fun due(id: String): Boolean {
        val now = SystemClock.elapsedRealtime()
        val (at, count) = tries[id] ?: (0L to 0)
        if (count > 0 && now - at < (FIRST_MS shl (count - 1).coerceAtMost(7))) return false
        tries[id] = now to count + 1
        return true
    }

    /** A new session or a new send starts over. */
    fun reset() = tries.clear()

    private companion object {
        const val FIRST_MS = 5_000L
    }
}
