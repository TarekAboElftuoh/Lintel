package online.ta13.lintel.bridge

import android.os.SystemClock

/**
 * Spaces out dials to each host, by the rules of `runtime/lanes.rs`. A beacon is anonymous,
 * so dialing one is a guess; every refused IK counts against this phone in the other
 * device's handshake backoff, which would also delay a later pairing. Hence three refusals
 * at most, then a long rest: they cost 4 s there, and are forgotten meanwhile.
 */
class DialPacer(private val clock: () -> Long = SystemClock::elapsedRealtime) {
    private class Tries(val address: String) {
        var refused = 0
        var unreachable = 0
        var notBefore = 0L
        var restEnds = 0L
    }

    /** By host, not port: a stranger that listens on a new port is no new stranger. */
    private val tries = object : LinkedHashMap<String, Tries>(16, 0.75f, true) {
        override fun removeEldestEntry(eldest: Map.Entry<String, Tries>) = size > MAX_HOSTS
    }

    fun due(path: Path, who: Who): Boolean {
        val t = tries[path.host] ?: return true
        // The app there was started again, and remembers no failures.
        if (who != Who.GUESS && t.address != path.address) tries.remove(path.host) else return clock() >= t.notBefore
        return true
    }

    /** Reached, but not as the paired device; or it fell [silent], as at the edge of range. */
    fun refused(path: Path, who: Who, silent: Boolean) {
        if (silent && who != Who.GUESS) return unreachable(path, who)
        val now = clock()
        val t = at(path)
        if (t.refused >= MAX_REFUSED && now >= t.restEnds) t.refused = 0
        t.refused++
        t.notBefore = now + when {
            // No long rest while it plainly still knows this phone.
            who == Who.LINKED -> REDIAL_MAX_MS.also { t.refused = 0 }
            t.refused >= MAX_REFUSED -> REST_MS.also { t.restEnds = now + it }
            else -> (if (who == Who.KNOWN) AFTER_REFUSAL_MS else GUESS_GAP_MS) * t.refused
        }
    }

    /** Nothing was counted against us there. 1, 2, 4, then every 8 s for a known one. */
    fun unreachable(path: Path, who: Who) {
        val t = at(path)
        val wait = if (who == Who.GUESS) GUESS_GAP_MS else REDIAL_MS shl (t.unreachable++).coerceAtMost(3)
        t.notBefore = clock() + wait
    }

    /** The paired device answered here: a lane that drops later is redialed at once. */
    fun answered(path: Path) {
        tries.remove(path.host)
    }

    /** Networks came or went. */
    fun forget(hosts: (String) -> Boolean) {
        tries.keys.removeAll(hosts)
    }

    /** The user asked for a send: one more try everywhere, not a new set of guesses. */
    fun nudge() = tries.values.forEach { it.notBefore = 0L }

    /** Another device is wanted. */
    fun reset() = tries.clear()

    private fun at(path: Path) = tries.getOrPut(path.host) { Tries(path.address) }

    private companion object {
        const val MAX_REFUSED = 3
        const val MAX_HOSTS = 256
        const val REST_MS = 900_000L
        const val AFTER_REFUSAL_MS = 2_000L
        const val GUESS_GAP_MS = 5_000L
        const val REDIAL_MS = 1_000L
        const val REDIAL_MAX_MS = 8_000L
    }
}
