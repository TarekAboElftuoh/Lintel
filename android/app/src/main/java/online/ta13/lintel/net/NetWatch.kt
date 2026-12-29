package online.ta13.lintel.net

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.net.ConnectivityManager
import android.net.LinkProperties
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.os.Handler
import androidx.core.content.ContextCompat
import java.util.concurrent.ConcurrentHashMap

/**
 * Reacts immediately to Wi-Fi and USB tethering hot-plug events.
 *
 * Uses [ConnectivityManager.registerNetworkCallback] for Wi-Fi (without requiring
 * `NET_CAPABILITY_INTERNET`, so offline routers work) and system USB/tether broadcasts
 * for USB tethering (which has no [Network] object). Never calls `bindProcessToNetwork`.
 */
class NetWatch(
    private val context: Context,
    private val main: Handler,
    private val onChanged: () -> Unit,
) {
    private val byIface = ConcurrentHashMap<String, Network>()
    private val byNetwork = ConcurrentHashMap<Network, String>()
    private val cm: ConnectivityManager? =
        context.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager
    @Volatile private var running = false

    private val notify = Runnable { if (running) onChanged() }

    private val callback = object : ConnectivityManager.NetworkCallback() {
        override fun onAvailable(network: Network) {
            schedule()
        }

        override fun onLinkPropertiesChanged(network: Network, linkProperties: LinkProperties) {
            if (!running) return
            val iface = linkProperties.interfaceName ?: return
            val prev = byNetwork.put(network, iface)
            if (prev != null && prev != iface) byIface.remove(prev, network)
            byIface[iface] = network
            schedule()
        }

        override fun onLost(network: Network) {
            if (!running) return
            val iface = byNetwork.remove(network)
            if (iface != null) byIface.remove(iface, network)
            schedule()
        }
    }

    private val usbReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            schedule()
        }
    }

    fun start() {
        if (running) return
        running = true
        registerWifi()
        registerUsb()
    }

    fun stop() {
        if (!running) return
        running = false
        main.removeCallbacks(notify)
        try {
            cm?.unregisterNetworkCallback(callback)
        } catch (_: IllegalArgumentException) {
            // Already unregistered.
        } catch (_: RuntimeException) {
            // Platform teardown race.
        }
        try {
            context.unregisterReceiver(usbReceiver)
        } catch (_: IllegalArgumentException) {
            // Not registered.
        }
        byIface.clear()
        byNetwork.clear()
    }

    /** Per-network object for Kotlin [Network.bindSocket], or null for USB tethering. */
    fun networkFor(ifaceName: String): Network? = byIface[ifaceName]

    /** NDK `net_handle_t` for `android_setsocknetwork`, or 0 when none (e.g. USB). */
    fun networkHandleFor(ifaceName: String): Long = byIface[ifaceName]?.networkHandle ?: 0L

    private fun schedule() {
        if (!running) return
        main.removeCallbacks(notify)
        main.postDelayed(notify, DEBOUNCE_MS)
    }

    private fun registerWifi() {
        val manager = cm ?: return
        val request = NetworkRequest.Builder()
            .addTransportType(NetworkCapabilities.TRANSPORT_WIFI)
            .removeCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
            .build()
        try {
            manager.registerNetworkCallback(request, callback)
        } catch (_: SecurityException) {
            // Fallback safety-net scan in Ticker still runs.
        } catch (_: RuntimeException) {
            // Too many callbacks or platform limit.
        }
    }

    private fun registerUsb() {
        val filter = IntentFilter().apply {
            addAction(ACTION_USB_STATE)
            addAction(ACTION_TETHER_STATE_CHANGED)
        }
        try {
            ContextCompat.registerReceiver(
                context,
                usbReceiver,
                filter,
                ContextCompat.RECEIVER_NOT_EXPORTED,
            )
        } catch (_: RuntimeException) {
            // Safety-net scan in Ticker still runs.
        }
    }

    private companion object {
        const val DEBOUNCE_MS = 50L
        const val ACTION_USB_STATE = "android.hardware.usb.action.USB_STATE"
        const val ACTION_TETHER_STATE_CHANGED = "android.net.conn.TETHER_STATE_CHANGED"
    }
}
