package online.ta13.lintel.bridge

import android.annotation.SuppressLint
import android.content.Context
import android.os.Build
import android.os.Handler
import android.os.Looper
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import online.ta13.lintel.NativeBridge
import online.ta13.lintel.bt.BluetoothLinks
import online.ta13.lintel.net.Beacon
import online.ta13.lintel.net.Discovery
import online.ta13.lintel.net.LocalNet
import online.ta13.lintel.net.Nearby
import online.ta13.lintel.store.PeerStore
import online.ta13.lintel.ui.ActiveSheet
import online.ta13.lintel.ui.ConflictPolicy
import online.ta13.lintel.ui.LintelUiState
import online.ta13.lintel.ui.fibre.FibreState
import online.ta13.lintel.ui.theme.LintelLang
import java.io.File
import java.io.IOException
import java.security.GeneralSecurityException
import java.util.Locale
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicInteger

/**
 * Process-wide owner of the native sessions: at most one paired peer and one pairing
 * screen. Everything here runs on the main thread; blocking work goes to [io].
 */
class EngineController private constructor(val context: Context) {
    var ui by mutableStateOf(
        LintelUiState(
            lang = if (Locale.getDefault().language.equals("ar", true)) LintelLang.AR else LintelLang.EN,
        ),
    )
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
    internal var pendingPolicy: ConflictPolicy? = null
    internal var pendingPicker: Boolean = false
    /** Latest event 7, published by the tick. */
    internal var progress: JniEvent.Progress? = null
    internal var lastProgressBytes: Long = 0L
    private var foreground = false
    private val requests = AtomicInteger()
    @Volatile private var beacons: List<Beacon> = emptyList()
    private val discovery = Discovery({ beacons }) { peers -> main.post { onNearby(peers) } }
    private val service = ServiceBinding(context, ::shouldDiscover)
    val bluetooth = BluetoothLinks(context, ::nextRequest, { paired?.native }, { (pairing ?: paired)?.native })
    private val ticker = Ticker(this)

    init {
        loadStore()
        refreshPeers()
        store?.peers()?.lastOrNull()?.let { if (openPaired(it.id)) ui = ui.copy(selectedPeerId = it.id) }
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
            storeError = store == null,
            selectedPeerId = null,
            sheet = if (store == null) ActiveSheet.IdentityReset else ActiveSheet.None,
        )
        refreshPeers()
    }

    fun setForeground(active: Boolean) {
        if (foreground == active) return
        foreground = active
        activated()
    }

    internal fun nextRequest(): Int = requests.incrementAndGet()

    internal fun busy(): Boolean = outgoing != null || incoming != null

    internal fun renewWakeLock() = service.renewWakeLock()

    private fun shouldDiscover(): Boolean = 
        foreground && (pairing != null || (paired != null && (!busy() || !links.hasIpLink())))

    internal fun openSession(peerId: String?): EngineSession? {
        val current = store ?: return null
        val peer = peerId?.let { current.peer(it) ?: return null }
        val inbox = File(context.filesDir, "inbox").apply { mkdirs() }
        val priv = current.copyPrivateKey()
        val config = try {
            JniCodec.config(
                clipboard = false,
                privateKey = priv,
                publicKey = current.publicKey,
                peer = peer?.key,
                name = Build.MODEL.take(40),
                inbox = inbox.absolutePath,
            )
        } finally {
            priv.fill(0)
        }
        val native = NativeBridge.start(config) ?: return null
        val session = EngineSession(native, peerId, main, ::dispatch, ::onIdle)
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
        dials.reset()
        listen(session)
        dialNearby()
        activated()
        return true
    }

    internal fun close(session: EngineSession) {
        session.stop()
        if (session === paired) {
            paired = null
            links.clear()
        }
        if (session === pairing) pairing = null
        updateBeacons()
        activated()
    }

    /** One listener per local interface, each bound to its own address. */
    internal fun listen(session: EngineSession) {
        LocalNet.interfaces(forceRefresh = true).take(MAX_LISTENERS).forEach { iface ->
            val request = nextRequest()
            session.listeners[request] = iface
            session.command(JniCodec.listen(request, iface.channel, iface.hostPort(0)))
        }
        bluetooth.listen()
    }

    internal fun relisten(session: EngineSession) {
        session.listeners.keys.forEach { session.command(JniCodec.stopListen(it)) }
        session.listeners.clear()
        session.ports.clear()
        updateBeacons()
        listen(session)
    }

    internal fun updateBeacons() {
        beacons = listOfNotNull(pairing ?: paired).flatMap { s ->
            s.ports.mapNotNull { (request, port) -> s.listeners[request]?.let { Beacon(it, port) } }
        }
    }

    /** IK to every beacon: a device other than the paired one refuses it. */
    internal fun dialNearby() {
        val session = paired ?: return
        if (links.hasIpLink()) return
        val faces = LocalNet.interfaces()
        nearby.mapNotNull { peer ->
            val iface = faces.firstOrNull { it.reaches(peer.address) } ?: return@mapNotNull null
            if (!dials.due(peer.id)) return@mapNotNull null
            peer to iface.channel
        }.take(MAX_DIALS).forEach { (peer, channel) ->
            val address = "${peer.address.hostAddress}:${peer.port}"
            session.command(JniCodec.dial(nextRequest(), channel, address))
        }
    }

    private fun onNearby(peers: List<Nearby>) {
        nearby = peers
        refreshPeers()
        dialNearby()
    }

    /** Discovery, ticker and FGS run only while active; background idle releases all locks. */
    internal fun activated() {
        val hasSession = paired != null || pairing != null
        val keepAlive = hasSession && (foreground || busy())
        if (keepAlive) {
            if (shouldDiscover()) discovery.start() else discovery.stop()
            ticker.start()
            service.ensure()
        } else {
            discovery.stop()
            ticker.stop()
            if (!hasSession) bluetooth.stop()
            service.stop()
        }
    }

    companion object {
        private const val MAX_LISTENERS = 4
        private const val MAX_DIALS = 6

        @SuppressLint("StaticFieldLeak") // Holds the application context only.
        private var instance: EngineController? = null

        fun get(context: Context): EngineController =
            instance ?: EngineController(context.applicationContext).also { instance = it }
    }
}
