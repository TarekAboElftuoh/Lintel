package online.ta13.lintel.bridge

import android.annotation.SuppressLint
import android.content.Context
import android.os.Handler
import android.os.Looper
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import online.ta13.lintel.NativeBridge
import online.ta13.lintel.bt.BluetoothLinks
import online.ta13.lintel.net.Beacon
import online.ta13.lintel.net.Discovery
import online.ta13.lintel.net.Nearby
import online.ta13.lintel.net.NetWatch
import online.ta13.lintel.saf.StorageAccess
import online.ta13.lintel.store.HistoryStore
import online.ta13.lintel.store.PeerStore
import online.ta13.lintel.ui.ActiveSheet
import online.ta13.lintel.ui.ConflictPolicy
import online.ta13.lintel.ui.LintelUiState
import online.ta13.lintel.ui.fibre.FibreState
import java.io.File
import java.io.IOException
import java.security.GeneralSecurityException
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicInteger

/**
 * Process-wide owner of the native sessions: at most one paired peer and one pairing
 * screen. Everything here runs on the main thread; blocking work goes to [io].
 */
class EngineController private constructor(val context: Context) {
    var ui by mutableStateOf(LintelUiState())
        internal set
    val fibre = FibreState()

    internal val main = Handler(Looper.getMainLooper())
    internal val io = Executors.newSingleThreadExecutor()

    /** Null without the native library, or if the identity cannot be read. */
    internal var store: PeerStore? = null
        private set

    /** Volatile: Bluetooth threads read both to pick a session. */
    @Volatile internal var paired: EngineSession? = null
    @Volatile internal var pairing: EngineSession? = null
    internal var nearby: List<Nearby> = emptyList()
    internal val links = LinkTable()
    internal val tray = TrayStore()
    internal val dials = DialPacer()
    internal var outgoing: Outgoing? = null
    internal var incoming: Incoming? = null
    internal val pairState = PairState()
    internal val scans = ScanDesk()
    internal val ownNetwork = online.ta13.lintel.net.OwnNetwork(context) { links.has(3) }
    internal var pendingPolicy: ConflictPolicy? = null
    internal var pendingPicker: Boolean = false
    /** Latest event 7, published by the tick. */
    internal var progress: JniEvent.Progress? = null
    internal var lastProgressBytes: Long = 0L
    internal val history = HistoryStore(File(context.noBackupFilesDir, "history.bin"))
    internal val receivePrefs = ReceivePrefs(context)
    internal val clipboard = ClipboardSync(this)
    internal val screenshots = ScreenshotSync(this)
    internal var foreground = false
        private set
    /** Lets go of an idle session once the app is left, so no other device keeps showing it. */
    private val retire = Runnable { if (!foreground && !busy()) paired?.let(::close) }
    private val requests = AtomicInteger()
    @Volatile internal var beacons: List<Beacon> = emptyList()
    internal val netWatch = NetWatch(context, main) { onNetworkChanged() }
    private val wakeUps = online.ta13.lintel.net.WakeUps(context) { if (!links.isNotEmpty()) probe() }
    private val discovery = Discovery({ beacons }, netWatch::networkFor) { peers -> main.post { onNearby(peers) } }
    private val service = ServiceBinding(context, ::shouldDiscover)
    val bluetooth = BluetoothLinks(context, ::nextRequest, { paired?.native }, { (pairing ?: paired)?.native })
    private val ticker = Ticker(this)
    private var lastPeer: String? = null
    private val laneProbe = LaneProbe()

    // Opens the last device and starts to listen: every property has to be above it.
    init {
        loadStore()
        loadReceiveSettings()
        refreshPeers()
        publishHistory()
        openLast()
    }

    /** The chosen device, or the one paired last. */
    private fun openLast() {
        val id = ui.selectedPeerId ?: store?.peers()?.lastOrNull()?.id ?: return
        if (openPaired(id)) ui = ui.copy(selectedPeerId = id)
    }

    private fun loadStore() {
        if (!NativeBridge.isAvailable) return
        store = try { PeerStore(context) } catch (_: GeneralSecurityException) { null } catch (_: IOException) { null } catch (_: RuntimeException) { null }
        if (store == null) ui = ui.copy(storeError = true, sheet = ActiveSheet.IdentityReset)
    }

