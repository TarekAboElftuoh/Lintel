package online.ta13.lintel.ui

import java.io.File
import online.ta13.lintel.store.HistoryEntry
import online.ta13.lintel.ui.fibre.RouteKind
import online.ta13.lintel.ui.theme.LintelFormat
import online.ta13.lintel.ui.theme.LintelLang
import online.ta13.lintel.ui.theme.LintelStrings

/** The ten shared states across Windows, Android, and Web (blueprint §1.4). */
enum class TransferPhase {
    Idle,
    Held,
    Pairing,
    Waiting,
    Active,
    Degraded,
    Stalled,
    Verifying,
    Done,
    Failed,
}

enum class PairingMode { Sas, Qr }

enum class ConflictPolicy { KeepBoth, Skip, Replace }

/**
 * Nearby or paired peer. An unpaired one has no name to show (blueprint §1.6): its
 * label says what a tap does, and it never gets a place on the stage.
 */
data class PeerDevice(
    val id: String,
    val paired: Boolean,
    val authenticatedName: String? = null,
    val transport: RouteKind = RouteKind.WIFI,
    val online: Boolean = true,
) {
    fun displayName(lang: LintelLang): String =
        if (paired && !authenticatedName.isNullOrBlank()) {
            LintelFormat.own(authenticatedName)
        } else {
            LintelStrings.get(lang, "device.pair", "route" to LintelStrings.routeName(lang, transport))
        }
}

data class RouteTelemetry(
    val kind: RouteKind,
    val active: Boolean = false,
    val severed: Boolean = false,
    val spare: Boolean = false,
    val sharePermille: Int = 0,
    val speedMbps: Double = 0.0,
    val sinceAckMs: Long = 0L,
)

data class TrayItem(
    val id: String,
    val name: String,
    val sizeBytes: Long,
)

/** SAS pairing state: pre-Match shows code + transport ONLY; name appears post-Match. */
data class SasSession(
    val peerId: String,
    val code: String,
    val transport: RouteKind,
    val secondsLeft: Int = 120,
    val localMatched: Boolean = false,
    val mutualMatched: Boolean = false,
    val authenticatedName: String? = null,
    val rejected: Boolean = false,
) {
    /** The code waits for this side's answer. */
    val comparing: Boolean get() = !localMatched && !mutualMatched && !rejected
}

data class IncomingOffer(
    val peerName: String,
    val title: String,
    val fileCount: Int,
    val totalBytes: Long,
    val policy: ConflictPolicy = ConflictPolicy.KeepBoth,
)

/** Share Sheet review state: never preselects a peer, never auto-sends (blueprint §3.3). */
data class ShareReview(
    val count: Int,
    val totalBytes: Long,
    val previewNames: List<String>,
    val selectedPeerId: String? = null,
    val confirmed: Boolean = false,
)

data class ReceiveSettings(
    val autoAccept: Boolean = false,
    val background: Boolean = false,
    val clipboard: Boolean = false,
    /** Goes with [clipboard]: a new screenshot lands on the PC's clipboard. */
    val screenshots: Boolean = false,
    val skipExisting: Boolean = false,
)

sealed interface ActiveSheet {
    data object None : ActiveSheet
    /** [unread]: the last photo showed no code of ours. */
    data class Connect(val showCheck: Boolean = false, val nearby: Boolean = false, val unread: Boolean = false) : ActiveSheet
    data class Sas(val session: SasSession) : ActiveSheet
    data class Offer(val offer: IncomingOffer) : ActiveSheet
    data object Settings : ActiveSheet
    data class Device(val peerId: String) : ActiveSheet
    data object History : ActiveSheet
    data object StorageAccess : ActiveSheet
    data object UnifiedPicker : ActiveSheet
    data object IdentityReset : ActiveSheet
    /** A code came that nobody here scanned. */
    data object PairAsk : ActiveSheet
    data class Share(val review: ShareReview) : ActiveSheet

    /** The user reads or changes something here that a transfer does not touch. */
    val staysOpen: Boolean get() = this is Settings || this is History || this is Device

    /** The user is in the middle of a choice. A finished pairing or an open Connect card is none. */
    val needsAnswer: Boolean get() = !staysOpen && this != None && this !is Connect && this !is Sas
}

data class LintelUiState(
    val lang: LintelLang = LintelLang.EN,
    val phase: TransferPhase = TransferPhase.Idle,
    val pairingMode: PairingMode = PairingMode.Sas,
    val receiving: Boolean = false,
    val paused: Boolean = false,
    val declinedBy: String? = null,
    val peers: List<PeerDevice> = emptyList(),
    val selectedPeerId: String? = null,
    val activePeerName: String? = null,
    val routes: List<RouteTelemetry> = RouteKind.entries.map { RouteTelemetry(it) },
    val tray: List<TrayItem> = emptyList(),
    val ackedBytes: Long = 0L,
    val totalBytes: Long = 0L,
    val totalSpeedMbps: Double = 0.0,
    val etaSeconds: Int? = null,
    val skippedCount: Int = 0,
    val errorCode: Int? = null,
    val errorOnLocalSide: Boolean = true,
    val storeError: Boolean = false,
    val hasAllFilesAccess: Boolean = false,
    val sheet: ActiveSheet = ActiveSheet.None,
    val receiveSettings: ReceiveSettings = ReceiveSettings(),
    /** Where received files go, as shown in Settings. */
    val folder: String = "Lintel",
    val history: List<HistoryEntry> = emptyList(),
) {
    val selectedPeer: PeerDevice?
        get() = peers.firstOrNull { it.id == selectedPeerId }

    val trayBytes: Long
        get() = tray.sumOf { it.sizeBytes }

    val progressFraction: Float
        get() = if (totalBytes > 0L) (ackedBytes.toFloat() / totalBytes.toFloat()).coerceIn(0f, 1f) else 0f
}

/** Row F3 integration surface: wire `NativeBridge`, QR scanner, and pickers here. */
interface LintelActions {
    fun setLang(lang: LintelLang)
    fun pickFolderForReceived()
    fun resetFolder()
    fun openSheet(sheet: ActiveSheet)
    fun closeSheet()
    fun selectPeer(peerId: String)
    fun startPairing(peerId: String)
    fun pickFiles()
    fun pickFolder()
    fun openUnifiedPicker()
    fun sendLocalSelection(files: List<File>)
    fun requestAllFilesAccess()
    fun declineStoragePrompt()
    fun scanQr()
    fun pairAnswer(yes: Boolean)
    fun removeTrayItem(itemId: String)
    fun sendToPeer(peerId: String)
    fun sendTray()
    fun togglePause()
    fun cancelTransfer()
    fun resetToIdle()
    fun sasMatch()
    fun sasNoMatch()
    fun offerAccept(policy: ConflictPolicy)
    fun offerDecline()
    fun renamePeer(peerId: String, name: String)
    fun unpairPeer(peerId: String)
    fun openHistory(id: Long)
    fun sendAgain(id: Long)
    fun clearHistory()
    fun updateReceiveSettings(settings: ReceiveSettings)
    fun shareSelectPeer(peerId: String)
    fun shareConfirm(peerId: String)
    fun shareDiscard()
    fun grantStorageAccess()
    fun resetIdentity()
}
