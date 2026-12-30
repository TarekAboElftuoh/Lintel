package online.ta13.lintel.net

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import androidx.core.content.ContextCompat

/** The phone was just taken in hand: the moment to look for its PC again. */
class WakeUps(private val context: Context, private val onWake: () -> Unit) {
    private var on = false
    private val receiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) = onWake()
    }

    fun start() {
        if (on) return
        on = true
        val filter = IntentFilter(Intent.ACTION_SCREEN_ON)
        ContextCompat.registerReceiver(context, receiver, filter, ContextCompat.RECEIVER_NOT_EXPORTED)
    }

    fun stop() {
        if (!on) return
        on = false
        context.unregisterReceiver(receiver)
    }
}
