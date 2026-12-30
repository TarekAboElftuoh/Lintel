package online.ta13.lintel.service

import android.app.Notification
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.wifi.WifiManager
import android.os.Binder
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import androidx.core.app.NotificationChannelCompat
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import online.ta13.lintel.MainActivity
import online.ta13.lintel.R
import online.ta13.lintel.bridge.EngineController
import online.ta13.lintel.bridge.quit
import online.ta13.lintel.ui.ClipActivity
import online.ta13.lintel.ui.theme.LintelStrings

/** Keeps transfers alive with the screen off. Wake and Wi-Fi locks only while bytes are due. */
class TransferService : Service() {
    /** Guards the three locks and [destroyed]; the engine renews from its own thread. */
    private val lockGuard = Any()
    private var destroyed = false
    private var wakeLock: PowerManager.WakeLock? = null
    private var wifiLock: WifiManager.WifiLock? = null
    private var multicastLock: WifiManager.MulticastLock? = null

    /** In-process hook for the engine; the service is not exported. */
    inner class LocalBinder : Binder() {
        fun renewWakeLock() = this@TransferService.renewWakeLock()
        /** After a change in Settings. */
        fun refresh() {
            if (!destroyed) enterForeground()
        }
        fun setBusy(busy: Boolean) {
            synchronized(lockGuard) {
                if (!destroyed) applyBusy(busy)
            }
        }
        fun setDiscovering(discovering: Boolean) {
            synchronized(lockGuard) {
                if (!destroyed) this@TransferService.setDiscovering(discovering)
            }
        }
    }

    override fun onBind(intent: Intent?): IBinder = LocalBinder()

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_QUIT) {
            EngineController.get(this).quit()
            return START_NOT_STICKY
        }
        if (!enterForeground() || !applyLocks(intent)) {
            stopSelf()
        }
        // A transfer cannot resume without its peer, so the system must not restart us.
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        synchronized(lockGuard) {
            destroyed = true
            releaseLocks()
        }
        super.onDestroy()
    }

    /** The engine calls this as bytes move; without progress the wake lock lapses. */
    fun renewWakeLock() {
        synchronized(lockGuard) {
            if (!destroyed) wakeLock?.acquire(WAKE_TIMEOUT_MS)
        }
    }

    /** Returns false, holding nothing, if the system refused a lock. */
    private fun applyLocks(intent: Intent?): Boolean = synchronized(lockGuard) {
        if (destroyed) return false
        try {
            applyBusy(intent?.getBooleanExtra(EXTRA_BUSY, false) == true)
            // A start without the extra leaves discovery as it is.
            if (intent?.hasExtra(EXTRA_DISCOVERING) == true) {
                setDiscovering(intent.getBooleanExtra(EXTRA_DISCOVERING, false))
            }
            true
        } catch (_: RuntimeException) {
            releaseLocks()
            false
        }
    }

    private fun enterForeground(): Boolean = try {
        val type = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE
        } else {
            0
        }
        ServiceCompat.startForeground(this, NOTIFICATION_ID, notification(), type)
        true
    } catch (_: SecurityException) {
        false
    } catch (_: IllegalStateException) {
        // Includes ForegroundServiceStartNotAllowedException on API 31+.
        false
    }

    private fun notification(): Notification {
        val channel = NotificationChannelCompat
            .Builder(CHANNEL_ID, NotificationManagerCompat.IMPORTANCE_LOW)
            .setName(getString(R.string.channel_transfers))
            .build()
        NotificationManagerCompat.from(this).createNotificationChannel(channel)
        val ui = EngineController.get(this).ui
        val built = NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_stat_lintel)
            .setContentTitle(getString(R.string.app_name))
            .setContentText(LintelStrings.get(ui.lang, "note.active"))
            .setContentIntent(open(MainActivity::class.java, 1))
            .setOngoing(true)
        // Copied text can only be read by an app in front: one tap puts one there, unseen.
        if (ui.receiveSettings.clipboard) built.addAction(0, LintelStrings.get(ui.lang, "note.clip"), open(ClipActivity::class.java, 2))
        val quit = Intent(this, TransferService::class.java).setAction(ACTION_QUIT)
        built.addAction(0, LintelStrings.get(ui.lang, "note.quit"), PendingIntent.getService(this, 3, quit, PendingIntent.FLAG_IMMUTABLE))
        return built.build()
    }

    private fun open(what: Class<*>, code: Int): PendingIntent {
        val intent = Intent(this, what).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        return PendingIntent.getActivity(this, code, intent, PendingIntent.FLAG_IMMUTABLE)
    }

    /** Call with [lockGuard] held. Waiting for a transfer costs no lock. */
    private fun applyBusy(busy: Boolean) {
        if (busy) acquireTransferLocks() else releaseTransferLocks()
    }

    /** Call with [lockGuard] held. Each lock is stored before it is acquired. */
    private fun acquireTransferLocks() {
        val wake = wakeLock ?: getSystemService(PowerManager::class.java)
            .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "lintel:transfer")
            .apply { setReferenceCounted(false) }
            .also { wakeLock = it }
        wake.acquire(WAKE_TIMEOUT_MS)
        // API 34+ turns HIGH_PERF into a screen-on low-latency lock, so none is taken there.
        if (Build.VERSION.SDK_INT <= Build.VERSION_CODES.TIRAMISU && wifiLock == null) {
            @Suppress("DEPRECATION")
            val mode = WifiManager.WIFI_MODE_FULL_HIGH_PERF
            wifi()?.createWifiLock(mode, "lintel:wifi")?.let {
                wifiLock = it
                it.setReferenceCounted(false)
                it.acquire()
            }
        }
    }

    /** The multicast lock costs battery, so it is held only while discovering. */
    private fun setDiscovering(discovering: Boolean) {
        if (discovering) {
            if (multicastLock == null) {
                wifi()?.createMulticastLock("lintel:discovery")?.let {
                    multicastLock = it
                    it.setReferenceCounted(false)
                    it.acquire()
                }
            }
        } else {
            multicastLock?.let { if (it.isHeld) it.release() }
            multicastLock = null
        }
    }

    /** Call with [lockGuard] held. */
    private fun releaseLocks() {
        setDiscovering(false)
        releaseTransferLocks()
    }

    private fun releaseTransferLocks() {
        wifiLock?.let { if (it.isHeld) it.release() }
        wifiLock = null
        wakeLock?.let { if (it.isHeld) it.release() }
        wakeLock = null
    }

    /** Null on devices without Wi-Fi; USB and Bluetooth still work there. */
    private fun wifi(): WifiManager? =
        applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager

    companion object {
        private const val CHANNEL_ID = "transfers"
        private const val NOTIFICATION_ID = 1
        private const val WAKE_TIMEOUT_MS = 10 * 60 * 1000L
        private const val EXTRA_DISCOVERING = "discovering"
        private const val EXTRA_BUSY = "busy"
        private const val ACTION_QUIT = "online.ta13.lintel.QUIT"

        /**
         * [discovering] null keeps the current discovery state. Returns false if the
         * system refused a start from the background.
         */
        fun start(context: Context, discovering: Boolean? = null, busy: Boolean = false): Boolean = try {
            val intent = Intent(context, TransferService::class.java)
            if (discovering != null) intent.putExtra(EXTRA_DISCOVERING, discovering)
            intent.putExtra(EXTRA_BUSY, busy)
            ContextCompat.startForegroundService(context, intent)
            true
        } catch (_: IllegalStateException) {
            false
        }

        fun stop(context: Context) {
            context.stopService(Intent(context, TransferService::class.java))
        }
    }
}
