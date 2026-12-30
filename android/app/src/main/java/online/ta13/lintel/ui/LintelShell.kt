package online.ta13.lintel.ui

import android.Manifest
import android.content.ActivityNotFoundException
import android.net.Uri
import android.os.Build
import android.view.WindowManager
import androidx.activity.compose.LocalActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalWindowInfo
import online.ta13.lintel.bridge.EngineController
import online.ta13.lintel.bridge.addDocuments
import online.ta13.lintel.bridge.addFolder
import online.ta13.lintel.bridge.chooseFolder
import online.ta13.lintel.bridge.refreshStorageAccess
import online.ta13.lintel.bridge.scanCopied
import online.ta13.lintel.bridge.setDestination
import online.ta13.lintel.saf.StorageAccess

/** Activity entrypoint: binds the engine, the system pickers and the Share Sheet review. */
@Composable
fun LintelShell(
    pendingCount: Int,
    pendingNames: List<String>,
    pendingBytes: Long,
    confirmed: Boolean,
    onSend: (peerId: String) -> List<Uri>,
    onDiscard: () -> Unit,
) {
    val context = LocalContext.current
    val engine = remember(context) { EngineController.get(context) }
    // The sheets make room for the keyboard; panning the window as well would move them twice.
    val window = LocalActivity.current?.window
    LaunchedEffect(window) { window?.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE) }
    LaunchedEffect(Unit) {
        engine.refreshStorageAccess(promptIfMissing = true)
    }

    val files = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) {
        engine.addDocuments(it)
    }
    val folder = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) {
        it?.let(engine::addFolder)
    }
    val destination = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) {
        engine.setDestination(it)
    }
    val keep = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) {
        it?.let(engine::chooseFolder)
    }
    val scan = rememberScanner(engine)
    val bluetooth = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
        if (it) engine.bluetooth.listen()
    }
    val allFilesSettings = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) {
        engine.refreshStorageAccess()
    }
    val legacyStorage = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
        engine.refreshStorageAccess()
    }

    // Share Sheet explicit-send flow: opens in-window review without preselecting a peer.
    // An offer or an undecided code is never covered: the review follows it.
    val blocked = engine.ui.sheet.let {
        it is ActiveSheet.Offer || (it is ActiveSheet.Sas && !it.session.mutualMatched && !it.session.rejected)
    }
    LaunchedEffect(pendingCount, pendingNames, pendingBytes, confirmed, blocked) {
        val ui = engine.ui
        if (pendingCount > 0 && !blocked) {
            val previous = (ui.sheet as? ActiveSheet.Share)?.review?.selectedPeerId
            val valid = previous?.takeIf { id -> ui.peers.any { it.id == id && it.paired } }
            val review = ShareReview(
                count = pendingCount,
                totalBytes = pendingBytes,
                previewNames = pendingNames.take(3),
                // A refused send stays on screen, still chosen and tappable.
                selectedPeerId = if (confirmed) valid else null,
            )
            engine.ui = ui.copy(sheet = ActiveSheet.Share(review))
        } else if (pendingCount == 0 && ui.sheet is ActiveSheet.Share) {
            engine.ui = ui.copy(sheet = ActiveSheet.None)
        }
    }

    val send = rememberUpdatedState(onSend)
    val discard = rememberUpdatedState(onDiscard)
    val actions = remember(engine) {
        val launchAllFiles: () -> Unit = {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                try {
                    allFilesSettings.launch(StorageAccess.appAllFilesIntent(context))
                } catch (_: ActivityNotFoundException) {
                    runCatching { allFilesSettings.launch(StorageAccess.fallbackAllFilesIntent()) }
                }
            } else {
                legacyStorage.launch(StorageAccess.LEGACY_PERMISSIONS)
            }
        }
        val pickers = Pickers(
            files = { files.launch(arrayOf("*/*")) },
            folder = { folder.launch(null) },
            destination = { destination.launch(null) },
            keep = { keep.launch(null) },
            allFilesAccess = launchAllFiles,
            qrCamera = scan,
            bluetooth = {
                if (engine.bluetooth.permitted()) {
                    engine.bluetooth.listen()
                } else if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                    bluetooth.launch(Manifest.permission.BLUETOOTH_CONNECT)
                }
            },
        )
        ShellActions(engine, pickers, { send.value(it) }, { discard.value() })
    }

    // Android lets an app read the clipboard only while its window has the focus.
    val focused = LocalWindowInfo.current.isWindowFocused
    LaunchedEffect(focused) {
        if (focused) engine.scanCopied()
        engine.clipboard.focus(focused)
    }

    LintelScreen(ui = engine.ui, fibreState = engine.fibre, actions = actions)
    // Once per launch: not after a turn of the screen or a change of theme.
    var splash by rememberSaveable { mutableStateOf(true) }
    if (splash) Splash { splash = false }
}
