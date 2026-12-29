package online.ta13.lintel.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.hideFromAccessibility
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import online.ta13.lintel.ui.fibre.FibreCanvas
import online.ta13.lintel.ui.fibre.FibreState
import online.ta13.lintel.ui.theme.LintelColors
import online.ta13.lintel.ui.theme.LintelSize

/** Main Lintel Android screen: fibres under everything, then top bar, stage, dock, and in-window sheets. */
@Composable
fun LintelScreen(
    ui: LintelUiState,
    fibreState: FibreState,
    actions: LintelActions,
    modifier: Modifier = Modifier,
) {
    val layoutDir = if (ui.lang.isRtl) LayoutDirection.Rtl else LayoutDirection.Ltr
    CompositionLocalProvider(LocalLayoutDirection provides layoutDir) {
        val expandPx = with(LocalDensity.current) { LintelSize.DropExpand.toPx() }

        val peerBounds = remember { mutableStateMapOf<String, Rect>() }
        var calmRect by remember { mutableStateOf(Rect.Zero) }
        var dragItem by remember { mutableStateOf<TrayItem?>(null) }
        var dragPos by remember { mutableStateOf(Offset.Zero) }
        var aimedPeer by remember { mutableStateOf<PeerDevice?>(null) }

        // Only devices on the stage can be hit; the rest have no place to aim at.
        fun hitPeer(pos: Offset): PeerDevice? = stagePeers(ui).firstOrNull { peer ->
            peerBounds[peer.id]?.inflate(expandPx)?.contains(pos) == true
        }
        fun release() {
            dragItem = null
            aimedPeer = null
            fibreState.setGather(0f, 0f, false)
        }
        val drag = TrayDrag(
            start = { item, pos ->
                dragItem = item
                dragPos = pos
                aimedPeer = hitPeer(pos)
                fibreState.setGather(pos.x, pos.y, true)
            },
            move = { delta ->
                dragPos += delta
                aimedPeer = hitPeer(dragPos)
                fibreState.setGather(dragPos.x, dragPos.y, true)
            },
            end = {
                aimedPeer?.let { p -> if (p.paired) actions.sendToPeer(p.id) else actions.startPairing(p.id) }
                release()
            },
            cancel = ::release,
        )

        val litId = aimedPeer?.id ?: ui.selectedPeerId
        val litSlot = stagePeers(ui).indexOfFirst { it.id == litId }
        LaunchedEffect(ui, litSlot) { syncFibreState(ui, fibreState, litSlot) }

        val sheetOpen = ui.sheet != ActiveSheet.None
        BoxWithConstraints(modifier = modifier.fillMaxSize().background(LintelColors.Canvas)) {
            val wide = maxWidth >= LintelSize.WideBreakpoint
            // A phone on its side has no height for a dock under the stage.
            val sideDock = wide && maxHeight < 520.dp
            val screen = maxWidth
            val dockMax = maxHeight * 0.6f
            FibreCanvas(state = fibreState, calmRect = calmRect, modifier = Modifier.fillMaxSize())

            val stage: @Composable (Modifier) -> Unit = { place ->
                Stage(
                    ui = ui,
                    fibre = fibreState,
                    wide = wide,
                    screenWidth = screen,
                    aimedPeer = aimedPeer,
                    held = dragItem != null || ui.phase == TransferPhase.Held,
                    actions = actions,
                    onPeerBounds = { id, r -> peerBounds[id] = r },
                    onCalmRect = { calmRect = it },
                    modifier = place,
                )
            }
            Column(
                Modifier
                    .fillMaxSize()
                    .safeDrawingPadding()
                    .semantics { if (sheetOpen) hideFromAccessibility() },
            ) {
                TopBar(ui.lang, wide, actions)
                if (sideDock) {
                    Row(Modifier.weight(1f).fillMaxWidth()) {
                        stage(Modifier.weight(1.3f))
                        DockPanel(ui, actions, drag, dimmed = dragItem != null, row = false, Modifier.weight(1f))
                    }
                } else {
                    stage(Modifier.weight(1f).fillMaxWidth())
                    val fits = Modifier.fillMaxWidth().heightIn(max = dockMax)
                    DockPanel(ui, actions, drag, dimmed = dragItem != null, row = screen >= 840.dp, fits)
                }
            }

            dragItem?.let { DragGhost(it, dragPos) }
            InWindowSheetHost(ui = ui, actions = actions)
        }
    }
}

/** Gestures of a tray item being carried, in root pixels. */
class TrayDrag(
    val start: (item: TrayItem, at: Offset) -> Unit,
    val move: (delta: Offset) -> Unit,
    val end: () -> Unit,
    val cancel: () -> Unit,
)
