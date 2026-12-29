package online.ta13.lintel.bridge

import android.os.Handler
import online.ta13.lintel.NativeBridge
import online.ta13.lintel.net.LocalIface

/**
 * Hands [event] on while its session is [live], then wipes any clipboard bytes:
 * also when the session stopped meanwhile, another peer's is current, or [handle] threw.
 */
internal inline fun deliver(event: JniEvent, live: Boolean, handle: (JniEvent) -> Unit) {
    try {
        if (live) handle(event)
    } finally {
        if (event is JniEvent.Clip) event.bytes.fill(0)
    }
}

/** One native session and its poll thread. Fields are main-thread only. */
class EngineSession(
    val native: NativeBridge.Session,
    /** Null on the pairing screen. */
    val peerId: String?,
    /** Whether this session's core accepts `CLIP` frames. */
    val clipboard: Boolean,
    private val main: Handler,
    private val onEvent: (EngineSession, JniEvent) -> Unit,
    private val onIdle: (EngineSession) -> Unit,
) {
    @Volatile var running = true
        private set

    /** Listen requests, and the port each one got (event 13). */
    val listeners = HashMap<Int, LocalIface>()
    val ports = HashMap<Int, Int>()

    fun command(bytes: ByteArray): Boolean = NativeBridge.command(native, bytes) == 0

    fun poll() {
        Thread({
            while (running) {
                val started = System.nanoTime()
                val event = NativeBridge.pollEvent(native, POLL_MS, JniEvent::decode)
                if (event != null) {
                    val queued = main.post { deliver(event, running) { onEvent(this, it) } }
                    // The main looper is gone: the callback will never run.
                    if (!queued) deliver(event, false) {}
                    if (event == JniEvent.Closed) break
                } else {
                    main.post { if (running) onIdle(this) }
                    // A dead session answers at once: never spin on it.
                    if (System.nanoTime() - started < 20_000_000L) Thread.sleep(POLL_MS.toLong())
                }
            }
        }, "lintel-poll").apply { isDaemon = true }.start()
    }

    /** Deletes the spool: never call with received files still unsaved. */
    fun stop() {
        running = false
        NativeBridge.stop(native)
    }

    private companion object {
        const val POLL_MS = 200
    }
}
