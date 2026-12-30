package online.ta13.lintel.bridge

import android.os.SystemClock

/** Coalesces telemetry and drives the slower timers, only as often as something needs it. */
class Ticker(private val engine: EngineController) {
    private var running = false
    private var dueAt = 0L
    private var sasAt = 0L
    private var dialAt = 0L
    private var scanAt = 0L
    private var bluetoothAt = 0L
    private var hadOutgoing = false
    var routesDirty = false

    private fun syncOutgoing(now: Long) {
        val has = engine.outgoing != null
        if (!has || !hadOutgoing) bluetoothAt = now - 6_000
        hadOutgoing = has
    }

    private val tick = object : Runnable {
        override fun run() {
            if (!running) return
            val now = SystemClock.uptimeMillis()
            engine.flushProgress()
            engine.publishRoutes()
            if (elapsed(now, sasAt, 1_000)) {
                sasAt = now
                engine.countDownSas()
            }
            if (elapsed(now, dialAt, 2_000)) {
                dialAt = now
                engine.dialLanes()
            }
            // 10 s safety-net scan beside NetWatch OS callbacks (blueprint §1.7).
            if (elapsed(now, scanAt, 10_000)) {
                scanAt = now
                engine.onNetworkChanged()
            }
            // Bluetooth is the fallback when no IP link answered a pending send;
            // IP gets 4 s first, also for a send that starts long after the ticker.
            syncOutgoing(now)
            if (elapsed(now, bluetoothAt, 10_000) && engine.outgoing?.request == null &&
                engine.outgoing != null && !engine.links.isNotEmpty()
            ) {
                bluetoothAt = now
                engine.bluetooth.dialBonded()
            }
            // Away, listening comes and goes with the clock.
            if (!engine.foreground && !engine.links.hasIpLink()) engine.activated()
            if (running) schedule(now + period())
        }
    }

    private fun elapsed(now: Long, since: Long, period: Long) = now - since >= period

    /** Quick while something is on screen to move; slow while only waiting for a link. */
    private fun period(): Long = when {
        engine.busy() || engine.pairing != null -> QUICK_MS
        engine.foreground || !engine.links.isNotEmpty() -> IDLE_MS
        else -> AWAY_MS
    }

    private fun schedule(at: Long) {
        dueAt = at
        engine.main.removeCallbacks(tick)
        engine.main.postAtTime(tick, at)
    }

    /** Also brings a slow tick forward when there is now more to do. */
    fun start() {
        val now = SystemClock.uptimeMillis()
        if (!running) {
            running = true
            sasAt = now
            dialAt = now
            scanAt = now
            hadOutgoing = false
            // The first Bluetooth try comes 4 s after the start.
            syncOutgoing(now)
            schedule(now + QUICK_MS)
        } else {
            syncOutgoing(now)
            if (dueAt - now > period()) {
                schedule(now + period())
            }
        }
    }

    fun stop() {
        running = false
        engine.main.removeCallbacks(tick)
    }

    private companion object {
        const val QUICK_MS = 250L
        const val IDLE_MS = 2_000L
        const val AWAY_MS = 10_000L
    }
}
