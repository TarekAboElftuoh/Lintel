package online.ta13.lintel.bridge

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
            if (ticks % 8 == 0) engine.dialLanes()
            // 10 s safety-net scan beside NetWatch OS callbacks (blueprint §1.7).
            if (ticks % 40 == 0) engine.onNetworkChanged()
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
}
