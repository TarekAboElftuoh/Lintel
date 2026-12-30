package online.ta13.lintel.bridge

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.os.IBinder
import online.ta13.lintel.service.TransferService

/** Manages the bound foreground service and its wake/multicast locks. */
internal class ServiceBinding(
    private val context: Context,
    private val shouldDiscover: () -> Boolean,
) {
    private var bound = false
    private var busy = false
    private var binder: TransferService.LocalBinder? = null

    private val connection = object : ServiceConnection {
        override fun onServiceConnected(name: ComponentName?, service: IBinder?) {
            binder = service as? TransferService.LocalBinder
            binder?.setDiscovering(shouldDiscover())
            binder?.setBusy(busy)
        }

        override fun onServiceDisconnected(name: ComponentName?) {
            binder = null
        }
    }

    fun ensure(transferring: Boolean) {
        busy = transferring
        val discovering = shouldDiscover()
        binder?.let {
            it.setDiscovering(discovering)
            it.setBusy(busy)
            return
        }
        if (TransferService.start(context, discovering = discovering, busy = busy) && !bound) {
            bound = context.bindService(
                Intent(context, TransferService::class.java),
                connection,
                0,
            )
        }
    }

    fun refresh() {
        binder?.refresh()
    }

    fun renewWakeLock() {
        binder?.renewWakeLock()
    }

    fun stop() {
        if (bound) {
            runCatching { context.unbindService(connection) }
            bound = false
            binder = null
        }
        TransferService.stop(context)
    }
}
