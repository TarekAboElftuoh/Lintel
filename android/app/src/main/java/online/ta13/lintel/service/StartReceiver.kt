package online.ta13.lintel.service

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import online.ta13.lintel.bridge.EngineController

/**
 * After a restart of the phone, and after an update. The engine opens the last device and,
 * if Lintel is to stay, starts the service; Android allows that from these two alone.
 * Some makers (ColorOS: "Auto launch") hold this back until the user allows it.
 */
class StartReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != Intent.ACTION_BOOT_COMPLETED && intent.action != Intent.ACTION_MY_PACKAGE_REPLACED) return
        EngineController.get(context).activated()
    }
}
