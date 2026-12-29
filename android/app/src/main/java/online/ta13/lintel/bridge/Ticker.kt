package online.ta13.lintel.bridge

import online.ta13.lintel.net.LocalNet

/** A quarter-second tick: coalesces telemetry and drives the slower timers. */
class Ticker(private val engine: EngineController) {
    private var ticks = 0
    private var running = false
    var routesDirty = false

    private val tick = object : Runnable {
        override fun run() {
            if (!running) return
            ticks++
            engine.flushProgress()
            engine.publishRoutes()
            if (ticks % 4 == 0) engine.countDownSas()
            if (ticks % 12 == 0) checkNetwork()
            // Bluetooth is the fallback when no IP link answered a pending send.
            if (ticks % 40 == 16 && engine.outgoing?.request == null && engine.outgoing != null &&
                !engine.links.isNotEmpty()
            ) {
                engine.bluetooth.dialBonded()
            }
            engine.main.postDelayed(this, 250)
        }
    }

    fun start() {
        if (running) return
        running = true
        engine.main.postDelayed(tick, 250)
    }

    fun stop() {
        running = false
        engine.main.removeCallbacks(tick)
    }

    /** Re-binds the listeners when the interfaces change, and retries dialing. */
    private fun checkNetwork() {
        val now = LocalNet.interfaces().take(4).toSet()
        listOfNotNull(engine.pairing, engine.paired).forEach {
            if (it.listeners.values.toSet() != now) engine.relisten(it)
        }
        engine.dialNearby()
    }
}
