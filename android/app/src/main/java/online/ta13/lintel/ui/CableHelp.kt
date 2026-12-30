package online.ta13.lintel.ui

import android.content.ActivityNotFoundException
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.provider.Settings
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.core.content.ContextCompat

/** What the USB cable can carry right now. */
internal enum class Cable {
    /** No computer on it. */
    None,
    /** A computer, but no way for Lintel yet: tethering makes one. */
    Idle,
    /** USB debugging or tethering is on: the PC's Lintel reaches this phone. */
    Ready,
}

internal fun cableOf(connected: Boolean, adb: Boolean, tethered: Boolean): Cable = when {
    !connected -> Cable.None
    adb || tethered -> Cable.Ready
    else -> Cable.Idle
}

/** Follows the cable while it is on screen. The system sends the last state at once. */
@Composable
internal fun rememberCable(): Cable {
    val context = LocalContext.current
    var cable by remember { mutableStateOf(Cable.None) }
    DisposableEffect(context) {
        val receiver = object : BroadcastReceiver() {
            override fun onReceive(context: Context?, intent: Intent?) {
                fun has(name: String) = intent?.getBooleanExtra(name, false) == true
                cable = cableOf(has("connected"), has("adb"), has("rndis") || has("ncm"))
            }
        }
        val filter = IntentFilter("android.hardware.usb.action.USB_STATE")
        ContextCompat.registerReceiver(context, receiver, filter, ContextCompat.RECEIVER_NOT_EXPORTED)
        onDispose { context.unregisterReceiver(receiver) }
    }
    return cable
}

/** The system page with USB tethering and the hotspot. No app may switch these by itself. */
internal fun openTethering(context: Context) {
    for (page in listOf("android.settings.TETHER_SETTINGS", Settings.ACTION_WIRELESS_SETTINGS)) {
        try {
            context.startActivity(Intent(page).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            return
        } catch (_: ActivityNotFoundException) {
            // Not on this phone: the next one is on all of them.
        } catch (_: SecurityException) {
            // Kept for the system by this vendor.
        }
    }
}
