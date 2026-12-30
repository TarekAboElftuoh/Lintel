package online.ta13.lintel.net

import android.Manifest
import android.annotation.SuppressLint
import android.content.Context
import android.content.pm.PackageManager
import android.net.wifi.p2p.WifiP2pConfig
import android.net.wifi.p2p.WifiP2pManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import androidx.core.content.ContextCompat

/**
 * "No router": this phone opens the network that the PC's code names, as a Wi-Fi Direct
 * group, and the PC joins it by itself. It has no internet and uses no mobile data. It
 * closes when it has not been [inUse] for a while, also with a PC still in it whose Lintel
 * is gone; that PC then leaves too. The system closes it with this app.
 */
class OwnNetwork(private val context: Context, private val inUse: () -> Boolean) {
    private val main = Handler(Looper.getMainLooper())
    private val manager = context.getSystemService(Context.WIFI_P2P_SERVICE) as? WifiP2pManager
    private var channel: WifiP2pManager.Channel? = null
    /** The group behind [channel] is there, and ours to remove. */
    private var made = false
    private var idleLooks = 0
    private val watch = object : Runnable {
        override fun run() {
            if (channel == null) return
            idleLooks = if (inUse()) 0 else idleLooks + 1
            if (idleLooks >= MOST_IDLE) close() else main.postDelayed(this, LOOK_MS)
        }
    }

    /** [done] gets false if this phone cannot, or may not. */
    @SuppressLint("MissingPermission")
    fun open(name: String, passphrase: String, fast: Boolean = true, done: (Boolean) -> Unit) {
        if (channel != null) {
            // The system takes a moment to put the last one away, and has room for one.
            close()
            main.postDelayed({ if (channel == null) open(name, passphrase, fast, done) else done(false) }, SETTLE_MS)
            return
        }
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q || manager == null || !permitted(context)) return done(false)
        val mine = manager.initialize(context, Looper.getMainLooper(), null) ?: return done(false)
        channel = mine
        made = false
        val config = try {
            WifiP2pConfig.Builder().setNetworkName(name).setPassphrase(passphrase)
                .setGroupOperatingBand(if (fast) WifiP2pConfig.GROUP_OWNER_BAND_5GHZ else WifiP2pConfig.GROUP_OWNER_BAND_AUTO).build()
        } catch (_: IllegalArgumentException) {
            channel = null
            release(mine)
            return done(false)
        }
        manager.createGroup(mine, config, object : WifiP2pManager.ActionListener {
            override fun onSuccess() {
                // Given up meanwhile: nobody else would remove it.
                if (channel !== mine) return remove(mine)
                made = true
                idleLooks = 0
                main.postDelayed(watch, LOOK_MS)
                done(true)
            }

            // Busy: another app has a group of its own, which stays untouched.
            override fun onFailure(reason: Int) {
                if (channel === mine) channel = null else return release(mine)
                release(mine)
                // "Auto" often means 2.4 GHz, a third of the speed. Where 5 GHz is not
                // allowed or not there, any band is better than none.
                if (fast) open(name, passphrase, false, done) else done(false)
            }
        })
    }

    fun close() {
        val open = channel ?: return
        channel = null
        main.removeCallbacks(watch)
        // Still being made or refused: the answer to that cleans up.
        if (made) remove(open)
        made = false
    }

    private fun remove(open: WifiP2pManager.Channel) {
        manager?.removeGroup(open, object : WifiP2pManager.ActionListener {
            override fun onSuccess() = release(open)
            override fun onFailure(reason: Int) = release(open)
        })
    }

    private fun release(open: WifiP2pManager.Channel) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O_MR1) open.close()
    }

    companion object {
        private const val LOOK_MS = 10_000L
        private const val MOST_IDLE = 6
        private const val SETTLE_MS = 700L

        /** What the system wants to be asked before it opens a group. */
        val PERMISSION: String = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            Manifest.permission.NEARBY_WIFI_DEVICES
        } else {
            Manifest.permission.ACCESS_FINE_LOCATION
        }

        fun permitted(context: Context): Boolean =
            ContextCompat.checkSelfPermission(context, PERMISSION) == PackageManager.PERMISSION_GRANTED
    }
}
