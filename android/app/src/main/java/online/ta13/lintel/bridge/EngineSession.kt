package online.ta13.lintel.bridge

import android.os.Handler
import online.ta13.lintel.NativeBridge
import online.ta13.lintel.net.LocalIface

/** One native session and its poll thread. Fields are main-thread only. */
class EngineSession(
    val native: NativeBridge.Session,
    /** Null on the pairing screen. */
    val peerId: String?,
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
                    main.post { if (running) onEvent(this, event) }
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
