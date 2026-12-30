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
        if (!enterForeground() || !applyLocks(intent)) {
            stopSelf()
            return START_NOT_STICKY
        }
        // Started again by the system, in a new process: the engine opens the last device,
        // or ends this service if Lintel is not to stay.
        if (intent == null) EngineController.get(this).activated()
        return START_STICKY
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

    /**
     * Android asks every service that stays for a notification. Since Android 13 this one
     * is not shown, as Lintel does not ask for the permission; the system's own list of
     * active apps still names Lintel. Before that it is the quietest there is: no button,
     * no sound, no icon in the status bar, folded away under the others.
     */
    private fun notification(): Notification {
        val manager = NotificationManagerCompat.from(this)
        // A channel can't be made quieter afterwards, so the old one goes.
        manager.deleteNotificationChannel(OLD_CHANNEL)
        manager.createNotificationChannel(
            NotificationChannelCompat.Builder(CHANNEL_ID, NotificationManagerCompat.IMPORTANCE_MIN)
                .setName(getString(R.string.channel_link)).setShowBadge(false).build(),
        )
        val open = Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_stat_lintel)
            .setContentTitle(getString(R.string.app_name))
            .setContentIntent(PendingIntent.getActivity(this, 1, open, PendingIntent.FLAG_IMMUTABLE))
            .setPriority(NotificationCompat.PRIORITY_MIN)
            .setVisibility(NotificationCompat.VISIBILITY_SECRET)
            .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_DEFERRED)
            .setSilent(true)
            .setShowWhen(false)
            .setOngoing(true)
            .build()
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
        private const val CHANNEL_ID = "link"
        private const val OLD_CHANNEL = "transfers"
        private const val NOTIFICATION_ID = 1
        private const val WAKE_TIMEOUT_MS = 10 * 60 * 1000L
        private const val EXTRA_DISCOVERING = "discovering"
        private const val EXTRA_BUSY = "busy"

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