    /** User-confirmed recovery when Android Keystore invalidates the sealed identity. */
    fun resetIdentity() {
        if (busy()) return
        pairing?.let(::close)
        paired?.let(::close)
        PeerStore.reset(context)
        store = null
        loadStore()
        ui = ui.copy(
            storeError = store == null, selectedPeerId = null,
            sheet = if (store == null) ActiveSheet.IdentityReset else ActiveSheet.None,
        )
        refreshPeers()
    }

    fun setForeground(active: Boolean) {
        if (foreground == active) return
        foreground = active
        if (active && paired == null) openLast()
        activated()
    }

    internal fun nextRequest(): Int = requests.incrementAndGet()

    internal fun busy(): Boolean = outgoing != null || incoming != null

    /** A late report after the end must not take the lock again. */
    internal fun renewWakeLock() { if (busy()) service.renewWakeLock() }

    /** The user asked for a link that outlives the screen. */
    private val stays: Boolean
        get() = paired != null && ui.receiveSettings.run { background || clipboard }

    /** Interfaces or lanes changed: listen for beacons a while, also during a transfer. */
    internal fun probe() {
        laneProbe.start()
        activated()
        main.postDelayed(::activated, LaneProbe.LASTS_MS + 1)
    }

    private fun shouldDiscover(): Boolean {
        val missing = !links.hasIpLink() || (!links.peerHasPaths && laneProbe.looksFor(links))
        val awake = foreground || (busy() && missing) || (stays && missing && laneProbe.listens(links))
        return awake && (pairing != null || (paired != null && (!busy() || missing)))
    }

    internal fun openSession(peerId: String?): EngineSession? {
        val current = store ?: return null
        val peer = peerId?.let { current.peer(it) ?: return null }
        io.execute { StorageAccess.dropOldSpools(context) }
        val inbox = StorageAccess.inboxDir(context)
        val priv = current.copyPrivateKey()
        val consent = ui.receiveSettings.clipboard
        val config = try {
            JniCodec.config(
                clipboard = consent, privateKey = priv, publicKey = current.publicKey,
                peer = peer?.key, name = deviceName(context), inbox = inbox.absolutePath, peerAesHw = peer?.aesHw == true,
            )
        } finally { priv.fill(0) }
        val native = NativeBridge.start(config) ?: return null
        val session = EngineSession(native, peerId, consent, main, ::dispatch) {
            onIdle(it)
            syncConsent()
        }
        session.poll()
        return session
    }

    /** Switches the paired session. Refused while a transfer is in flight. */
    internal fun openPaired(peerId: String): Boolean {
        if (paired?.peerId == peerId) return true
        if (busy()) return false
        paired?.let(::close)
        val session = openSession(peerId) ?: return false
        paired = session
        // The same device again, as after leaving the app: what was learned still holds,
        // and so do the failures that strangers have counted.
        if (lastPeer != peerId) {
            links.forgetDevice()
            dials.reset()
            lastPeer = peerId
        }
        listen(session)
        dialLanes()
        activated()
        return true
    }

    internal fun close(session: EngineSession) {
        session.stop()
        if (session === paired) { paired = null; links.clear() }
        if (session === pairing) pairing = null
        updateBeacons()
        activated()
    }

    /** Discovery, ticker and FGS run only while active; background idle releases all locks. */
    internal fun activated() {
        main.removeCallbacks(retire)
        paired?.busy = busy()
        // One that stays goes on listening for its device, also for days.
        if (!foreground && !busy() && paired != null && !stays) main.postDelayed(retire, LEFT_MS)
        val hasSession = paired != null || pairing != null
        if (hasSession && (foreground || busy() || stays)) {
            netWatch.start()
            wakeUps.start()
            if (shouldDiscover()) discovery.start() else stopDiscovery()
            ticker.start()
            service.ensure(busy())
        } else {
            netWatch.stop()
            wakeUps.stop()
            stopDiscovery()
            ticker.stop()
            if (!hasSession) bluetooth.stop()
            service.stop()
        }
    }

    /** Beacons heard before a pause say nothing about who is here after it. */
    private fun stopDiscovery() {
        discovery.stop()
        if (nearby.isEmpty()) return
        nearby = emptyList()
        refreshPeers()
    }

    companion object {
        private const val LEFT_MS = 2_000L

        @SuppressLint("StaticFieldLeak") // Holds the application context only.
        private var instance: EngineController? = null

        fun get(context: Context): EngineController =
            instance ?: EngineController(context.applicationContext).also { instance = it }
    }
}
